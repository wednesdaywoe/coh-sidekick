//! The dispatch panel: a call's story and conditions, a team of up to four picked from the
//! roster, the team's stats against the call's, and the odds, all from the same rules `send`
//! uses.

use super::{clock_text, title, travel_label, Portrait, StatRadar};
use ::paragon_radios::{
    best_additions, event_state_at, success_chance, Availability, Board, Character, CityMap,
    Condition, Effect, EventBook, EventState, Recruit, Stat, TEAM_LIMIT,
};
use dioxus::prelude::*;
use std::sync::Arc;

/// How many of the best picks are marked as suggested.
const SUGGESTED: usize = 2;

#[component]
#[allow(clippy::too_many_arguments)]
pub(super) fn DispatchPanel(
    call: u64,
    board: Board,
    recruits: Vec<Recruit>,
    team: Vec<String>,
    at: u64,
    book: Arc<EventBook>,
    city: Arc<CityMap>,
    on_add: EventHandler<String>,
    on_drop: EventHandler<String>,
    on_send: EventHandler<()>,
    on_close: EventHandler<()>,
) -> Element {
    let play = board.play_ms(at);
    let found = board
        .events()
        .iter()
        .find(|event| event.id == call)
        .and_then(|event| {
            let template = book.events.iter().find(|t| t.id == event.template)?;
            let district = city.district(&event.district)?;
            Some((event.clone(), template.clone(), district.clone()))
        });
    let Some((event, template, district)) = found else {
        return rsx! {
            Shell { title: "Call over".to_string(), on_close,
                p { class: "pr-card__line", "This call is no longer on the radio." }
            }
        };
    };
    let state = event_state_at(&event, play);
    let heading = format!("{} · threat {}", template.name, template.threat);
    let place = CityMap::label(&district);
    let hero = |name: &str| recruits.iter().find(|r| r.character.name == name);

    let sent = board.dispatches().iter().find(|d| d.call == call);
    if !state.is_live() {
        let ending = match state {
            EventState::Resolved => "The team resolved it.",
            EventState::Failed => "The team failed.",
            _ if sent.is_some() => {
                "The team didn't get there in time, and the call ran out. They're heading back to base."
            }
            _ => "Nobody answered in time, and it ran out.",
        };
        return rsx! {
            Shell { title: heading, on_close,
                p { class: "pr-card__line", "{place}" }
                p { class: "pr-dispatch__ending pr-dispatch__ending--{state:?}", "{ending}" }
            }
        };
    }

    // A team is already on it.
    if let Some(sent) = sent {
        let line = if sent.turned_back() {
            format!(
                "This team won't make it: the call runs out in {}, before they're all there. They'll turn back then.",
                clock_text(sent.ends_at.saturating_sub(play))
            )
        } else if play < sent.engaged_at {
            format!(
                "All on the scene in {}.",
                clock_text(sent.engaged_at - play)
            )
        } else {
            format!(
                "On the scene. Result in {}.",
                clock_text(sent.ends_at.saturating_sub(play))
            )
        };
        return rsx! {
            Shell { title: heading, on_close,
                p { class: "pr-card__line", "{place}" }
                p { class: "pr-dispatch__story", "{template.story}" }
                p { class: "pr-dispatch__odds-line", "{line}" }
                ul { class: "pr-dispatch__sent",
                    for (name, _) in sent.heroes.iter() {
                        {
                            let availability = board.availability(name, at);
                            rsx! {
                                li { key: "{name}",
                                    "{name} "
                                    span { class: "pr-chip pr-chip--{availability:?}", "{availability.label()}" }
                                }
                            }
                        }
                    }
                }
            }
        };
    }

    let escalated_now = state == EventState::Escalated;
    let chosen: Vec<&Character> = team
        .iter()
        .filter_map(|name| hero(name).map(|r| &r.character))
        .collect();
    let plan = board.plan(call, &chosen, at, &book, &city);
    let (odds, escalated, error) = match &plan {
        Ok(plan) => (plan.odds.clone(), plan.escalated, None),
        Err(error) => (
            success_chance(&chosen, &template, escalated_now),
            escalated_now,
            (!chosen.is_empty()).then(|| error.to_string()),
        ),
    };
    let story = if escalated_now {
        &template.escalation.story
    } else {
        &template.story
    };
    let left = event.remaining_ms(play);

    // The roster, best picks first; busy heroes after, greyed.
    let free: Vec<&Character> = recruits
        .iter()
        .map(|r| &r.character)
        .filter(|c| !team.contains(&c.name))
        .filter(|c| board.availability(&c.name, at) == Availability::Available)
        .collect();
    let ranked = best_additions(&chosen, &free, &template, escalated);
    let full = chosen.len() >= TEAM_LIMIT;
    let busy: Vec<(&Character, Availability)> = recruits
        .iter()
        .map(|r| (&r.character, board.availability(&r.character.name, at)))
        .filter(|(c, a)| *a != Availability::Available && !team.contains(&c.name))
        .collect();

    let target = odds.requirements;
    let scale = Stat::ALL
        .iter()
        .map(|s| target.get(*s).max(odds.team.get(*s)))
        .max()
        .unwrap_or(0)
        .max(10);
    let percent = (odds.chance * 100.0).round();

    rsx! {
        Shell { title: heading, on_close,
            p { class: "pr-card__line",
                "{place} · "
                if escalated_now {
                    span { class: "pr-dispatch__escalated", "Escalated" }
                    " · "
                }
                "{clock_text(left)} left"
            }
            p { class: "pr-dispatch__story", "{story}" }
            if !template.conditions.is_empty() {
                ul { class: "pr-dispatch__conditions",
                    for condition in template.conditions.iter() {
                        li { class: "pr-cond pr-cond--{condition.effect:?}",
                            span { class: "pr-cond__tag", "{condition_tag(condition)}" }
                            " {condition.reason}"
                        }
                    }
                }
            }

            div { class: "pr-dispatch__grid",
                div { class: "pr-dispatch__chart",
                    StatRadar { stats: odds.team, target, scale, size: 220, labels: true }
                    p { class: "pr-dispatch__legend",
                        span { class: "pr-dispatch__key pr-dispatch__key--team" } "Your team "
                        span { class: "pr-dispatch__key pr-dispatch__key--call" } "What the call asks"
                    }
                }
                div { class: "pr-dispatch__team",
                    for slot in 0..TEAM_LIMIT {
                        if let Some(member) = chosen.get(slot) {
                            div { key: "{member.name}", class: "pr-slot",
                                Portrait { character: (*member).clone(), class: "pr-slot__portrait" }
                                span { class: "pr-slot__name", "{member.name}" }
                                Badges { character: (*member).clone(), conditions: template.conditions.clone() }
                                button {
                                    class: "pr-slot__drop",
                                    r#type: "button",
                                    "aria-label": "Take {member.name} off the team",
                                    onclick: {
                                        let name = member.name.clone();
                                        move |_| on_drop.call(name.clone())
                                    },
                                    "×"
                                }
                            }
                        } else {
                            div { key: "empty-{slot}", class: "pr-slot pr-slot--empty", "Empty slot" }
                        }
                    }
                }
            }

            div { class: "pr-dispatch__odds", role: "status",
                if chosen.is_empty() {
                    p { class: "pr-dispatch__odds-line", "Pick heroes below to see the odds." }
                } else if let Some(plan) = plan.as_ref().ok().filter(|p| !p.in_time) {
                    p { class: "pr-dispatch__chance pr-cond--Penalty", "Too late" }
                    p { class: "pr-dispatch__odds-line",
                        "The call runs out in {clock_text(plan.runs_out_at - play)}, and this team needs {clock_text(plan.engaged_at - play)} to all get there. You can still send them; they'll turn back when it runs out."
                    }
                } else {
                    p { class: "pr-dispatch__chance", "{percent}% chance of success" }
                    if let Ok(plan) = &plan {
                        p { class: "pr-dispatch__odds-line",
                            "All on the scene in {clock_text(plan.engaged_at - play)}."
                            if plan.escalated && !escalated_now {
                                " By then the call will have escalated, so it asks more."
                            }
                        }
                    }
                    for i in odds.favoured.iter().copied() {
                        p { class: "pr-dispatch__odds-line pr-cond--Bonus", "{chosen[i].name} has the edge here." }
                    }
                    for i in odds.hindered.iter().copied() {
                        p { class: "pr-dispatch__odds-line pr-cond--Penalty",
                            "{chosen[i].name} can't use their powers safely here: their stats don't count, and they lower the odds."
                        }
                    }
                    if let Some(error) = error {
                        p { class: "pr-notice pr-notice--refused", role: "alert", "{error}" }
                    }
                }
                button {
                    class: "seg is-primary pr-dispatch__send",
                    r#type: "button",
                    disabled: plan.is_err(),
                    onclick: move |_| on_send.call(()),
                    "Send the team"
                }
            }

            h3 { class: "pr-dispatch__pick-head",
                if full { "The team is full" } else { "Add a hero" }
            }
            ul { class: "pr-dispatch__picks",
                for (rank, (index, chance)) in ranked.iter().copied().enumerate() {
                    {
                        let pick = free[index];
                        let gain = chance - odds.chance;
                        let mut with = chosen.clone();
                        with.push(pick);
                        let late = board
                            .plan(call, &with, at, &book, &city)
                            .is_ok_and(|p| !p.in_time);
                        let suggested =
                            !late && rank < SUGGESTED && (chosen.is_empty() || gain > 0.0);
                        rsx! {
                            li { key: "{pick.name}",
                                button {
                                    class: "pr-pick",
                                    r#type: "button",
                                    disabled: full,
                                    "aria-label": if late { "Add {pick.name}: too far to get there in time" } else { "Add {pick.name}: {(chance * 100.0).round()}% with them" },
                                    onclick: {
                                        let name = pick.name.clone();
                                        move |_| on_add.call(name.clone())
                                    },
                                    Portrait { character: pick.clone(), class: "pr-pick__portrait" }
                                    span { class: "pr-pick__name", "{pick.name}" }
                                    span { class: "pr-pick__travel", "{travel_label(pick.travel)}" }
                                    span { class: "pr-pick__tags",
                                        Badges { character: pick.clone(), conditions: template.conditions.clone() }
                                        if suggested {
                                            span { class: "pr-pick__suggested", "Suggested" }
                                        }
                                        if late {
                                            span { class: "pr-badge pr-cond--Penalty", "Too far" }
                                        }
                                    }
                                    span { class: "pr-pick__odds",
                                        if late { "→ late" } else { "→ {(chance * 100.0).round()}%" }
                                    }
                                }
                            }
                        }
                    }
                }
                for (pick, availability) in busy.iter() {
                    li { key: "{pick.name}",
                        div { class: "pr-pick pr-pick--busy",
                            Portrait { character: (*pick).clone(), class: "pr-pick__portrait" }
                            span { class: "pr-pick__name", "{pick.name}" }
                            span { class: "pr-chip pr-chip--{availability:?}", "{availability.label()}" }
                        }
                    }
                }
                if ranked.is_empty() && busy.is_empty() && chosen.is_empty() {
                    li { class: "pr-card__line", "Add characters to your roster to send them out." }
                }
            }
        }
    }
}

/// "+ Psionic" or "− Fire" for each condition this hero's themes meet.
#[component]
fn Badges(character: Character, conditions: Vec<Condition>) -> Element {
    rsx! {
        span { class: "pr-badges",
            for condition in conditions.iter().filter(|c| character.themes.contains(&c.theme)) {
                span {
                    class: "pr-badge pr-cond--{condition.effect:?}",
                    title: "{condition.reason}",
                    "{condition_tag(condition)}"
                }
            }
        }
    }
}

fn condition_tag(condition: &Condition) -> String {
    let sign = match condition.effect {
        Effect::Bonus => "+",
        Effect::Penalty => "−",
    };
    format!("{sign} {}", title(&format!("{:?}", condition.theme)))
}

#[component]
fn Shell(title: String, on_close: EventHandler<()>, children: Element) -> Element {
    rsx! {
        div { class: "pr-backdrop", onclick: move |_| on_close.call(()),
            div {
                class: "pr-panel pr-dispatch",
                role: "dialog",
                "aria-modal": "true",
                "aria-label": "{title}",
                onclick: move |e| e.stop_propagation(),
                header { class: "pr-panel__head",
                    h2 { class: "pr-panel__name", "{title}" }
                    button { class: "seg", r#type: "button", onclick: move |_| on_close.call(()), "Close" }
                }
                {children}
            }
        }
    }
}
