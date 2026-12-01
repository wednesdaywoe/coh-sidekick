//! A slot on its way to another power, and how the build shows it.
//!
//! Two routes start one: dragging a slot on the desktop grid, or the picker's Move this slot,
//! which arms the move and waits for a click or tap on a power (the phone route). Either way
//! every power's verdict is decided once, at the start, through [`crate::slot_move::trial_move`]:
//! nothing in the build changes until the move lands, and the cards read their outline, dim or
//! hover from those verdicts. The label at the pointer and the banner the armed route shows
//! are hosted at the shell root, like the slot tooltip, so no panel clips them.

use crate::build_session::BuildSession;
use crate::shell::{Db, PowerRef};
use crate::slot_move::{move_slot, trial_move, SlotRef};
use dioxus::prelude::*;

/// Below this much travel a press on a slot is a click (open the picker), not a drag.
pub(crate) const SLOT_MOVE_THRESHOLD_PX: f64 = 4.0;

/// How the move is being made.
#[derive(Clone, PartialEq, Debug)]
pub(crate) enum MoveRoute {
    /// A pointer is holding the slot. `rects` are the power cards' boxes, measured once the
    /// press's DOM round trip lands; the pointer is captured, so the card under it is found by
    /// hit-testing these rather than by any event on the card.
    Dragging {
        origin: (f64, f64),
        moved: bool,
        pointer: (f64, f64),
        rects: Vec<(PowerRef, f64, f64, f64, f64)>,
        hover: Option<PowerRef>,
    },
    /// Waiting for a click or tap on a power. `notice` is why the last one was refused.
    Armed { notice: Option<String> },
}

/// A slot being moved: which one, what it holds, and what landing on each power would do.
#[derive(Clone, PartialEq, Debug)]
pub(crate) struct MovingSlot {
    pub from: SlotRef,
    /// The piece the slot carries, as the label names it; `None` for an empty slot.
    pub piece: Option<String>,
    /// Per power in the build: the move's description, or why it is refused.
    pub verdicts: Vec<(PowerRef, Result<String, String>)>,
    pub route: MoveRoute,
}

/// The one slot move in flight, shared by every card, the slot that started it and the host.
#[derive(Clone, Copy)]
pub(crate) struct MovingSlotState(pub Signal<Option<MovingSlot>>);

impl MovingSlot {
    /// Decide every power's verdict for moving `from`, against the build as it stands.
    pub fn begin(
        session: &BuildSession,
        database: &Db,
        level_up: bool,
        from: SlotRef,
        route: MoveRoute,
    ) -> MovingSlot {
        let state = session.build.read();
        let leveling = database.leveling_schedule.as_ref();
        let verdicts = state
            .all_selected()
            .map(|power| PowerRef {
                powerset_id: power.powerset.clone(),
                power: power.internal_name.clone(),
            })
            .map(|to| {
                let verdict = trial_move(&state, database, leveling, level_up, &from, &to)
                    .map(|moved| moved.describe())
                    .map_err(|refusal| refusal.to_string());
                (to, verdict)
            })
            .collect();
        let piece = state
            .selected_power(&from.power.powerset_id, &from.power.power)
            .and_then(|power| power.slots.get(from.index).cloned().flatten())
            .map(|piece| crate::slot_move::piece_label(&piece));
        MovingSlot {
            from,
            piece,
            verdicts,
            route,
        }
    }

    pub fn verdict(&self, power: &PowerRef) -> Option<&Result<String, String>> {
        self.verdicts
            .iter()
            .find(|(candidate, _)| candidate == power)
            .map(|(_, verdict)| verdict)
    }

    /// Whether the move is showing yet: an armed move at once, a drag once it has travelled.
    pub fn live(&self) -> bool {
        match &self.route {
            MoveRoute::Dragging { moved, .. } => *moved,
            MoveRoute::Armed { .. } => true,
        }
    }

    /// The card under the pointer and its box, for a drag; `None` otherwise.
    pub fn power_at(&self, x: f64, y: f64) -> Option<PowerRef> {
        let MoveRoute::Dragging { rects, .. } = &self.route else {
            return None;
        };
        rects
            .iter()
            .find(|(_, left, top, right, bottom)| {
                x >= *left && x <= *right && y >= *top && y <= *bottom
            })
            .map(|(power, ..)| power.clone())
    }

    /// The class a power card wears while this move is live: the source, an eligible target
    /// (filled when it is the one under the pointer), or a refused one.
    pub fn card_class(&self, power: &PowerRef) -> &'static str {
        if *power == self.from.power {
            return "move-source";
        }
        let hovered =
            matches!(&self.route, MoveRoute::Dragging { hover: Some(h), .. } if h == power);
        match self.verdict(power) {
            Some(Ok(_)) if hovered => "move-target move-target--hover",
            Some(Ok(_)) => "move-target",
            _ => "move-refused",
        }
    }
}

/// Commit the move onto `to` if its verdict allows it, returning why not otherwise. The verdict
/// was decided at the start; the commit re-runs the same function on the build as it is now.
pub(crate) fn land(
    session: BuildSession,
    database: &Db,
    level_up: bool,
    moving: &MovingSlot,
    to: &PowerRef,
) -> Result<(), String> {
    match moving.verdict(to) {
        Some(Ok(_)) => {}
        Some(Err(reason)) => return Err(reason.clone()),
        None => return Err("That power is no longer in the build".to_string()),
    }
    let database = database.clone();
    let from = moving.from.clone();
    let to = to.clone();
    session.commit(move |state| {
        let leveling = database.leveling_schedule.as_ref();
        // Decided at the start against this same build; a refusal here would mean the build
        // changed mid-move, and leaving it untouched is the right answer then too.
        let _ = move_slot(state, &database, leveling, level_up, &from, &to);
    });
    Ok(())
}

/// Capture the pointer on the pressed slot and keep the drag's card boxes current until it ends.
///
/// The boxes are measured at once and again whenever anything scrolls, so a power out of view
/// can be reached by scrolling mid-drag: a wheel turn moves the cards under a pointer that has
/// not moved, and boxes measured only at the press would name the wrong power. The script stops
/// when the slot loses the pointer. A slot off the desktop grid ends the move at once: the
/// phone layout moves slots through the picker instead.
pub(crate) async fn follow_slot_move(
    slot: SlotRef,
    pointer_id: i32,
    mut moving: Signal<Option<MovingSlot>>,
) {
    let Ok(key) = serde_json::to_string(&format!(
        "{}|{}|{}",
        slot.power.powerset_id, slot.power.power, slot.index
    )) else {
        return;
    };
    let js = format!(
        r#"
        const grid = document.querySelector('.desktop-grid');
        const held = Array.from(document.querySelectorAll('[data-slot-grip]'))
            .filter(s => s.dataset.slotGrip === {key})
            .find(s => s.getBoundingClientRect().width > 0);
        if (!held || !grid || !grid.contains(held)) {{ dioxus.send(null); return; }}
        try {{ held.setPointerCapture({pointer_id}); }} catch (_) {{}}
        const measure = () => Array.from(grid.querySelectorAll('[data-move-power]'))
            .map(c => [c.dataset.moveSet, c.dataset.movePower, c.getBoundingClientRect()])
            .filter(([, , r]) => r.width > 0)
            .map(([s, p, r]) => [s, p, r.left, r.top, r.right, r.bottom]);
        const resend = () => dioxus.send(measure());
        const done = () => {{
            window.removeEventListener('scroll', resend, true);
            held.removeEventListener('lostpointercapture', done);
            dioxus.send('done');
        }};
        window.addEventListener('scroll', resend, {{ capture: true, passive: true }});
        held.addEventListener('lostpointercapture', done);
        resend();
        "#
    );
    let mut eval = document::eval(&js);
    while let Ok(message) = eval.recv::<serde_json::Value>().await {
        let Some(rows) = message.as_array() else {
            if message.is_null() {
                moving.with_mut(|current| {
                    if current.as_ref().is_some_and(|m| m.from == slot) {
                        *current = None;
                    }
                });
            }
            return;
        };
        let measured: Vec<(PowerRef, f64, f64, f64, f64)> = rows
            .iter()
            .filter_map(|row| {
                let text = |i: usize| row.get(i).and_then(|v| v.as_str()).map(str::to_string);
                let n = |i: usize| row.get(i).and_then(|v| v.as_f64());
                Some((
                    PowerRef {
                        powerset_id: text(0)?,
                        power: text(1)?,
                    },
                    n(2)?,
                    n(3)?,
                    n(4)?,
                    n(5)?,
                ))
            })
            .collect();
        let mut still_dragging = false;
        moving.with_mut(|current| {
            let Some(m) = current.as_mut().filter(|m| m.from == slot) else {
                return;
            };
            if let MoveRoute::Dragging { rects, .. } = &mut m.route {
                *rects = measured;
                still_dragging = true;
            }
            // The pointer may not have moved, but the card under it may have.
            let pointer = match &m.route {
                MoveRoute::Dragging { pointer, .. } => Some(*pointer),
                MoveRoute::Armed { .. } => None,
            };
            if let Some((x, y)) = pointer {
                let under = m.power_at(x, y);
                if let MoveRoute::Dragging { hover, .. } = &mut m.route {
                    *hover = under;
                }
            }
        });
        if !still_dragging {
            return;
        }
    }
}

/// The class a power card adds while a move is live, or `""` when none is: each card, desktop or
/// phone, reads its part from the same verdicts.
pub(crate) fn card_move_class(moving: &Option<MovingSlot>, power: &PowerRef) -> &'static str {
    moving
        .as_ref()
        .filter(|m| m.live())
        .map_or("", |m| m.card_class(power))
}

/// The cover an armed move lays over a power card: a click or tap on it lands the slot on this
/// power, or says why not and keeps waiting. A tap on the power the slot came from cancels.
/// Absent unless a move is armed, so the card's own controls work as ever otherwise.
#[component]
pub fn MoveSlotCatch(power: PowerRef, database: Db) -> Element {
    let mut moving = use_context::<MovingSlotState>().0;
    let session = use_context::<BuildSession>();
    let level_up = use_context::<crate::level_control::LevelUpMode>().0;
    let armed = moving
        .read()
        .as_ref()
        .is_some_and(|m| matches!(m.route, MoveRoute::Armed { .. }));
    if !armed {
        return rsx! {};
    }
    rsx! {
        button {
            class: "move-slot-catch",
            r#type: "button",
            "aria-label": "Move the slot here",
            onclick: move |evt: Event<MouseData>| {
                evt.stop_propagation();
                let Some(current) = moving() else { return };
                if current.from.power == power {
                    moving.set(None);
                    return;
                }
                match land(session, &database, level_up(), &current, &power) {
                    Ok(()) => moving.set(None),
                    Err(reason) => moving.with_mut(|m| {
                        if let Some(m) = m.as_mut() {
                            m.route = MoveRoute::Armed { notice: Some(reason) };
                        }
                    }),
                }
            },
        }
    }
}

/// The label at the pointer while a slot is dragged, and the banner while one is armed.
#[component]
pub fn MovingSlotHost() -> Element {
    let mut moving = use_context::<MovingSlotState>().0;
    let Some(current) = moving().filter(MovingSlot::live) else {
        return rsx! {};
    };
    let what = current
        .piece
        .clone()
        .unwrap_or_else(|| "the empty slot".to_string());
    match &current.route {
        MoveRoute::Dragging { pointer, hover, .. } => {
            let text = match hover.as_ref().and_then(|power| current.verdict(power)) {
                Some(Ok(describe)) => describe.clone(),
                Some(Err(reason)) => reason.clone(),
                None => format!("Drop on a power to move {what} there"),
            };
            let (x, y) = *pointer;
            rsx! {
                div { class: "pick-drag-label", style: "left: {x}px; top: {y}px;", "{text}" }
            }
        }
        MoveRoute::Armed { notice } => rsx! {
            div {
                class: "slot-move-banner",
                role: "status",
                tabindex: "-1",
                onmounted: move |evt| async move {
                    let _ = evt.data().set_focus(true).await;
                },
                onkeydown: move |evt: Event<KeyboardData>| {
                    if evt.key() == Key::Escape {
                        moving.set(None);
                    }
                },
                div { class: "slot-move-banner__text",
                    span { "Choose a power to move {what} to" }
                    if let Some(notice) = notice {
                        span { class: "slot-move-banner__notice", "{notice}" }
                    }
                }
                button {
                    class: "slot-move-banner__cancel",
                    r#type: "button",
                    onclick: move |_| moving.set(None),
                    "Cancel"
                }
            }
        },
    }
}
