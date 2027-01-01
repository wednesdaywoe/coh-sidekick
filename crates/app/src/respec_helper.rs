//! The Respec helper: the loaded build as a reconstruction order.
//!
//! Mids' Respec Helper lists, level by level, the powers to take and every slot grant with
//! its target power — the sequence a respec replays. This surface renders
//! [`coh_data::respec::respec_steps`] the same way: Brief for the order alone, Detailed with
//! the piece to slot into each grant. Read-only: opening it never mutates the build.

use crate::build_session::BuildSession;
use crate::naming;
use crate::shell::Db;
use coh_data::respec::{respec_steps, RespecStep};
use dioxus::prelude::*;

/// The helper's open state, held at the shell root for the containment reason every modal here
/// shares: a `fixed` backdrop is contained by the grid's `transform`ed surfaces (see
/// [`crate::modal`]).
#[derive(Clone, Copy)]
pub struct RespecHelperOpen(pub Signal<bool>);

/// Mounted by the shell above both layout roots. Renders nothing while closed.
#[component]
pub fn RespecHelperHost(database: Option<Db>) -> Element {
    let mut open = use_context::<RespecHelperOpen>().0;
    if !open() {
        return rsx! {};
    }
    rsx! {
        crate::floating::FloatingPanel {
            id: "respec-helper",
            title: "Respec helper".to_string(),
            default_size: (460.0, 600.0),
            on_close: move |_| open.set(false),
            RespecHelperBody { database }
        }
    }
}

/// The helper itself, shared by the desktop floating panel and the phone sheet: only the
/// shell around it differs.
#[component]
pub fn RespecHelperBody(database: Option<Db>) -> Element {
    let session = use_context::<BuildSession>();
    let build = session.build;
    // The spinner starts at the build's level and bounds 1..=50; the list stops at it.
    let mut target = use_signal(|| build.read().level.clamp(1, 50));
    let mut detailed = use_signal(|| false);

    let steps = database.as_ref().and_then(|db| {
        let schedule = db.leveling_schedule.as_ref()?;
        Some(respec_steps(schedule, &build.read(), target()))
    });

    rsx! {
        div { class: "respec-helper",
            div { class: "respec-helper__controls",
                span { class: "respec-helper__label", "Respec to level" }
                button {
                    class: "seg",
                    r#type: "button",
                    disabled: target() <= 1,
                    aria_label: "Lower respec level",
                    onclick: move |_| target.set(target().saturating_sub(1).max(1)),
                    "−"
                }
                span { class: "respec-helper__target mono", "{target()}" }
                button {
                    class: "seg",
                    r#type: "button",
                    disabled: target() >= 50,
                    aria_label: "Raise respec level",
                    onclick: move |_| target.set((target() + 1).min(50)),
                    "+"
                }
                div { class: "respec-helper__detail",
                    button {
                        class: if !detailed() { "seg active" } else { "seg" },
                        r#type: "button",
                        aria_pressed: !detailed(),
                        onclick: move |_| detailed.set(false),
                        "Brief"
                    }
                    button {
                        class: if detailed() { "seg active" } else { "seg" },
                        r#type: "button",
                        aria_pressed: detailed(),
                        onclick: move |_| detailed.set(true),
                        "Detailed"
                    }
                }
            }
            match steps {
                Some(steps) if !steps.is_empty() => rsx! {
                    ol { class: "respec-helper__list",
                        for step in steps.iter() {
                            RespecStepRow { key: "{step:?}", step: step.clone(), database: database.clone(), detailed: detailed() }
                        }
                    }
                },
                Some(_) => rsx! {
                    p { class: "hint", "Nothing to take at or below this level." }
                },
                None => rsx! {
                    p { class: "hint", "No dataset loaded yet." }
                },
            }
        }
    }
}

#[component]
fn RespecStepRow(step: RespecStep, database: Option<Db>, detailed: bool) -> Element {
    let (_level, line, piece) = match &step {
        RespecStep::Take {
            level,
            powerset,
            internal_name,
            piece,
        } => (
            *level,
            format!(
                "Level {level}: {}",
                power_name(&database, powerset, internal_name)
            ),
            piece,
        ),
        RespecStep::Grant {
            level,
            powerset,
            internal_name,
            piece,
            ..
        } => (
            *level,
            format!(
                "Level {level}: Added Slot To {}",
                power_name(&database, powerset, internal_name)
            ),
            piece,
        ),
    };
    // Brief shows only what moves a hand: a take, or a grant with a piece in it. Detailed
    // shows every slot, an empty one marked, so the order reads as a complete checklist.
    if !detailed && matches!(&step, RespecStep::Grant { piece: None, .. }) {
        return rsx! {};
    }
    rsx! {
        li { class: "respec-helper__row",
            div { class: "respec-helper__line", "{line}" }
            if detailed {
                div { class: "respec-helper__piece",
                    match piece {
                        Some(piece) => piece_label(piece),
                        None => "[Empty]".to_string(),
                    }
                }
            }
        }
    }
}

fn power_name(database: &Option<Db>, powerset: &str, internal_name: &str) -> String {
    naming::power_label(database.as_ref(), powerset, internal_name)
}

fn piece_label(piece: &coh_data::Enhancement) -> String {
    let qualifiers = naming::enhancement_qualifiers(piece);
    if qualifiers.is_empty() {
        naming::enhancement_name(piece).to_string()
    } else {
        format!(
            "{} ({})",
            naming::enhancement_name(piece),
            qualifiers.join(", ")
        )
    }
}
