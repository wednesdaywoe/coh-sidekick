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
    after_mission, character_from_build, downtime_line, event_state_at, is_vault_portrait,
    pick_chatter_line, portrait_frame, Availability, Blanks, Board, Character, ChatLog,
    ChatterBook, CityMap, EventBook, EventState, Outcome, PersonalityTag, PortraitFrame, Progress,
    Recruit, Roster, Said, Stat, StatLine, StatTable, TravelStyle, Trigger, Voice,
    DOWNTIME_EVERY_MS, LIVE_LIMIT, MAX_LEVEL, MAX_TAGS, PORTRAIT_HOST, ROSTER_SIZE, TEAM_LIMIT,
};
use serde::Deserialize;
use std::collections::BTreeSet;
use std::sync::Arc;

mod dispatch;

use dispatch::DispatchPanel;

static CITY_MAP_ART: Asset = asset!("/assets/img/paragon-radios-map.svg");
const KEY_ROSTER: &str = "sk-paragon-radios-roster";
const KEY_BOARD: &str = "sk-paragon-radios-board";
const KEY_CHAT: &str = "sk-paragon-radios-chatter";
/// Bubbles over the map at once; older ones wait in the log.
const BUBBLES: usize = 3;
const ADD_ACCEPT: &str = ".skif,.mbd,.mxd,.txt,application/json,text/plain";
const VAULT_PAGE: &str = "https://hcvault.cityofheroes.dev/character/";
const LOOKUP_UNAVAILABLE: &str = "Sidekick can't look up a portrait from a vault page yet. Paste the portrait picture's own address instead.";

/// Whether the game is on screen. Provided by the shell, raised by the menu row.
#[derive(Clone, Copy)]
pub struct GameOpen(pub Signal<bool>);

pub const ENABLED: bool = false;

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
    if !ENABLED {
        return rsx! {};
    }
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
    if !ENABLED || !open() {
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
    let mut dispatching = use_signal(|| Option::<u64>::None);
    let mut team = use_signal(Vec::<String>::new);
    let mut chat = use_signal(ChatLog::default);
    let mut log_open = use_signal(|| false);
    let mut measured = use_signal(BTreeSet::<String>::new);
    let book = use_hook(|| EventBook::bundled().ok().map(Arc::new));
    let city = use_hook(|| CityMap::bundled().ok().map(Arc::new));
    let chatter = use_hook(|| ChatterBook::bundled().ok().map(Arc::new));
    let mut board = use_signal(|| Option::<Board>::None);
    let mut now = use_signal(now_ms);

    // The radio. Ticks once a second on the wall clock and waits while the page is hidden.
    use_future({
        let (book, city, chatter) = (book.clone(), city.clone(), chatter.clone());
        move || {
            let (book, city, chatter) = (book.clone(), city.clone(), chatter.clone());
            async move {
                chat.set(load_chat().await.unwrap_or_default());
                let (Some(book), Some(city)) = (book, city) else {
                    return;
                };
                let at = now_ms();
                let mut loaded = load_board().await.unwrap_or_else(|| Board::new(at, at));
                loaded.come_back(at);
                loaded.advance(at, &book, &city);
                save_board(&loaded);
                board.set(Some(loaded));
                let mut eval = document::eval(
                    "if (window.__prTick) {\
                       clearInterval(window.__prTick);\
                       document.removeEventListener('visibilitychange', window.__prSeen);\
                     }\
                     window.__prSeen = () => dioxus.send(document.hidden ? 'hidden' : 'visible');\
                     document.addEventListener('visibilitychange', window.__prSeen);\
                     window.__prTick = setInterval(() => dioxus.send('tick'), 1000);",
                );
                while let Ok(message) = eval.recv::<String>().await {
                    let at = now_ms();
                    now.set(at);
                    let Some(mut next) = board.peek().clone() else {
                        continue;
                    };
                    let seen = match message.as_str() {
                        "hidden" => {
                            next.step_away(at);
                            true
                        }
                        "visible" => {
                            next.come_back(at);
                            true
                        }
                        _ => false,
                    };
                    let mut changed = next.advance(at, &book, &city) || seen;
                    // Experience and chatter wait on the board until the roster has loaded.
                    let loaded_roster = roster.peek().clone();
                    if let Some(mut people) = loaded_roster {
                        let mut log = chat.peek().clone();
                        let paid = next.collect_experience(at);
                        if !paid.is_empty() {
                            let mut risen = Vec::new();
                            for payout in &paid {
                                for hero in &payout.heroes {
                                    if people.gain_experience(hero, payout.experience) > 0 {
                                        risen.push(hero.clone());
                                    }
                                }
                                let Some(outcome) = payout.outcome else {
                                    continue;
                                };
                                people.count_together(&payout.heroes);
                                let Some(lines) = chatter.as_deref() else {
                                    continue;
                                };
                                let place = city
                                    .district(&payout.district)
                                    .map_or("the city", |d| d.name.as_str());
                                let said = after_mission(
                                    lines,
                                    &voices(&people, &payout.heroes),
                                    outcome == Outcome::Resolved,
                                    place,
                                    |a, b| people.together(a, b),
                                    payout.call ^ payout.ended_at.rotate_left(21),
                                );
                                if let Some((speaker, line)) = said {
                                    log.push(Said { speaker, line, at });
                                }
                            }
                            save(&people);
                            roster.set(Some(people.clone()));
                            if !risen.is_empty() {
                                notice.set(Some(Notice::Done(format!(
                                    "{} reached a new level. Open their card to place a stat point.",
                                    risen.join(" and ")
                                ))));
                            }
                            changed = true;
                        }
                        // Someone idle speaks up every couple of minutes of play.
                        let slot = next.play_ms(at) / DOWNTIME_EVERY_MS;
                        if slot > log.downtime_slot {
                            log.downtime_slot = slot;
                            if let Some(lines) = chatter.as_deref() {
                                let idle: Vec<String> = people
                                    .recruits()
                                    .iter()
                                    .map(|r| r.character.name.clone())
                                    .filter(|name| {
                                        next.availability(name, at) == Availability::Available
                                    })
                                    .collect();
                                let everyone: Vec<&str> = people
                                    .recruits()
                                    .iter()
                                    .map(|r| r.character.name.as_str())
                                    .collect();
                                let said =
                                    downtime_line(lines, &voices(&people, &idle), &everyone, slot);
                                if let Some((speaker, line)) = said {
                                    log.push(Said { speaker, line, at });
                                }
                            }
                        }
                        if log != *chat.peek() {
                            save_chat(&log);
                            chat.set(log);
                        }
                    }
                    if changed {
                        save_board(&next);
                        board.set(Some(next));
                    }
                }
            }
        }
    });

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
        .flat_map(|recruit| {
            let stats = recruit.hero().stats;
            Stat::ALL.map(|stat| stats.get(stat))
        })
        .max()
        .unwrap_or(0)
        .max(10);
    let at = now();
    let current_roster = current.recruits().to_vec();
    let said = chat().said.len();
    let free = |name: &str| {
        board
            .read()
            .as_ref()
            .map_or(Availability::Available, |b| b.availability(name, at))
    };
    let (calls, tokens, radio_line, paused) = match (board(), book.as_deref(), city.as_deref()) {
        (Some(current), Some(book), Some(city)) => {
            let play = current.play_ms(at);
            let mut live = 0;
            let calls: Vec<CallMarker> = current
                .events()
                .iter()
                .filter_map(|event| {
                    let state = event_state_at(event, play);
                    let finished = match event.settled {
                        Some((_, at)) => at,
                        None => event.spawned_at + event.duration_ms,
                    };
                    if !state.is_live() && play >= finished + RESULT_FOR_MS {
                        return None;
                    }
                    live += usize::from(state.is_live());
                    let template = book.events.iter().find(|t| t.id == event.template)?;
                    let district = city.district(&event.district)?;
                    let (x, y) = city.place(district);
                    let team = current
                        .dispatches()
                        .iter()
                        .find(|d| d.call == event.id)
                        .filter(|_| state.is_live())
                        .map(|d| {
                            if d.turned_back() {
                                "a team on the way that won't make it"
                            } else if play < d.engaged_at {
                                "team on the way"
                            } else {
                                "team on the scene"
                            }
                        });
                    let status = match state {
                        EventState::Resolved => "resolved".to_string(),
                        EventState::Failed => "failed".to_string(),
                        EventState::Expired => "ran out".to_string(),
                        _ => format!(
                            "{} left{}{}",
                            clock_text(event.remaining_ms(play)),
                            if state == EventState::Escalated {
                                ", escalated"
                            } else {
                                ""
                            },
                            team.map(|t| format!(", {t}")).unwrap_or_default()
                        ),
                    };
                    Some(CallMarker {
                        id: event.id,
                        x,
                        y,
                        threat: template.threat,
                        label: format!(
                            "{}, {}: threat {}, {status}",
                            template.name, district.name, template.threat
                        ),
                        share_left: event.share_left(play),
                        state,
                        engaged: team.is_some(),
                    })
                })
                .collect();
            let tokens: Vec<HeroToken> = current
                .dispatches()
                .iter()
                .flat_map(|d| {
                    d.heroes
                        .iter()
                        .enumerate()
                        .map(move |(slot, hero)| (d, slot, hero))
                })
                .filter_map(|(d, slot, (name, trip))| {
                    let leg = d.leg(trip, play)?;
                    let character = current_roster
                        .iter()
                        .find(|r| &r.character.name == name)?
                        .character
                        .clone();
                    let (x, y) = city.share(leg.position(play));
                    let there = leg == *trip && play >= trip.arrives_at();
                    let route = (!there).then(|| {
                        leg.path()
                            .iter()
                            .map(|p| format!("{:.0},{:.0}", p[0], p[1]))
                            .collect::<Vec<_>>()
                            .join(" ")
                    });
                    Some(HeroToken {
                        character,
                        x,
                        y,
                        slot,
                        there,
                        route,
                    })
                })
                .collect();
            let line = if current.is_held() {
                "Paused. The city waits until you resume.".to_string()
            } else if live >= LIVE_LIMIT {
                format!("{live} calls on the radio.")
            } else {
                format!(
                    "{live} of {LIVE_LIMIT} calls on the radio · next call in {}",
                    clock_text(current.next_call_in(at))
                )
            };
            (calls, tokens, line, current.is_held())
        }
        _ => (Vec::new(), Vec::new(), "Tuning in…".to_string(), false),
    };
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
                div { class: "pr-add__row",
                    if let Some(held) = board().map(|current| current.is_held()) {
                        button {
                            class: "seg",
                            r#type: "button",
                            onclick: move |_| {
                                let at = now_ms();
                                let Some(mut next) = board.peek().clone() else { return };
                                if next.is_held() {
                                    next.release(at);
                                } else {
                                    next.hold(at);
                                }
                                save_board(&next);
                                board.set(Some(next));
                            },
                            if held { "Resume" } else { "Pause" }
                        }
                    }
                    button {
                        class: "seg",
                        r#type: "button",
                        onclick: move |_| {
                            if let Some(mut next) = board.peek().clone() {
                                next.step_away(now_ms());
                                save_board(&next);
                            }
                            document::eval(
                                "clearInterval(window.__prTick);\
                                 document.removeEventListener('visibilitychange', window.__prSeen);",
                            );
                            open.set(false);
                        },
                        "Back to the planner"
                    }
                }
            }

            div { class: "pr-radio",
                p { class: "pr-radio__line", role: "status", "{radio_line}" }
                button {
                    class: "pr-map__chat",
                    r#type: "button",
                    title: "Radio chatter",
                    "aria-label": "Radio chatter: {said} lines",
                    onclick: move |_| log_open.set(true),
                    svg { width: "18", height: "18", view_box: "0 0 24 24", "aria-hidden": "true",
                        path {
                            d: "M4 4h16a2 2 0 0 1 2 2v9a2 2 0 0 1-2 2H10l-5 4v-4H4a2 2 0 0 1-2-2V6a2 2 0 0 1 2-2z",
                            fill: "currentColor",
                        }
                    }
                    "Chatter"
                    if said > 0 {
                        span { class: "pr-map__chat-count", "{said}" }
                    }
                }
            }

            CityMapView {
                calls: calls.clone(),
                tokens,
                paused,
                bubbles: {
                    let log = chat();
                    let showing = log.showing(at);
                    showing[showing.len().saturating_sub(BUBBLES)..]
                        .iter()
                        .filter_map(|said| {
                            let character = current_roster
                                .iter()
                                .find(|r| r.character.name == said.speaker)?
                                .character
                                .clone();
                            Some(Bubble {
                                key: format!("{}-{}", said.at, said.speaker),
                                character,
                                line: said.line.clone(),
                            })
                        })
                        .collect::<Vec<_>>()
                },

                on_call: move |id: u64| {
                    notice.set(None);
                    team.set(Vec::new());
                    dispatching.set(Some(id));
                },
            }

            if log_open() {
                ChatLogPanel {
                    log: chat(),
                    roster: current_roster.clone(),
                    at,
                    on_close: move |_| log_open.set(false),
                }
            }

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
                            availability: free(&recruit.character.name),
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
                    partner: current
                        .recruits()
                        .iter()
                        .map(|r| r.character.name.clone())
                        .find(|n| n != &recruit.character.name),
                    chatter: chatter.clone(),
                    availability: free(&recruit.character.name),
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
                    on_spend: move |(name, stat): (String, Stat)| {
                        let mut next = roster.peek().clone().unwrap_or_default();
                        if next.spend_stat_point(&name, stat) {
                            save(&next);
                            roster.set(Some(next));
                        }
                    },
                    on_return: move |(name, stat): (String, Stat)| {
                        let mut next = roster.peek().clone().unwrap_or_default();
                        if next.return_stat_point(&name, stat) {
                            save(&next);
                            roster.set(Some(next));
                        }
                    },
                    on_tag: move |(name, tag, on): (String, PersonalityTag, bool)| {
                        let mut next = roster.peek().clone().unwrap_or_default();
                        if next.set_tag(&name, tag, on) {
                            save(&next);
                            roster.set(Some(next));
                        }
                    },
                    on_remove: move |name: String| {
                        viewing.set(None);
                        change(&mut |roster| {
                            roster.remove(&name);
                            Ok(format!("{name} left the roster."))
                        })
                    },
                }
            }

            if let (Some(call), Some(shown_board), Some(book), Some(city)) =
                (dispatching(), board(), book.clone(), city.clone())
            {
                DispatchPanel {
                    call,
                    board: shown_board,
                    recruits: current_roster.clone(),
                    team: team(),
                    at,
                    book: book.clone(),
                    city: city.clone(),
                    on_add: move |name: String| {
                        let mut next = team();
                        if next.len() < TEAM_LIMIT && !next.contains(&name) {
                            next.push(name);
                            team.set(next);
                        }
                    },
                    on_drop: move |name: String| team.write().retain(|n| n != &name),
                    on_send: {
                        let (book, city) = (book.clone(), city.clone());
                        let recruits = current_roster.clone();
                        move |_| {
                            let Some(mut next) = board.peek().clone() else { return };
                            let names = team();
                            let heroes: Vec<Character> = names
                                .iter()
                                .filter_map(|n| recruits.iter().find(|r| &r.character.name == n))
                                .map(Recruit::hero)
                                .collect();
                            let chosen: Vec<&Character> = heroes.iter().collect();
                            let at = now_ms();
                            match next.dispatch(call, &chosen, at, &book, &city) {
                                Ok(sent) => {
                                    let late = sent.turned_back();
                                    let wait = sent.engaged_at.saturating_sub(next.play_ms(at));
                                    let text = if late {
                                        format!(
                                            "Team sent, but the call runs out in {} before they're all there. They'll turn back then.",
                                            clock_text(wait)
                                        )
                                    } else {
                                        format!("Team sent: all on the scene in {}.", clock_text(wait))
                                    };
                                    notice.set(Some(Notice::Done(text)));
                                    save_board(&next);
                                    board.set(Some(next));
                                    now.set(at);
                                    team.set(Vec::new());
                                    dispatching.set(None);
                                }
                                Err(error) => notice.set(Some(Notice::Refused(error.to_string()))),
                            }
                        }
                    },
                    on_close: move |_| {
                        dispatching.set(None);
                        team.set(Vec::new());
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
fn RosterCard(
    recruit: Recruit,
    availability: Availability,
    scale: u32,
    on_open: EventHandler<String>,
) -> Element {
    let name = recruit.character.name.clone();
    let points = recruit.progress.unspent();
    rsx! {
        button {
            class: "pr-tile",
            r#type: "button",
            "aria-label": "{name}, {availability.label()}. Open details",
            onclick: move |_| on_open.call(name.clone()),
            Portrait { character: recruit.character.clone(), class: "pr-tile__portrait" }
            span { class: "pr-tile__name", "{recruit.character.name}" }
            StatRadar { stats: recruit.hero().stats, scale, size: 72, labels: false }
            span { class: "pr-tile__foot",
                span { class: "pr-chip pr-chip--{availability:?}", "{availability.label()}" }
                if points > 0 {
                    span { class: "pr-tile__points", title: "Stat points to place", "+{points}" }
                }
            }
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
fn StatRadar(
    stats: StatLine,
    scale: u32,
    size: u32,
    labels: bool,
    /// What a call asks, drawn as an outline behind the stats.
    target: Option<StatLine>,
) -> Element {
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
    let outline = |line: StatLine| {
        Stat::ALL
            .iter()
            .enumerate()
            .map(|(i, stat)| {
                let share = (f64::from(line.get(*stat)) / f64::from(scale)).min(1.0);
                let (x, y) = corner(i, share);
                format!("{x:.1},{y:.1}")
            })
            .collect::<Vec<_>>()
            .join(" ")
    };
    let shape = outline(stats);
    let value = |stat: Stat| match target {
        Some(target) => format!(
            "{} {}/{}",
            stat_label(stat),
            stats.get(stat),
            target.get(stat)
        ),
        None => format!("{} {}", stat_label(stat), stats.get(stat)),
    };
    let summary = Stat::ALL
        .iter()
        .map(|stat| value(*stat))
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
            if let Some(target) = target {
                polygon { class: "pr-radar__target", points: "{outline(target)}" }
            }
            polygon { class: "pr-radar__shape", points: "{shape}" }
            if labels {
                for (i, stat) in Stat::ALL.iter().enumerate() {
                    {
                        let (x, y) = corner(i, 1.35);
                        rsx! {
                            text { class: "pr-radar__label", x: "{x:.1}", y: "{y + 4.0:.1}", text_anchor: "middle",
                                "{value(*stat)}"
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
    availability: Availability,
    scale: u32,
    notice: Option<Notice>,
    editing: bool,
    busy: bool,
    link: String,
    on_close: EventHandler<()>,
    on_edit: EventHandler<Option<String>>,
    on_link: EventHandler<String>,
    on_attach: EventHandler<String>,
    on_spend: EventHandler<(String, Stat)>,
    on_return: EventHandler<(String, Stat)>,
    on_tag: EventHandler<(String, PersonalityTag, bool)>,
    on_remove: EventHandler<String>,
    /// Someone else on the roster, for lines that name a partner.
    partner: Option<String>,
    chatter: Option<Arc<ChatterBook>>,
) -> Element {
    let mut roll = use_signal(|| 0u64);
    let tags = recruit.tags.clone();
    let voice = chatter.as_ref().and_then(|book| {
        let moments = [
            Trigger::Downtime,
            Trigger::Won,
            Trigger::Lost,
            Trigger::Paired,
        ];
        let blanks = Blanks {
            partner: partner.as_deref(),
            district: Some("Kings Row"),
        };
        // Steps through the moments, and scrambles the lines so every tag's come up.
        (0..4).find_map(|step| {
            let n = roll() + step;
            let scrambled = (n / 4).wrapping_mul(0x9E37_79B9_7F4A_7C15) >> 32;
            pick_chatter_line(book, &tags, moments[(n % 4) as usize], blanks, scrambled)
        })
    });
    let character = recruit.character.clone();
    let progress = recruit.progress;
    let hero = recruit.hero();
    let experience = if progress.level >= MAX_LEVEL {
        format!("top level · {} experience", progress.experience)
    } else {
        format!(
            "{} / {} experience to level {}",
            progress.experience,
            Progress::needed_for(progress.level + 1),
            progress.level + 1
        )
    };
    let name = character.name.clone();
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
                            " Level {progress.level} · {experience}"
                        }
                        StatRadar { stats: hero.stats, scale, size: 220, labels: true }
                        p { class: "pr-card__line", "Themes: {themes}" }
                        p { class: "pr-card__line", "Travel: {travel_label(character.travel)}" }
                    }
                }
                section { class: "pr-points", "aria-label": "Stat points",
                    if progress.level <= 1 {
                        p { class: "pr-card__line", "Each new level gives a stat point to place. Missions earn experience." }
                    } else {
                        p { class: "pr-points__head",
                            if progress.unspent() > 0 {
                                strong { "{progress.unspent()} to place" }
                            } else {
                                "All placed"
                            }
                            span { class: "pr-card__line", " · you can move them any time" }
                        }
                        ul { class: "pr-points__list",
                            for stat in Stat::ALL {
                                li { key: "{stat:?}", class: "pr-points__row",
                                    span { class: "pr-points__stat", "{stat_label(stat)}" }
                                    span { class: "pr-points__value",
                                        "{hero.stats.get(stat)}"
                                        if progress.spent.get(stat) > 0 {
                                            span { class: "pr-points__extra", " (+{progress.spent.get(stat)})" }
                                        }
                                    }
                                    button {
                                        class: "seg pr-points__btn",
                                        r#type: "button",
                                        "aria-label": "Take a point out of {stat_label(stat)}",
                                        disabled: progress.spent.get(stat) == 0,
                                        onclick: {
                                            let name = name.clone();
                                            move |_| on_return.call((name.clone(), stat))
                                        },
                                        "−"
                                    }
                                    button {
                                        class: "seg pr-points__btn",
                                        r#type: "button",
                                        "aria-label": "Put a point into {stat_label(stat)}",
                                        disabled: progress.unspent() == 0,
                                        onclick: {
                                            let name = name.clone();
                                            move |_| on_spend.call((name.clone(), stat))
                                        },
                                        "+"
                                    }
                                }
                            }
                        }
                    }
                }
                section { class: "pr-voice", "aria-label": "Personality",
                    p { class: "pr-points__head",
                        strong { "Personality" }
                        span { class: "pr-card__line", " · up to {MAX_TAGS}; it decides what they say over the radio" }
                    }
                    div { class: "pr-voice__tags",
                        for tag in PersonalityTag::ALL {
                            {
                                let chosen = tags.contains(&tag);
                                rsx! {
                                    button {
                                        key: "{tag:?}",
                                        class: if chosen { "pr-tag is-on" } else { "pr-tag" },
                                        r#type: "button",
                                        "aria-pressed": "{chosen}",
                                        disabled: !chosen && tags.len() >= MAX_TAGS,
                                        onclick: {
                                            let name = name.clone();
                                            move |_| on_tag.call((name.clone(), tag, !chosen))
                                        },
                                        "{tag.label()}"
                                    }
                                }
                            }
                        }
                    }
                    if let Some(line) = voice {
                        div { class: "pr-voice__sample",
                            p { class: "pr-voice__line", "“{line}”" }
                            button {
                                class: "seg",
                                r#type: "button",
                                onclick: move |_| roll += 1,
                                "Hear another"
                            }
                        }
                    } else {
                        p { class: "pr-card__line", "Pick a tag or two to hear how they talk." }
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

#[derive(Clone, PartialEq)]
struct CallMarker {
    id: u64,
    x: f64,
    y: f64,
    threat: u8,
    label: String,
    share_left: f64,
    state: EventState,
    engaged: bool,
}

/// A sent hero on the map, until their mission ends.
#[derive(Clone, PartialEq)]
struct HeroToken {
    character: Character,
    x: f64,
    y: f64,
    /// Their place in the team, so heroes on the scene stand apart.
    slot: usize,
    there: bool,
    /// The route still to run, in the map's units, while travelling.
    route: Option<String>,
}

/// How long a finished call stays on the map showing how it ended.
const RESULT_FOR_MS: u64 = 15_000;

#[component]
fn CityMapView(
    calls: Vec<CallMarker>,
    tokens: Vec<HeroToken>,
    paused: bool,
    bubbles: Vec<Bubble>,
    on_call: EventHandler<u64>,
) -> Element {
    let map = use_hook(|| CityMap::bundled().ok());
    let mut names = use_signal(|| false);
    let Some(map) = map else {
        return rsx! { p { class: "pr-screen__status", "The city map could not be read." } };
    };
    rsx! {
        section { class: "pr-map-wrap",
            div {
                class: if paused { "pr-map pr-map--paused" } else { "pr-map" },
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
                {
                    let (x, y) = map.share(map.base.at);
                    rsx! {
                        div {
                            class: "pr-base",
                            style: "left: {x * 100.0}%; top: {y * 100.0}%;",
                            role: "img",
                            title: "Base: heroes set out from here",
                            "aria-label": "Base: heroes set out from here",
                            svg { width: "22", height: "22", view_box: "0 0 22 22",
                                path { class: "pr-base__shape", d: "M11 2 L20 9 V20 H2 V9 Z" }
                                rect { class: "pr-base__door", x: "8.5", y: "13", width: "5", height: "7" }
                            }
                        }
                    }
                }
                svg {
                    class: "pr-routes",
                    view_box: "0 0 {map.width} {map.height}",
                    preserve_aspect_ratio: "none",
                    for (i, token) in tokens.iter().enumerate() {
                        if let Some(route) = &token.route {
                            polyline { key: "route-{i}", class: "pr-route", points: "{route}" }
                        }
                    }
                }
                for call in calls.iter() {
                    {
                        let ring = std::f64::consts::TAU * 16.0;
                        let filled = ring * call.share_left.clamp(0.0, 1.0);
                        let (state, mark, caption) = match call.state {
                            EventState::Spawned => ("new", None, None),
                            EventState::Escalated => ("escalated", None, None),
                            EventState::Resolved => ("resolved", Some("✓"), Some("Resolved")),
                            EventState::Failed => ("failed", Some("✗"), Some("Failed")),
                            EventState::Expired => ("expired", Some("✗"), Some("Ran out")),
                            EventState::Active => ("active", None, None),
                        };
                        let engaged = if call.engaged { " pr-call--engaged" } else { "" };
                        let id = call.id;
                        rsx! {
                            button {
                                key: "call-{call.id}",
                                class: "pr-call pr-call--{state}{engaged}",
                                r#type: "button",
                                style: "left: {call.x * 100.0}%; top: {call.y * 100.0}%;",
                                title: "{call.label}",
                                "aria-label": "{call.label}",
                                onclick: move |_| on_call.call(id),
                                svg { width: "36", height: "36", view_box: "0 0 36 36",
                                    circle { class: "pr-call__face", cx: "18", cy: "18", r: "13" }
                                    if mark.is_none() {
                                        circle {
                                            class: "pr-call__ring",
                                            cx: "18",
                                            cy: "18",
                                            r: "16",
                                            stroke_dasharray: "{filled:.1} {ring:.1}",
                                            transform: "rotate(-90 18 18)",
                                        }
                                    }
                                    text { class: "pr-call__threat", x: "18", y: "22.5", text_anchor: "middle",
                                        "{mark.map(str::to_string).unwrap_or_else(|| call.threat.to_string())}"
                                    }
                                }
                                if let Some(caption) = caption {
                                    span { class: "pr-call__caption", "{caption}" }
                                }
                            }
                        }
                    }
                }
                for token in tokens.iter() {
                    div {
                        key: "hero-{token.character.name}",
                        class: if token.there { "pr-token pr-token--there pr-token--slot{token.slot}" } else { "pr-token pr-token--{token.character.travel:?}" },
                        style: "left: {token.x * 100.0}%; top: {token.y * 100.0}%;",
                        title: "{token.character.name}",
                        Portrait { character: token.character.clone(), class: "pr-token__face" }
                    }
                }
                if paused {
                    span { class: "pr-map__paused", "Paused" }
                }
                // Clicks go through the bubbles to the map.
                div { class: "pr-bubbles", "aria-live": "polite",
                    for bubble in bubbles.iter() {
                        div { key: "{bubble.key}", class: "pr-bubble",
                            Portrait { character: bubble.character.clone(), class: "pr-bubble__face" }
                            p { class: "pr-bubble__text",
                                strong { "{bubble.character.name}" }
                                " {bubble.line}"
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

#[derive(Clone, PartialEq)]
struct Bubble {
    key: String,
    character: Character,
    line: String,
}

/// Everything said lately, newest first.
#[component]
fn ChatLogPanel(
    log: ChatLog,
    roster: Vec<Recruit>,
    at: u64,
    on_close: EventHandler<()>,
) -> Element {
    rsx! {
        div { class: "pr-backdrop", onclick: move |_| on_close.call(()),
            div {
                class: "pr-panel pr-log",
                role: "dialog",
                "aria-modal": "true",
                "aria-label": "Radio chatter",
                onclick: move |e| e.stop_propagation(),
                header { class: "pr-panel__head",
                    h2 { class: "pr-panel__name", "Radio chatter" }
                    button { class: "seg", r#type: "button", onclick: move |_| on_close.call(()), "Close" }
                }
                if log.said.is_empty() {
                    p { class: "pr-card__line", "Nothing yet. Give your characters a personality on their cards, and they'll talk after missions and between them." }
                }
                ul { class: "pr-log__list",
                    for said in log.said.iter().rev() {
                        {
                            let face = roster.iter().find(|r| r.character.name == said.speaker);
                            let ago = match at.saturating_sub(said.at) / 60_000 {
                                0 => "just now".to_string(),
                                minutes @ 1..=59 => format!("{minutes} min ago"),
                                minutes => format!("{} h ago", minutes / 60),
                            };
                            rsx! {
                                li { key: "{said.at}-{said.speaker}", class: "pr-log__row",
                                    if let Some(recruit) = face {
                                        Portrait { character: recruit.character.clone(), class: "pr-bubble__face" }
                                    }
                                    p { class: "pr-bubble__text",
                                        strong { "{said.speaker}" }
                                        " {said.line}"
                                        span { class: "pr-log__ago", " · {ago}" }
                                    }
                                }
                            }
                        }
                    }
                }
            }
        }
    }
}

/// The team as speakers, with whatever personality each has on the roster.
fn voices<'a>(roster: &'a Roster, names: &'a [String]) -> Vec<Voice<'a>> {
    names
        .iter()
        .map(|name| Voice {
            name,
            tags: roster
                .recruits()
                .iter()
                .find(|r| &r.character.name == name)
                .map_or(&[][..], |r| r.tags.as_slice()),
        })
        .collect()
}

async fn load_chat() -> Option<ChatLog> {
    let js = format!(
        "try {{ return localStorage.getItem({KEY_CHAT:?}); }} catch (_) {{ return null; }}"
    );
    let value = document::eval(&js).await.ok()?;
    serde_json::from_str(value.as_str()?).ok()
}

fn save_chat(log: &ChatLog) {
    let Ok(json) = serde_json::to_string(log) else {
        return;
    };
    crate::storage::commit(format!(
        "try {{ localStorage.setItem({KEY_CHAT:?}, {json:?}); }} catch (_) {{}}"
    ));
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

fn now_ms() -> u64 {
    web_time::SystemTime::now()
        .duration_since(web_time::UNIX_EPOCH)
        .map_or(0, |since| since.as_millis() as u64)
}

fn clock_text(ms: u64) -> String {
    let seconds = ms.div_ceil(1000);
    format!("{}:{:02}", seconds / 60, seconds % 60)
}

async fn load_board() -> Option<Board> {
    let js = format!(
        "try {{ return localStorage.getItem({KEY_BOARD:?}); }} catch (_) {{ return null; }}"
    );
    let value = document::eval(&js).await.ok()?;
    serde_json::from_str(value.as_str()?).ok()
}

fn save_board(board: &Board) {
    let Ok(json) = serde_json::to_string(board) else {
        return;
    };
    crate::storage::commit(format!(
        "try {{ localStorage.setItem({KEY_BOARD:?}, {json:?}); }} catch (_) {{}}"
    ));
}
