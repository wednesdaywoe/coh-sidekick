//! The page: drop or choose the Homecoming folder, read both layers' archives, and count the
//! costume parts the game offers. Shares Pigg Wrangler's page styles (`pigg-page__*`) for the
//! parts that look the same: header, drop box, phone message.

use super::find_layers;
use crate::pigg_wrangler::browser_files::{self, Picked};
use crate::pigg_wrangler::thousands;
use coh_costume::{parse_costumes, BodyType, Menu};
use coh_pigg::PiggEntry;
use dioxus::prelude::*;
use futures_util::StreamExt;
use std::collections::HashSet;

enum Stage {
    Start,
    Reading { done: usize, total: usize },
    Failed(String),
    Ready { parts: usize, archives: usize },
}

/// The page root. Pigg Wrangler's drop listener marks it while a folder is dragged over.
const PAGE_ID: &str = "costume-page";

#[component]
pub fn Page() -> Element {
    let stage = use_signal(|| Stage::Start);
    // Runs here, not in the button that starts it, so it outlives the button (as Pigg Wrangler).
    let loader = use_coroutine(move |mut picks: UnboundedReceiver<Picked>| async move {
        while let Some(picked) = picks.next().await {
            load(picked, stage).await;
        }
    });
    use_future(move || {
        let mut stage = stage;
        async move {
            loop {
                match browser_files::next_drop(PAGE_ID).await {
                    Ok(Some(picked)) => loader.send(picked),
                    Ok(None) => {}
                    Err(reason) => stage.set(Stage::Failed(reason)),
                }
            }
        }
    });

    rsx! {
        document::Title { "Costume Browser · CoH Sidekick" }
        div { class: "pigg-page", id: PAGE_ID,
            header { class: "pigg-page__head",
                a { class: "pigg-page__back", href: "/", "← Back to the planner" }
                h1 { class: "pigg-page__name", "Costume Browser" }
                p { class: "pigg-page__about",
                    "Search and view every costume part from your game install."
                }
            }
            main { class: "pigg-page__body",
                // Shown on touch screens only (app.css): no phone or tablet can install the game.
                p { class: "pigg-page__touch",
                    "The Costume Browser reads the game's files from your computer, so it needs a \
                     Windows, Mac or Linux computer with Homecoming installed."
                }
                div { class: "pigg-page__workspace", Workspace { stage } }
            }
        }
    }
}

#[component]
fn Workspace(stage: Signal<Stage>) -> Element {
    match &*stage.read() {
        Stage::Start => rsx! {
            p { class: "pigg-page__lead",
                "The Costume Browser reads the costume parts straight from your Homecoming \
                 install. Nothing is uploaded."
            }
            div { class: "pigg-page__drop",
                p { class: "pigg-page__drop-title", "Drag your Homecoming folder onto this page" }
                ChooseFolder { stage, again: false }
            }
            FolderHelp {}
        },
        Stage::Reading { done, total } => rsx! {
            p { class: "pigg-page__status", role: "status",
                if *total == 0 {
                    "Looking for game archives…"
                } else {
                    "Reading archive {done + 1} of {total}…"
                }
            }
        },
        Stage::Failed(reason) => rsx! {
            p { class: "pigg-page__status pigg-page__status--error", role: "alert", "{reason}" }
            ChooseFolder { stage, again: true }
            FolderHelp {}
        },
        Stage::Ready { parts, archives } => {
            let parts = thousands(*parts);
            let archives = thousands(*archives);
            rsx! {
                p { class: "pigg-page__status", role: "status",
                    "Found {parts} costume parts in your Homecoming install ({archives} archives read)."
                }
                p { class: "pigg-page__lead",
                    "Searching and viewing them is still being built."
                }
            }
        }
    }
}

/// Chrome and Edge's folder picker. Other browsers' file inputs hand over names without their
/// folders, and Homecoming's two layers hold files of the same names, so there it is drag only.
#[component]
fn ChooseFolder(stage: Signal<Stage>, again: bool) -> Element {
    let loader = use_coroutine_handle::<Picked>();
    if !browser_files::has_directory_picker() {
        return rsx! {
            p { class: "pigg-page__drop-or",
                "In this browser, dragging is the only way in. Chrome and Edge also have a button."
            }
        };
    }
    let label = if again {
        "Choose a different folder…"
    } else {
        "Choose your Homecoming folder…"
    };
    rsx! {
        if !again {
            p { class: "pigg-page__drop-or", "or" }
        }
        button {
            class: "pigg-page__choose",
            r#type: "button",
            onclick: move |_| async move {
                match browser_files::pick_directory().await {
                    Ok(Some(picked)) => loader.send(picked),
                    Ok(None) => {}
                    Err(reason) => stage.set(Stage::Failed(reason)),
                }
            },
            "{label}"
        }
    }
}

#[component]
fn FolderHelp() -> Element {
    rsx! {
        section { class: "pigg-page__help",
            h2 { "Where is the Homecoming folder?" }
            ul {
                li {
                    strong { "Windows: " }
                    "usually "
                    code { "C:\\Games\\Homecoming" }
                    ". If you installed it somewhere else, right-click your Homecoming shortcut \
                     and choose Open file location."
                }
                li {
                    strong { "Mac: " }
                    "inside your Library folder, which Finder hides. In Finder, press ⌘⇧G (Go to \
                     Folder), paste "
                    code { "~/Library/Application Support/LaunchCat" }
                    " and press Return, then drag the coh folder onto this page."
                }
                li {
                    strong { "Linux (Wine): " }
                    "usually "
                    code { "~/.wine/drive_c/Games/Homecoming" }
                    ". Press Ctrl+H in your file manager to show folders whose names start with a dot."
                }
            }
            p {
                "The page needs the whole Homecoming folder: the game's files are split between \
                 assets/live and assets/issue24, and it reads both. The files are read in your \
                 browser and never leave your computer."
            }
        }
    }
}

/// Reads every archive's table of contents in both layers, live first, then the costume table
/// from the first archive that holds it, so live's copy wins.
async fn load(picked: Picked, mut stage: Signal<Stage>) {
    stage.set(Stage::Reading { done: 0, total: 0 });
    let paths: Vec<String> = picked.found.iter().map(|(path, _)| path.clone()).collect();
    let layers = match find_layers(&picked.root, &paths) {
        Ok(layers) => layers,
        Err(reason) => return stage.set(Stage::Failed(reason)),
    };
    let order: Vec<usize> = layers.live.iter().chain(&layers.base).copied().collect();
    let total = order.len();
    let mut archives: Vec<(&web_sys::File, Vec<PiggEntry>)> = Vec::with_capacity(total);
    for (done, index) in order.into_iter().enumerate() {
        stage.set(Stage::Reading { done, total });
        let (path, file) = &picked.found[index];
        match browser_files::read_index(file).await {
            Ok(entries) => archives.push((file, entries)),
            Err(reason) => {
                return stage.set(Stage::Failed(format!(
                    "{path} would not open ({reason}). The Homecoming launcher's Verify option \
                     repairs damaged game files."
                )))
            }
        }
    }
    let costume_table = archives.iter().find_map(|(file, entries)| {
        entries
            .iter()
            .find(|entry| entry.path.eq_ignore_ascii_case("bin/costume.bin"))
            .map(|entry| (*file, entry))
    });
    let Some((file, entry)) = costume_table else {
        return stage.set(Stage::Failed(
            "Neither assets/live nor assets/issue24 holds the game's costume table \
             (bin/costume.bin). The Homecoming launcher's Verify option repairs missing files."
                .to_string(),
        ));
    };
    let bodies = match browser_files::read_entry(file, entry).await {
        Ok(bytes) => parse_costumes(&bytes).map_err(|error| error.to_string()),
        Err(reason) => Err(reason),
    };
    match bodies {
        Ok(bodies) => stage.set(Stage::Ready {
            parts: distinct_parts(&bodies),
            archives: total,
        }),
        Err(reason) => stage.set(Stage::Failed(format!(
            "The game's costume table could not be read: {reason}. A game update may have \
             changed it; please report this."
        ))),
    }
}

/// Parts counted once per body type: the game lists one part under many menus (about six times
/// over). The effect file counts too: Alpha's and Atomic's "Left Eye" auras differ only there.
fn distinct_parts(bodies: &[BodyType]) -> usize {
    fn walk<'a>(menu: &'a Menu, out: &mut Vec<&'a Menu>) {
        out.push(menu);
        for group in &menu.linked_groups {
            for inner in &group.menus {
                walk(inner, out);
            }
        }
    }
    let mut seen = HashSet::new();
    for body in bodies {
        let mut menus = Vec::new();
        for category in body
            .origins
            .iter()
            .flat_map(|origin| &origin.regions)
            .flat_map(|region| &region.categories)
        {
            for menu in &category.menus {
                walk(menu, &mut menus);
            }
        }
        for menu in menus {
            for part in &menu.parts {
                seen.insert((
                    body.name.as_str(),
                    menu.body_part.as_str(),
                    part.display_name.as_str(),
                    part.model.as_str(),
                    part.texture_1.as_str(),
                    part.texture_2.as_str(),
                    part.fx.as_str(),
                ));
            }
        }
    }
    seen.len()
}
