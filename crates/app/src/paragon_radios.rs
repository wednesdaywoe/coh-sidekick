//! Paragon Radios, a dispatch game played with the player's own level 50 characters. This is its
//! screen inside the planner: the roster, and the three ways a character joins it. The rules
//! live in the `paragon_radios` crate; the roster is saved in this browser only.

use crate::build_io::OpenRoute;
use crate::cloud::account::Account;
use crate::cloud::shared_builds::{self, SharedBuildSummary, VaultSort};
use crate::cloud::CloudError;
use crate::shell::Db;
use coh_data::{skif, DatasetId, PowerDatabase};
use dioxus::prelude::*;
use paragon_radios::{
    character_from_build, is_vault_portrait, portrait_frame, Character, CityMap, PortraitFrame,
    Recruit, Roster, Stat, StatLine, StatTable, TravelStyle, PORTRAIT_HOST, ROSTER_SIZE,
};
use serde::Deserialize;
use std::collections::BTreeSet;
use std::sync::Arc;

static CITY_MAP_ART: Asset = asset!("/assets/img/paragon-radios-map.svg");
const KEY_ROSTER: &str = "sk-paragon-radios-roster";
const ADD_ACCEPT: &str = ".skif,.mbd,.mxd,.txt,application/json,text/plain";
const VAULT_PAGE: &str = "https://hcvault.cityofheroes.dev/character/";
const LOOKUP_UNAVAILABLE: &str = "Sidekick can't look up a portrait from a vault page yet. Paste the portrait picture's own address instead.";

/// Whether the game is on screen. Provided by the shell, raised by the menu row.
#[derive(Clone, Copy)]
pub struct GameOpen(pub Signal<bool>);

#[derive(Clone, PartialEq)]
enum Notice {
    Done(String),
    Refused(String),
}

#[derive(Clone, PartialEq)]
enum SavedList {
    Loading,
    Ready(Vec<SharedBuildSummary>),
    Failed(String),
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct VaultPortrait {
    portrait_url: Option<String>,
}

#[component]
pub fn GameEntry() -> Element {
    let mut open = use_context::<GameOpen>().0;
    let mut menu = use_context::<crate::popover::PopoverOpen>().0;
    rsx! {
        button {
            class: "main-menu__item",
            r#type: "button",
            onclick: move |_| {
                open.set(true);
                menu.set(false);
            },
            span { class: "main-menu__label", "Paragon Radios" }
            span { class: "main-menu__hint", "A dispatch game played with your level 50 characters" }
        }
    }
}

#[component]
pub fn GameHost(database: Option<Db>, dataset: Signal<DatasetId>) -> Element {
    let open = use_context::<GameOpen>().0;
    if !open() {
        return rsx! {};
    }
    rsx! {
        GameScreen { database, dataset }
    }
}

#[component]
fn GameScreen(database: Option<Db>, dataset: Signal<DatasetId>) -> Element {
    let mut open = use_context::<GameOpen>().0;
    let account = use_context::<Account>();
    let user = account.user();
    let mut roster = use_signal(|| Option::<Roster>::None);
    let mut notice = use_signal(|| Option::<Notice>::None);
    let mut busy = use_signal(|| false);
    let mut paste = use_signal(String::new);
    let mut file_reads = use_signal(|| 0_u32);
    let mut saved = use_signal(|| Option::<SavedList>::None);
    let mut portrait_for = use_signal(|| Option::<String>::None);
    let mut portrait_link = use_signal(String::new);
    let mut viewing = use_signal(|| Option::<String>::None);
    let mut measured = use_signal(BTreeSet::<String>::new);

    use_future(move || async move {
        let (loaded, lost) = load().await;
        if lost {
            notice.set(Some(Notice::Refused(
                "The saved roster could not be read, so it starts empty.".into(),
            )));
        }
        roster.set(Some(loaded));
    });

    // Frames each portrait once, including ones attached before frames existed.
    use_effect(move || {
        let Some(current) = roster() else { return };
        for character in current.recruits().iter().map(|recruit| &recruit.character) {
            let Some(url) = character.portrait_url.clone() else {
                continue;
            };
            if character.portrait_frame.is_some() || measured.peek().contains(&url) {
                continue;
            }
            measured.write().insert(url.clone());
            let name = character.name.clone();
            spawn(async move {
                let Some(frame) = measure_portrait(&url).await else {
                    return;
                };
                let mut next = roster.peek().clone().unwrap_or_default();
                let unchanged = next.recruits().iter().any(|recruit| {
                    recruit.character.name == name
                        && recruit.character.portrait_url.as_deref() == Some(url.as_str())
                });
                if unchanged {
                    next.set_portrait_frame(&name, frame);
                    save(&next);
                    roster.set(Some(next));
                }
            });
        }
    });

    let mut change = move |edit: &mut dyn FnMut(&mut Roster) -> Result<String, String>| {
        let mut next = roster.peek().clone().unwrap_or_default();
        match edit(&mut next) {
            Ok(done) => {
                save(&next);
                roster.set(Some(next));
                notice.set(Some(Notice::Done(done)));
            }
            Err(reason) => notice.set(Some(Notice::Refused(reason))),
        }
    };

    let add = use_callback(move |text: String| {
        let database = database.clone();
        spawn(async move {
            busy.set(true);
            notice.set(None);
            let outcome = recruit_from(&text, database, dataset()).await;
            busy.set(false);
            match outcome {
                Ok(recruit) => change(&mut |roster| {
                    let name = recruit.character.name.clone();
                    roster
                        .add(recruit.clone())
                        .map(|()| format!("{name} joined the roster."))
                        .map_err(|e| e.to_string())
                }),
                Err(reason) => notice.set(Some(Notice::Refused(reason))),
            }
            paste.set(String::new());
        });
    });

    let list_saved = {
        let account = account.clone();
        move |_| {
            let account = account.clone();
            let Some(user) = user.peek().clone() else {
                notice.set(Some(Notice::Refused(
                    "Sign in from the main menu to add from My Builds.".into(),
                )));
                return;
            };
            saved.set(Some(SavedList::Loading));
            spawn(async move {
                let rows = async {
                    let cloud = account.prepared().await?;
                    shared_builds::my_builds(&cloud, &user.id, VaultSort::RecentlyEdited).await
                }
                .await;
                saved.set(Some(match rows {
                    Ok(rows) => {
                        SavedList::Ready(rows.into_iter().filter(|r| r.level == 50).collect())
                    }
                    Err(error) => SavedList::Failed(error.to_string()),
                }));
            });
        }
    };

    let take_saved = {
        let account = account.clone();
        use_callback(move |id: String| {
            let account = account.clone();
            spawn(async move {
                busy.set(true);
                let text = async {
                    let cloud = account.prepared().await.map_err(|e| e.to_string())?;
                    match shared_builds::get_shared_build(&cloud, &id).await {
                        Ok(Some(build)) => {
                            serde_json::to_string(&build.build_json).map_err(|e| e.to_string())
                        }
                        Ok(None) => Err("That build is no longer in My Builds.".to_string()),
                        Err(error) => Err(error.to_string()),
                    }
                }
                .await;
                busy.set(false);
                match text {
                    Ok(text) => {
                        saved.set(None);
                        add.call(text);
                    }
                    Err(reason) => notice.set(Some(Notice::Refused(reason))),
                }
            });
        })
    };

    let attach_portrait = {
        let account = account.clone();
        use_callback(move |name: String| {
            let account = account.clone();
            let link = portrait_link.peek().trim().to_string();
            if is_vault_portrait(&link) {
                change(&mut |roster| {
                    roster.set_portrait(&name, Some(link.clone()));
                    Ok(format!("{name} has a portrait."))
                });
                portrait_for.set(None);
                portrait_link.set(String::new());
                return;
            }
            if !link.starts_with(VAULT_PAGE) {
                let host = link
                    .split_once("://")
                    .map_or(link.as_str(), |(_, rest)| rest)
                    .split('/')
                    .next()
                    .unwrap_or_default();
                notice.set(Some(Notice::Refused(format!(
                    "That address is on {host}. Paste a link to a vault character page, or a portrait address starting with {PORTRAIT_HOST}."
                ))));
                return;
            }
            spawn(async move {
                busy.set(true);
                let answer = async {
                    let cloud = account.prepared().await?;
                    let body = serde_json::json!({ "link": link });
                    cloud
                        .invoke::<_, VaultPortrait>("vault-portrait", &body)
                        .await
                }
                .await;
                busy.set(false);
                match answer {
                    Ok(VaultPortrait {
                        portrait_url: Some(url),
                    }) => {
                        change(&mut |roster| {
                            if roster.set_portrait(&name, Some(url.clone())) {
                                Ok(format!("{name} has a portrait."))
                            } else {
                                Err("That picture isn't from the vault.".to_string())
                            }
                        });
                        portrait_for.set(None);
                        portrait_link.set(String::new());
                    }
                    Ok(_) => notice.set(Some(Notice::Refused(
                        "That character has no public portrait on the vault.".into(),
                    ))),
                    Err(CloudError::Refused { message, body, .. }) if body.contains("\"code\"") => {
                        notice.set(Some(Notice::Refused(message)))
                    }
                    Err(_) => notice.set(Some(Notice::Refused(LOOKUP_UNAVAILABLE.into()))),
                }
            });
        })
    };

    let Some(current) = roster() else {
        return rsx! {
            div { class: "pr-screen", p { class: "pr-screen__status", "Loading your roster…" } }
        };
    };
    let count = current.recruits().len();
    let scale = current
        .recruits()
        .iter()
        .flat_map(|recruit| Stat::ALL.map(|stat| recruit.character.stats.get(stat)))
        .max()
        .unwrap_or(0)
        .max(10);
    let shown = viewing().and_then(|name| {
        current
            .recruits()
            .iter()
            .find(|recruit| recruit.character.name == name)
            .cloned()
    });

    rsx! {
        div { class: "pr-screen",
            header { class: "pr-screen__head",
                div {
                    h1 { class: "pr-screen__title", "Paragon Radios" }
                    p { class: "pr-screen__sub", "Your roster: {count} of {ROSTER_SIZE} characters" }
                }
                button {
                    class: "seg",
                    r#type: "button",
                    onclick: move |_| open.set(false),
                    "Back to the planner"
                }
            }

            CityMapView {}

            if let Some(notice) = notice() {
                match notice {
                    Notice::Done(text) => rsx! { p { class: "pr-notice", role: "status", "{text}" } },
                    Notice::Refused(text) => rsx! { p { class: "pr-notice pr-notice--refused", role: "alert", "{text}" } },
                }
            }

            if count == 0 {
                p { class: "pr-screen__status", "No characters yet. Add up to {ROSTER_SIZE} of your level 50 characters below." }
            }

            if count > 0 {
                div { class: "pr-row",
                    for recruit in current.recruits().iter().cloned() {
                        RosterCard {
                            key: "{recruit.character.name}",
                            recruit: recruit.clone(),
                            scale,
                            on_open: move |name: String| {
                                notice.set(None);
                                portrait_for.set(None);
                                portrait_link.set(String::new());
                                viewing.set(Some(name));
                            },
                        }
                    }
                }
            }

            if let Some(recruit) = shown {
                StatusPanel {
                    recruit,
                    scale,
                    notice: notice(),
                    editing: portrait_for().is_some(),
                    busy: busy(),
                    link: portrait_link(),
                    on_close: move |_| {
                        viewing.set(None);
                        portrait_for.set(None);
                    },
                    on_edit: move |name: Option<String>| {
                        portrait_link.set(String::new());
                        portrait_for.set(name);
                    },
                    on_link: move |text: String| portrait_link.set(text),
                    on_attach: move |name: String| attach_portrait.call(name),
                    on_remove: move |name: String| {
                        viewing.set(None);
                        change(&mut |roster| {
                            roster.remove(&name);
                            Ok(format!("{name} left the roster."))
                        })
                    },
                }
            }

            if current.is_full() {
                p { class: "pr-screen__status", "The roster is full. Remove a character to add another." }
            } else {
                section { class: "pr-add",
                    h2 { class: "pr-add__title", "Add a character" }
                    p { class: "pr-add__hint", "Level 50 builds only. Each character's stats come from the powers they took." }
                    label { class: "pr-add__label", r#for: "pr-paste",
                        "Paste a link from the vault's Send to Sidekick button, a Sidekick share link, or a build"
                    }
                    textarea {
                        id: "pr-paste",
                        class: "pr-add__paste",
                        rows: 3,
                        value: "{paste}",
                        oninput: move |e| paste.set(e.value()),
                    }
                    div { class: "pr-add__row",
                        button {
                            class: "seg is-primary",
                            r#type: "button",
                            disabled: busy() || paste().trim().is_empty(),
                            onclick: move |_| add.call(paste.peek().clone()),
                            "Add"
                        }
                        label { class: "seg pr-add__file",
                            "Open a build file…"
                            input {
                                key: "{file_reads()}",
                                r#type: "file",
                                accept: ADD_ACCEPT,
                                disabled: busy(),
                                onchange: move |evt| async move {
                                    let Some(file) = evt.files().into_iter().next() else {
                                        return;
                                    };
                                    file_reads += 1;
                                    match file.read_string().await {
                                        Ok(text) => add.call(text),
                                        Err(_) => notice.set(Some(Notice::Refused(
                                            "That file could not be read as text.".into(),
                                        ))),
                                    }
                                },
                            }
                        }
                        button {
                            class: "seg",
                            r#type: "button",
                            disabled: busy(),
                            onclick: list_saved,
                            "From My Builds…"
                        }
                    }
                    if busy() {
                        p { class: "pr-screen__status", "Reading the build…" }
                    }
                    match saved() {
                        None => rsx! {},
                        Some(SavedList::Loading) => rsx! { p { class: "pr-screen__status", "Loading My Builds…" } },
                        Some(SavedList::Failed(reason)) => rsx! {
                            p { class: "pr-notice pr-notice--refused", "My Builds could not be loaded: {reason}" }
                        },
                        Some(SavedList::Ready(rows)) => rsx! {
                            div { class: "pr-saved",
                                div { class: "pr-saved__head",
                                    span { "Level 50 builds in My Builds" }
                                    button { class: "seg", r#type: "button", onclick: move |_| saved.set(None), "Close" }
                                }
                                if rows.is_empty() {
                                    p { class: "pr-screen__status", "No level 50 builds in My Builds." }
                                }
                                for row in rows {
                                    button {
                                        key: "{row.id}",
                                        class: "pr-saved__row",
                                        r#type: "button",
                                        disabled: busy(),
                                        onclick: {
                                            let id = row.id.clone();
                                            move |_| take_saved.call(id.clone())
                                        },
                                        span { class: "pr-saved__name", "{row.name}" }
                                        span { class: "pr-saved__sets",
                                            "{row.archetype_name} · {row.primary_name} / {row.secondary_name}"
                                        }
                                    }
                                }
                            }
                        },
                    }
                }
            }
        }
    }
}

#[component]
fn RosterCard(recruit: Recruit, scale: u32, on_open: EventHandler<String>) -> Element {
    let name = recruit.character.name.clone();
    let availability = recruit.availability();
    rsx! {
        button {
            class: "pr-tile",
            r#type: "button",
            "aria-label": "{name}, {availability.label()}. Open details",
            onclick: move |_| on_open.call(name.clone()),
            Portrait { character: recruit.character.clone(), class: "pr-tile__portrait" }
            span { class: "pr-tile__name", "{recruit.character.name}" }
            StatRadar { stats: recruit.character.stats, scale, size: 72, labels: false }
            span { class: "pr-chip pr-chip--{availability:?}", "{availability.label()}" }
        }
    }
}

#[component]
fn Portrait(character: Character, class: String) -> Element {
    let portrait = character
        .portrait_url
        .clone()
        .filter(|url| is_vault_portrait(url));
    let initial = character
        .name
        .chars()
        .next()
        .unwrap_or('?')
        .to_uppercase()
        .to_string();
    let framed = character
        .portrait_frame
        .filter(|frame| frame.width > 0 && frame.height > 0);
    rsx! {
        match (portrait, framed) {
            (Some(url), Some(frame)) => {
                let width = 1_000_000.0 / f64::from(frame.width);
                let left = 100.0 * f64::from(frame.left) / f64::from(frame.width);
                let top = 100.0 * f64::from(frame.top) / f64::from(frame.height);
                rsx! {
                    span { class: "{class} pr-face",
                        img {
                            class: "pr-face__img",
                            src: "{url}",
                            alt: "",
                            style: "width: {width:.2}%; left: -{left:.2}%; top: -{top:.2}%;",
                        }
                    }
                }
            }
            (Some(url), None) => rsx! { img { class: "{class}", src: "{url}", alt: "" } },
            (None, _) => rsx! { span { class: "{class} pr-portrait--empty", "{initial}" } },
        }
    }
}

#[component]
fn StatRadar(stats: StatLine, scale: u32, size: u32, labels: bool) -> Element {
    let centre = f64::from(size) / 2.0;
    let radius = centre * if labels { 0.5 } else { 0.9 };
    // A pentagon reaches further up than down, so the labelled chart sits high and short.
    let (middle, height) = if labels {
        (f64::from(size) * 0.4, f64::from(size) * 0.73)
    } else {
        (centre, f64::from(size))
    };
    let corner = |index: usize, share: f64| {
        let angle = std::f64::consts::TAU * index as f64 / 5.0 - std::f64::consts::FRAC_PI_2;
        (
            centre + radius * share * angle.cos(),
            middle + radius * share * angle.sin(),
        )
    };
    let ring = |share: f64| {
        (0..5)
            .map(|i| {
                let (x, y) = corner(i, share);
                format!("{x:.1},{y:.1}")
            })
            .collect::<Vec<_>>()
            .join(" ")
    };
    let shape = Stat::ALL
        .iter()
        .enumerate()
        .map(|(i, stat)| {
            let share = (f64::from(stats.get(*stat)) / f64::from(scale)).min(1.0);
            let (x, y) = corner(i, share);
            format!("{x:.1},{y:.1}")
        })
        .collect::<Vec<_>>()
        .join(" ");
    let summary = Stat::ALL
        .iter()
        .map(|stat| format!("{} {}", stat_label(*stat), stats.get(*stat)))
        .collect::<Vec<_>>()
        .join(", ");
    rsx! {
        svg {
            class: "pr-radar",
            width: "{size}",
            height: "{height:.0}",
            view_box: "0 0 {size} {height:.0}",
            role: "img",
            "aria-label": "{summary}",
            polygon { class: "pr-radar__grid", points: "{ring(1.0)}" }
            polygon { class: "pr-radar__grid", points: "{ring(0.5)}" }
            for i in 0..5 {
                {
                    let (x, y) = corner(i, 1.0);
                    rsx! { line { class: "pr-radar__axis", x1: "{centre}", y1: "{middle}", x2: "{x:.1}", y2: "{y:.1}" } }
                }
            }
            polygon { class: "pr-radar__shape", points: "{shape}" }
            if labels {
                for (i, stat) in Stat::ALL.iter().enumerate() {
                    {
                        let (x, y) = corner(i, 1.35);
                        rsx! {
                            text { class: "pr-radar__label", x: "{x:.1}", y: "{y + 4.0:.1}", text_anchor: "middle",
                                "{stat_label(*stat)} {stats.get(*stat)}"
                            }
                        }
                    }
                }
            }
        }
    }
}

#[component]
#[allow(clippy::too_many_arguments)]
fn StatusPanel(
    recruit: Recruit,
    scale: u32,
    notice: Option<Notice>,
    editing: bool,
    busy: bool,
    link: String,
    on_close: EventHandler<()>,
    on_edit: EventHandler<Option<String>>,
    on_link: EventHandler<String>,
    on_attach: EventHandler<String>,
    on_remove: EventHandler<String>,
) -> Element {
    let character = recruit.character.clone();
    let name = character.name.clone();
    let availability = recruit.availability();
    let identity = match character.origin.as_deref() {
        Some(origin) => format!("{} · {}", title(&character.archetype), title(origin)),
        None => title(&character.archetype),
    };
    let themes = character
        .themes
        .iter()
        .map(|theme| title(&format!("{theme:?}")))
        .collect::<Vec<_>>()
        .join(", ");

    rsx! {
        div { class: "pr-backdrop", onclick: move |_| on_close.call(()),
            div {
                class: "pr-panel",
                role: "dialog",
                "aria-modal": "true",
                "aria-label": "{name}",
                onclick: move |e| e.stop_propagation(),
                header { class: "pr-panel__head",
                    h2 { class: "pr-panel__name", "{name}" }
                    button { class: "seg", r#type: "button", onclick: move |_| on_close.call(()), "Close" }
                }
                if let Some(notice) = notice {
                    match notice {
                        Notice::Done(text) => rsx! { p { class: "pr-notice", role: "status", "{text}" } },
                        Notice::Refused(text) => rsx! { p { class: "pr-notice pr-notice--refused", role: "alert", "{text}" } },
                    }
                }
                div { class: "pr-panel__body",
                    Portrait { character: character.clone(), class: "pr-panel__portrait" }
                    div { class: "pr-panel__facts",
                        p { class: "pr-card__line", "{identity}" }
                        p { class: "pr-panel__status",
                            span { class: "pr-chip pr-chip--{availability:?}", "{availability.label()}" }
                            " Level {recruit.progress.level} · {recruit.progress.experience} experience"
                        }
                        StatRadar { stats: character.stats, scale, size: 220, labels: true }
                        p { class: "pr-card__line", "Themes: {themes}" }
                        p { class: "pr-card__line", "Travel: {travel_label(character.travel)}" }
                    }
                }
                if editing {
                    div { class: "pr-card__portrait-form",
                        label { class: "pr-add__label", r#for: "pr-link",
                            "Paste the link to this character's page on the Homecoming Vault"
                        }
                        p { class: "pr-add__hint",
                            "Or the portrait picture's own address: on the vault page, right-click the portrait (long-press on a phone) and copy the image address."
                        }
                        input {
                            id: "pr-link",
                            r#type: "url",
                            value: "{link}",
                            placeholder: "https://hcvault.cityofheroes.dev/character/…",
                            oninput: move |e| on_link.call(e.value()),
                        }
                        div { class: "pr-add__row",
                            button {
                                class: "seg is-primary",
                                r#type: "button",
                                disabled: busy || link.trim().is_empty(),
                                onclick: {
                                    let name = name.clone();
                                    move |_| on_attach.call(name.clone())
                                },
                                "Use this portrait"
                            }
                            button { class: "seg", r#type: "button", onclick: move |_| on_edit.call(None), "Cancel" }
                        }
                    }
                } else {
                    div { class: "pr-add__row",
                        button {
                            class: "seg",
                            r#type: "button",
                            onclick: {
                                let name = name.clone();
                                move |_| on_edit.call(Some(name.clone()))
                            },
                            if character.portrait_url.is_some() { "Change portrait" } else { "Add portrait" }
                        }
                        button {
                            class: "seg",
                            r#type: "button",
                            onclick: {
                                let name = name.clone();
                                move |_| on_remove.call(name.clone())
                            },
                            "Remove"
                        }
                    }
                }
            }
        }
    }
}

async fn recruit_from(
    text: &str,
    loaded: Option<Db>,
    loaded_id: DatasetId,
) -> Result<Recruit, String> {
    let text = crate::build_io::read_pasted(text)
        .map_err(|error| crate::build_io::paste_refusal(&error))?;
    let fork = match crate::build_io::open_route(&text, loaded_id) {
        OpenRoute::SwitchTo(fork) | OpenRoute::MoveTo(fork) => fork,
        _ => loaded_id,
    };
    let database: Arc<PowerDatabase> = match loaded {
        Some(Db(database)) if fork == loaded_id => database,
        _ => crate::data_source::load(fork).await?,
    };
    let mut build = crate::build_file::decode_import(&text, &database, fork)
        .map_err(|error| error.to_string())?
        .build;
    crate::inherents::sync(&mut build, &database);
    crate::granted_powers::sync(&mut build, &database);
    let table = StatTable::bundled().map_err(|error| error.to_string())?;
    let character =
        character_from_build(&build, &database, &table).map_err(|error| error.to_string())?;
    let build = skif::encode(&build, &database).map_err(|error| format!("{error:?}"))?;
    Ok(Recruit::new(character, build))
}

/// The saved roster, and whether one was there but unreadable.
async fn load() -> (Roster, bool) {
    let js = format!(
        "try {{ return localStorage.getItem({KEY_ROSTER:?}); }} catch (_) {{ return null; }}"
    );
    let Ok(value) = document::eval(&js).await else {
        return (Roster::default(), false);
    };
    match value.as_str() {
        None => (Roster::default(), false),
        Some(text) => match Roster::decode(text) {
            Some(roster) => (roster, false),
            None => (Roster::default(), true),
        },
    }
}

fn save(roster: &Roster) {
    let json = roster.encode();
    crate::storage::commit(format!(
        "try {{ localStorage.setItem({KEY_ROSTER:?}, {json:?}); }} catch (_) {{}}"
    ));
}

fn stat_label(stat: Stat) -> &'static str {
    match stat {
        Stat::Offense => "Offense",
        Stat::Defense => "Defense",
        Stat::Mobility => "Mobility",
        Stat::Support => "Support",
        Stat::Control => "Control",
    }
}

fn travel_label(travel: TravelStyle) -> &'static str {
    match travel {
        TravelStyle::Running => "Running",
        TravelStyle::SuperJump => "Super jump",
        TravelStyle::Flight => "Flight",
        TravelStyle::SuperSpeed => "Super speed",
        TravelStyle::Teleport => "Teleport",
    }
}

/// `"arachnos_soldier"` → `"Arachnos Soldier"`.
fn title(id: &str) -> String {
    id.split(['_', '-', ' '])
        .filter(|word| !word.is_empty())
        .map(|word| {
            let mut chars = word.chars();
            chars
                .next()
                .map(|first| first.to_uppercase().chain(chars).collect::<String>())
                .unwrap_or_default()
        })
        .collect::<Vec<_>>()
        .join(" ")
}

#[component]
fn CityMapView() -> Element {
    let map = use_hook(|| CityMap::bundled().ok());
    let mut names = use_signal(|| false);
    let Some(map) = map else {
        return rsx! { p { class: "pr-screen__status", "The city map could not be read." } };
    };
    rsx! {
        section { class: "pr-map-wrap",
            div {
                class: "pr-map",
                style: "aspect-ratio: {map.width} / {map.height};",
                img { class: "pr-map__art", src: CITY_MAP_ART, alt: "Map of Paragon City" }
                for district in map.districts.iter() {
                    {
                        let (x, y) = map.place(district);
                        rsx! {
                            div {
                                key: "{district.id}",
                                class: "pr-pin",
                                "data-district": "{district.id}",
                                title: CityMap::label(district),
                                style: "left: {x * 100.0}%; top: {y * 100.0}%;",
                                span { class: "pr-pin__dot" }
                                if names() {
                                    span { class: "pr-pin__name", "{district.name}" }
                                }
                            }
                        }
                    }
                }
            }
            label { class: "pr-map__toggle",
                input {
                    r#type: "checkbox",
                    checked: names(),
                    onchange: move |e| names.set(e.checked()),
                }
                "Show district names"
            }
        }
    }
}

#[derive(Deserialize)]
struct OpaqueGrid {
    columns: usize,
    cells: String,
}

/// Which cells of the portrait, shrunk to a quarter, are see-through. The vault lets any site read them.
async fn measure_portrait(url: &str) -> Option<PortraitFrame> {
    let url = serde_json::to_string(url).ok()?;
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
img.onerror = () => dioxus.send(null);
img.src = {url};"#
    );
    let mut eval = document::eval(&js);
    let grid: Option<OpaqueGrid> = eval.recv().await.ok()?;
    let grid = grid?;
    let opaque: Vec<bool> = grid.cells.bytes().map(|cell| cell == b'1').collect();
    portrait_frame(&opaque, grid.columns)
}
