//! A Homecoming Vault portrait from what a player pastes: the picture's own address, taken as
//! it is, or a vault character page link, looked up by the vault-portrait function. Paragon
//! Radios and the Save Build dialog both use this (plan build-portraits).

use super::account::Account;
use super::CloudError;
use dioxus::prelude::*;
pub use paragon_radios::{is_vault_portrait, PORTRAIT_HOST};
use serde::Deserialize;

pub const VAULT_PAGE: &str = "https://hcvault.cityofheroes.dev/character/";
const LOOKUP_UNAVAILABLE: &str = "Sidekick can't look up a portrait from a vault page right now. Paste the portrait picture's own address instead.";

/// What a pasted text is, before any network.
#[derive(Debug, PartialEq, Eq)]
pub enum Pasted {
    Empty,
    /// A picture on the vault's image server: usable as it is.
    Address(String),
    /// A vault character page: the server has to read the portrait off it.
    VaultPage(String),
    /// Anything else, with the host it is on, for the message.
    Elsewhere(String),
}

pub fn read_paste(text: &str) -> Pasted {
    let text = text.trim();
    if text.is_empty() {
        Pasted::Empty
    } else if is_vault_portrait(text) {
        Pasted::Address(text.to_string())
    } else if text.starts_with(VAULT_PAGE) {
        Pasted::VaultPage(text.to_string())
    } else {
        let host = text
            .split_once("://")
            .map_or(text, |(_, rest)| rest)
            .split('/')
            .next()
            .unwrap_or_default();
        Pasted::Elsewhere(host.to_string())
    }
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct VaultPortrait {
    portrait_url: Option<String>,
}

/// The portrait address for a pasted text, or a message saying why there is none.
pub async fn find_portrait(account: &Account, text: &str) -> Result<String, String> {
    let link = match read_paste(text) {
        Pasted::Empty => return Err("Paste a vault character link first.".into()),
        Pasted::Address(url) => return Ok(url),
        Pasted::VaultPage(link) => link,
        Pasted::Elsewhere(host) => {
            return Err(format!(
                "That address is on {host}. Paste a link to a vault character page, or a portrait address starting with {PORTRAIT_HOST}."
            ))
        }
    };
    let answer = async {
        let cloud = account.prepared().await?;
        let body = serde_json::json!({ "link": link });
        cloud
            .invoke::<_, VaultPortrait>("vault-portrait", &body)
            .await
    }
    .await;
    match answer {
        Ok(VaultPortrait {
            portrait_url: Some(url),
        }) if is_vault_portrait(&url) => Ok(url),
        Ok(_) => Err("That character has no public portrait on the vault.".into()),
        // The function's own refusals carry a code and a message meant for the player.
        Err(CloudError::Refused { message, body, .. }) if body.contains("\"code\"") => Err(message),
        Err(_) => Err(LOOKUP_UNAVAILABLE.into()),
    }
}

/// The portrait box: the picture, a field to paste a vault link into, Add/Change and Remove.
/// It only finds a portrait; `on_pick` decides what picking one means (the Save Build dialog
/// holds it for the save, a build's own page saves it at once). `busy` and `error` are that
/// owner's: a save in flight, and why one failed.
#[component]
pub fn PortraitBox(
    portrait: Option<String>,
    on_pick: EventHandler<Option<String>>,
    #[props(default)] busy: bool,
    #[props(default)] error: Option<String>,
) -> Element {
    let account = use_context::<Account>();
    let mut paste = use_signal(String::new);
    let mut finding = use_signal(|| false);
    let mut refusal = use_signal(|| None::<String>);

    let find = move || {
        let account = account.clone();
        let text = paste.peek().clone();
        if *finding.peek() {
            return;
        }
        spawn(async move {
            finding.set(true);
            refusal.set(None);
            match find_portrait(&account, &text).await {
                Ok(url) => {
                    paste.set(String::new());
                    on_pick.call(Some(url));
                }
                Err(reason) => refusal.set(Some(reason)),
            }
            finding.set(false);
        });
    };
    let has = portrait.is_some();
    let working = finding() || busy;

    rsx! {
        div { class: "sb-portrait",
            if let Some(url) = &portrait {
                img { class: "sb-portrait__img", src: "{url}", alt: "This build's portrait" }
            }
            div { class: "sb-portrait__side",
                div { class: "sb-portrait__find",
                    input {
                        class: "sb-save__input",
                        value: "{paste}",
                        oninput: move |e| paste.set(e.value()),
                        onkeydown: {
                            let find = find.clone();
                            move |e: KeyboardEvent| {
                                if e.key() == Key::Enter && !busy {
                                    find();
                                }
                            }
                        },
                        placeholder: "Paste your vault character link",
                    }
                    button {
                        class: "seg",
                        r#type: "button",
                        disabled: working || paste().trim().is_empty(),
                        onclick: {
                            let find = find.clone();
                            move |_| find()
                        },
                        if finding() {
                            "Finding…"
                        } else if has {
                            "Change"
                        } else {
                            "Add"
                        }
                    }
                    if has {
                        button {
                            class: "seg",
                            r#type: "button",
                            disabled: working,
                            onclick: move |_| {
                                refusal.set(None);
                                on_pick.call(None);
                            },
                            "Remove"
                        }
                    }
                }
                p { class: "sb-save__hint",
                    "Your character's page on the Homecoming Vault, or the portrait picture's own address."
                }
                if let Some(reason) = refusal().or(error) {
                    p { class: "sb-save__error", "{reason}" }
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_paste_is_read_as_address_page_or_elsewhere() {
        let picture = format!("{PORTRAIT_HOST}abc.png");
        assert_eq!(
            read_paste(&format!("  {picture}\n")),
            Pasted::Address(picture)
        );
        let page = format!("{VAULT_PAGE}excelsior:F35TGG6QIH-P0bzlj");
        assert_eq!(read_paste(&page), Pasted::VaultPage(page.clone()));
        assert_eq!(
            read_paste("https://evil.example/a.png"),
            Pasted::Elsewhere("evil.example".into())
        );
        assert_eq!(read_paste("   "), Pasted::Empty);
    }
}
