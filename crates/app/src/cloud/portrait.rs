//! A Homecoming Vault portrait from what a player pastes: the picture's own address, taken as
//! it is, or a vault character page link, looked up by the vault-portrait function. Paragon
//! Radios and the Save Build dialog both use this (plan build-portraits).

use super::account::Account;
use super::CloudError;
use crate::app_actions::open_external;
use dioxus::prelude::*;
use paragon_radios::portrait_frame;
pub use paragon_radios::{is_vault_portrait, PortraitFrame, PORTRAIT_HOST};
use serde::Deserialize;
use std::collections::BTreeMap;
use std::sync::Mutex;

pub const VAULT_PAGE: &str = "https://hcvault.cityofheroes.dev/character/";
const VAULT_HOME: &str = "https://hcvault.cityofheroes.dev/";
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

/// What looking at a portrait found.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Measured {
    /// The head and shoulders, where the picture is.
    Framed(PortraitFrame),
    /// The picture loaded but no figure was found in it, or it could not be read.
    Unframed,
    /// The picture did not load: the vault has not drawn it yet, or it is gone.
    Missing,
}

#[derive(Deserialize)]
struct OpaqueGrid {
    columns: usize,
    cells: String,
}

/// Load a portrait and find its head, from which cells of the picture (shrunk to a quarter) are
/// see-through. The vault lets any site read its pictures.
pub async fn measure_portrait(url: &str) -> Measured {
    let Ok(literal) = serde_json::to_string(url) else {
        return Measured::Missing;
    };
    let js = format!(
        r#"const img = new Image();
img.crossOrigin = 'anonymous';
img.onload = () => {{
  try {{
    const w = Math.max(1, Math.floor(img.naturalWidth / 4));
    const h = Math.max(1, Math.floor(img.naturalHeight / 4));
    const canvas = document.createElement('canvas');
    canvas.width = w;
    canvas.height = h;
    const g = canvas.getContext('2d');
    g.drawImage(img, 0, 0, w, h);
    const data = g.getImageData(0, 0, w, h).data;
    let cells = '';
    for (let i = 3; i < data.length; i += 4) cells += data[i] > 25 ? '1' : '0';
    dioxus.send({{ columns: w, cells }});
  }} catch (_) {{ dioxus.send(null); }}
}};
img.onerror = () => dioxus.send('missing');
img.src = {literal};"#
    );
    let mut eval = document::eval(&js);
    let answer: serde_json::Value = match eval.recv().await {
        Ok(answer) => answer,
        Err(_) => return Measured::Unframed,
    };
    if answer.as_str() == Some("missing") {
        return Measured::Missing;
    }
    let Ok(grid) = serde_json::from_value::<OpaqueGrid>(answer) else {
        return Measured::Unframed;
    };
    let opaque: Vec<bool> = grid.cells.bytes().map(|cell| cell == b'1').collect();
    portrait_frame(&opaque, grid.columns).map_or(Measured::Unframed, Measured::Framed)
}

/// The style that places a whole portrait inside a box so only `frame` shows. The box needs
/// `position: relative; overflow: hidden` and the frame's shape, `FRAME_ASPECT`.
pub fn crop_style(frame: &PortraitFrame) -> String {
    let width = 1_000_000.0 / f64::from(frame.width.max(1));
    let left = 100.0 * f64::from(frame.left) / f64::from(frame.width.max(1));
    let top = 100.0 * f64::from(frame.top) / f64::from(frame.height.max(1));
    format!("width: {width:.2}%; left: -{left:.2}%; top: -{top:.2}%;")
}

/// Every portrait measured since the app started, so a card drawn again, or the same portrait on
/// another card, is not looked at twice. One that did not load is left out: the vault may draw it.
static MEASURED: Mutex<BTreeMap<String, Measured>> = Mutex::new(BTreeMap::new());

/// Bumped when a portrait the vault had not drawn turns up, so every face on screen looks again.
static REDRAWN: GlobalSignal<u32> = Signal::global(|| 0);

fn remembered(url: &str) -> Option<Measured> {
    MEASURED.lock().ok()?.get(url).copied()
}

/// A build's portrait, cropped to the head and shoulders, in a box `class` sizes. Draws nothing
/// until the picture has been looked at, and nothing at all when it does not load, so a portrait
/// the vault has not drawn yet is never a broken image. Key it by `url`.
#[component]
pub fn FramedPortrait(url: String, class: String) -> Element {
    let measured = use_resource({
        let url = url.clone();
        move || {
            let url = url.clone();
            let _ = REDRAWN();
            async move {
                if let Some(known) = remembered(&url) {
                    return known;
                }
                let found = measure_portrait(&url).await;
                if found != Measured::Missing {
                    if let Ok(mut all) = MEASURED.lock() {
                        all.insert(url, found);
                    }
                }
                found
            }
        }
    });
    let found = *measured.read();
    match found.or_else(|| remembered(&url)) {
        None => rsx! { span { class: "{class} sb-face", "aria-hidden": "true" } },
        Some(Measured::Framed(frame)) => rsx! {
            span { class: "{class} sb-face",
                img {
                    class: "sb-face__img",
                    src: "{url}",
                    crossorigin: "anonymous",
                    alt: "",
                    style: crop_style(&frame),
                }
            }
        },
        Some(Measured::Unframed) => rsx! {
            span { class: "{class} sb-face",
                img { class: "sb-face__whole", src: "{url}", crossorigin: "anonymous", alt: "" }
            }
        },
        Some(Measured::Missing) => rsx! {},
    }
}

/// The portrait box: the picture, a field to paste a vault link into, Add/Change and Remove.
/// It only finds a portrait; `on_pick` decides what picking one means (the Save Build dialog
/// holds it for the save, a build's own page saves it at once). `busy` and `error` are that
/// owner's: a save in flight, and why one failed. A picture the vault has not drawn yet shows as an
/// empty frame with what to do about it (Michiyo: it draws one only after the character page is
/// opened, and that can take 10 seconds or more).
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
    // The portrait whose picture did not load, and the vault page a portrait was found from.
    let mut missing = use_signal(|| None::<String>);
    let mut found_on = use_signal(|| None::<(String, String)>);
    let mut retried = use_signal(|| false);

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
                    if let Pasted::VaultPage(page) = read_paste(&text) {
                        found_on.set(Some((url.clone(), page)));
                    }
                    on_pick.call(Some(url));
                }
                Err(reason) => refusal.set(Some(reason)),
            }
            finding.set(false);
        });
    };
    let has = portrait.is_some();
    let working = finding() || busy;
    let undrawn = portrait.is_some() && missing() == portrait;
    let page = found_on()
        .filter(|(url, _)| Some(url) == portrait.as_ref())
        .map(|(_, page)| page);

    rsx! {
        div { class: "sb-portrait",
            if undrawn {
                div { class: "sb-portrait__img sb-portrait__img--missing", "aria-hidden": "true" }
            } else if let Some(url) = portrait.clone() {
                img {
                    class: "sb-portrait__img",
                    src: "{url}",
                    alt: "This build's portrait",
                    onerror: move |_| missing.set(Some(url.clone())),
                    onload: move |_| {
                        if *retried.peek() {
                            retried.set(false);
                            *REDRAWN.write() += 1;
                        }
                    },
                }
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
                if undrawn {
                    div { class: "sb-portrait__wait", role: "status",
                        p {
                            "The vault hasn't drawn this portrait yet. It draws one only after the character's page is opened, and that can take 10 seconds or more."
                        }
                        p {
                            "Open the character's page on the vault, wait about 10 seconds, then press Try again. The portrait stays with the build either way."
                        }
                        div { class: "sb-portrait__find",
                            button {
                                class: "seg",
                                r#type: "button",
                                onclick: {
                                    let page = page.clone();
                                    move |_| open_external(page.as_deref().unwrap_or(VAULT_HOME))
                                },
                                if page.is_some() {
                                    "Open the character's page"
                                } else {
                                    "Open the Homecoming Vault"
                                }
                            }
                            button {
                                class: "seg",
                                r#type: "button",
                                onclick: move |_| {
                                    retried.set(true);
                                    missing.set(None);
                                },
                                "Try again"
                            }
                        }
                    }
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
