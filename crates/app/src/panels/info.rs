//! Info — the selected power, rendered from the engine's own per-power projection
//! ([`coh_math::projection`]) through the SAME [`PowerView`] every other surface uses (the
//! one-source-of-truth proof).
//!
//! The panel computes nothing. Every value it shows is a resolved three-tier number the engine
//! already produced for this build's slotting and globals; the panel picks the order and the
//! headings. What it cannot show, it says: a damage component whose gate this build has not
//! answered is named as unresolved rather than left out, because a damage power showing fewer
//! numbers reads as a power that deals less (Rule 1).

use crate::build_session::BuildSession;
use crate::panels::adjusters::{AdjusterBlock, PowerAdjusters};
use crate::panels::slotted_procs::{SlottedProcBlock, SlottedProcRow};
use crate::panels::stats::BuildTotals;
use crate::pinned_powers::PermaTrackButton;
use crate::shell::Db;
use crate::shell::Selection;
use crate::view::power_view::{
    resolve_power_def, resolve_selected_view, DamageMetric, DamageView, EffectRow, PowerView,
};
use coh_data::Power;
use coh_math::perma::PermaInfo;
use dioxus::prelude::*;

/// A section heading that doubles as a fold band when the caller passes a persisted fold
/// ([`crate::info_fold_store`]).
///
/// The heading stays an `h4` on every surface, folding or not: the card must read the same —
/// and expose the same heading structure to a screen reader — in the Info panel, the pool
/// picker's preview and the slotting compare, and a heading that became a bare button only
/// where folds happen to live would break that promise in the one way no one would notice
/// until a keyboard or a reader said so. Folding therefore attaches button semantics to the
/// heading itself — the role/tabindex/keydown combination the henchman roster rows use —
/// and borrows the shared `.group-title__caret`, so a folded section carries the app's one
/// fold mark.
#[component]
pub(crate) fn InfoHeading(
    title: String,
    /// The section's persisted fold. `None` draws the heading as it has always drawn: no
    /// caret, no button semantics, nothing to click.
    #[props(default = None)]
    fold: Option<crate::info_fold_store::InfoFold>,
) -> Element {
    let foldable = fold.is_some();
    let folded = fold.as_ref().is_some_and(|f| f.folded());
    let click_fold = fold.clone();
    let key_fold = fold.clone();
    rsx! {
        h4 {
            class: if foldable { "is-foldable" },
            role: foldable.then_some("button"),
            tabindex: foldable.then_some("0"),
            "aria-expanded": foldable.then_some(!folded),
            title: foldable.then_some(if folded {
                "Expand this section"
            } else {
                "Fold this section"
            }),
            onclick: move |_| {
                if let Some(fold) = &click_fold {
                    fold.clone().toggle();
                }
            },
            onkeydown: move |evt: KeyboardEvent| {
                if !foldable {
                    return;
                }
                if matches!(evt.key(), Key::Enter) || evt.key() == Key::Character(" ".into()) {
                    evt.prevent_default();
                    if let Some(fold) = &key_fold {
                        fold.clone().toggle();
                    }
                }
            },
            if foldable {
                span {
                    class: if folded {
                        "group-title__caret caret--folded"
                    } else {
                        "group-title__caret"
                    },
                    "▼"
                }
            }
            "{title}"
        }
    }
}

/// The shape the simple Info blocks share: `info-block` over a foldable heading and a body
/// that is nothing else — no chips, no switches, no second control on the heading row. The
/// blocks with a fuller head (Damage, the perma tracker, the henchmen roster) assemble the
/// same pieces by hand around their own head markup.
#[component]
pub(crate) fn FoldedBlock(
    title: String,
    #[props(default = None)] fold: Option<crate::info_fold_store::InfoFold>,
    /// The block's pin, when the surface draws pin controls (info-panel-revamp-10). The mark
    /// rides BESIDE the heading, never inside it: the heading is the fold band, and a button
    /// inside a button is not markup.
    #[props(default = None)]
    pin: Option<crate::info_pin_store::Pin>,
    children: Element,
) -> Element {
    let folded = fold.as_ref().is_some_and(|f| f.folded());
    rsx! {
        div { class: "info-block",
            if let Some(pin) = pin {
                div { class: "info-block__head",
                    div { class: "info-block__title",
                        InfoHeading { title, fold }
                        PinButton { pin }
                    }
                }
            } else {
                InfoHeading { title, fold }
            }
            if !folded {
                {children}
            }
        }
    }
}

/// The pin mark on a block heading (info-panel-revamp-10): toggles the block on or off the
/// leading face. Drawn only where the caller passes a [`Pin`] — the pool picker's preview and
/// the slotting compare show the pinned face without the controls that would change it.
#[component]
pub(crate) fn PinButton(pin: crate::info_pin_store::Pin) -> Element {
    let pinned_now = pin.pinned();
    rsx! {
        button {
            r#type: "button",
            class: if pinned_now { "info-pin is-pinned" } else { "info-pin" },
            "aria-pressed": pinned_now,
            "aria-label": if pinned_now {
                "Unpin from the Info face"
            } else {
                "Pin to the Info face"
            },
            title: if pinned_now {
                "Pinned — this block shows on the Info face. Click to remove it."
            } else {
                "Not pinned — the Info face hides this block. Click to pin it there."
            },
            onclick: move |_| pin.clone().toggle(),
            PinMark {}
        }
    }
}

/// The pin glyph: a pushpin, stroked so it takes the mark's colour like every other control.
#[component]
fn PinMark() -> Element {
    rsx! {
        svg {
            class: "info-pin__mark",
            view_box: "0 0 24 24",
            width: "11",
            height: "11",
            "aria-hidden": "true",
            fill: "none",
            stroke: "currentColor",
            stroke_width: "1.8",
            stroke_linecap: "round",
            stroke_linejoin: "round",
            path { d: "M12 17v5" }
            path { d: "M9 10.76a2 2 0 0 1-1.11 1.79l-1.78.9A2 2 0 0 0 5 15.24V17h12v-1.76a2 2 0 0 0-1.11-1.79l-1.78-.9A2 2 0 0 1 13 10.76V6h1a2 2 0 0 0 0-4H6a2 2 0 0 0 0 4h1z" }
        }
    }
}

/// One power rendered from its [`PowerView`] — identity, tags, execution stats, the effects it
/// grants, its perma tracking and its slotted bonuses, on the one face the reader shapes.
///
/// A component rather than markup inlined in [`Info`] because two surfaces show it: this
/// panel, and the pool picker's preview pane
/// ([`crate::panels::pool_picker`]). Sharing the component is what keeps the promise
/// `PowerView` exists to make — a power reads the same wherever it is shown.
///
/// `adjusters` and `slotted_procs` are what the two surfaces differ on, and both are props
/// rather than derivations so the difference is stated: the picker is deciding whether to TAKE
/// a power, and a control there would write build state for a power the build does not own.
#[component]
pub fn PowerViewCard(
    view: PowerView,
    adjusters: PowerAdjusters,
    #[props(default)] slotted_procs: Vec<SlottedProcRow>,
    /// The Track toggle in the perma tracker. The Info panel offers it (a tracked power is a
    /// build-level interest, and the panel is where the player studies one power); the pool
    /// picker's preview does not — it is deciding whether to TAKE a power, and a pin there
    /// would track a power the build does not own.
    #[props(default)]
    perma_track: bool,
    /// The target ranks to offer where damage waits on one. The Info panel passes them, since
    /// choosing a rank is a setting the player owns; the previews leave it empty and point to
    /// the Combat panel instead.
    #[props(default)]
    rank_options: Vec<crate::panels::combat::TargetOption>,
    /// A summon power's pets, drawn where the Damage section sits. Only the Info panel passes it.
    #[props(default)]
    henchmen: Option<(Db, Power)>,
    /// Draw the pin controls (info-panel-revamp-10): the mark on every block head and the
    /// pill strip under the leading list. The Info panel and the phone sheet
    /// pass true; the pool picker's preview and the slotting compare show the pinned blocks
    /// without the controls that would change them — same reasoning as `perma_track`.
    #[props(default)]
    pin_controls: bool,
) -> Element {
    // What the slotted damage procs add to one cast on average, before the reader's switch:
    // `None` when nothing slotted here deals damage per cast, so the switch is not offered.
    let proc_per_cast = proc_per_cast(&slotted_procs);
    // Each section's persisted fold — one preference for every power and every surface,
    // from the shell root. A card mounted somewhere the shell is not (a future surface,
    // an example) reads `None` and draws its sections as static headings: a fold needs a
    // memory to be honest about, and without one every section is only ever open.
    let folds = try_use_context::<crate::info_fold_store::InfoFolds>().map(|f| f.0);
    let fold = |id: String| folds.map(|folds| crate::info_fold_store::InfoFold::new(folds, id));
    // The same reading for the pin store: which blocks lead the face is one preference for
    // every power, from the shell root. A card outside the shell falls back to the authored
    // default set — the pre-pin Info face — rather than showing nothing.
    let pins = try_use_context::<crate::info_pin_store::InfoPins>().map(|p| p.0);
    let is_pinned = move |id: &str| match pins {
        Some(pins) => crate::info_pin_store::pinned(&pins.read(), id),
        None => crate::info_pin_store::default_pinned(id),
    };

    // The pill strip's walk: every block the power holds, in the registry's order, with the
    // title its block draws itself under — the strip shows all of them, lit or grey. The two
    // counts come from the same walk: when nothing is pinned the leading list drew nothing and
    // the strip is the whole pane, which needs saying. Only built where the controls are drawn,
    // since without them the strip does not exist.
    let mut blocks: Vec<(String, String)> = Vec::new();
    let mut present_count = 0usize;
    let mut hidden_count = 0usize;
    if pin_controls {
        let mut offer = |present: bool, id: &str, title: &str| {
            if !present {
                return;
            }
            present_count += 1;
            blocks.push((id.to_string(), title.to_string()));
            if !is_pinned(id) {
                hidden_count += 1;
            }
        };
        offer(
            view.damage.is_some() || henchmen.is_some(),
            crate::info_pin_store::block::DAMAGE,
            "Damage",
        );
        offer(
            !view.headline_rows.is_empty(),
            crate::info_pin_store::block::EFFECTS,
            "Effects",
        );
        offer(
            view.damage.is_some(),
            crate::info_pin_store::block::TIERS,
            "Damage tiers",
        );
        for section in &view.sections {
            offer(
                true,
                &crate::info_pin_store::block::grid(section.title),
                section.title,
            );
        }
        for group in &view.execution_groups {
            offer(
                true,
                &crate::info_pin_store::block::execution(group.title),
                group.title,
            );
        }
        offer(
            !view.enhancement_breakdown.is_empty(),
            crate::info_pin_store::block::ED,
            "Enhancement Diversification",
        );
        offer(
            view.enhancement_breakdown.is_empty() && !view.enhancement_bonuses.is_empty(),
            crate::info_pin_store::block::BONUSES,
            "Enhancement bonuses (after ED)",
        );
        offer(
            !slotted_procs.is_empty(),
            crate::info_pin_store::block::PROCS,
            "Slotted procs",
        );
        offer(
            view.perma.is_some(),
            crate::info_pin_store::block::PERMA,
            "Perma tracker",
        );
    }
    // The strip's toggle: one block's pin, written through the shared map.
    let pin = move |id: String| pins.map(|pins| crate::info_pin_store::Pin::new(pins, id));

    rsx! {
        div { class: "info-power",
            // Identity rides above the tabs, on every face: a number read without knowing which
            // power it belongs to is worse than a number not shown, and the tab strip is the one
            // control here that changes what the card says without changing what it is about.
            // The export's own ident rides in the title rather than on a line of its own. It is
            // a key for the data work — the thing `exported_powers/` and the contract are filed
            // under — and worth one hover to anyone checking a number against the source, but it
            // is not something a player reads, and it was spending a line of the card's best
            // space saying so.
            // The name leads, with the power's own art beside it. The card is the one surface
            // that answers "what IS this power", and it was the only one naming a power without
            // showing it — so a reader arriving from a row they recognized by its picture had
            // to re-identify it by its words.
            //
            // The art and the name share a line rather than the art taking one of its own: this
            // card is read in a panel the free grid lets you shrink, and every line the head
            // spends is one the numbers under it don't get.
            div { class: "info-power__head",
                img {
                    class: "info-power__icon",
                    src: crate::view::icons::power_icon_url(view.icon.as_deref()),
                    alt: "",
                }
                h3 { title: view.internal_name.clone().unwrap_or_default(), "{view.name}" }
            }
            if !view.tags.is_empty() {
                div { class: "info-tags",
                    for tag in &view.tags {
                        span { class: "info-tag", "{tag}" }
                    }
                }
            }
            // The chips ride on the Damage heading, where they answer the question the number
            // beside them raises — 46.99 of WHAT. They only get there if there is a damage block
            // to put them on; a power the converter typed but the engine resolved no damage for
            // keeps them here rather than losing them, and a malformed field is a visible marker
            // either way (Rule 1).
            match &view.damage_types {
                Ok(damage_types) if !damage_types.is_empty() && view.damage.is_none() => rsx! {
                    div { class: "damage-chips",
                        for damage_type in damage_types {
                            span { class: "damage-chip", "data-damage": "{damage_type}", "{damage_type}" }
                        }
                    }
                },
                Ok(_) => rsx! {},
                Err(e) => rsx! {
                    div { class: "load-state error", "{e}" }
                },
            }

            if let Some(fault) = &view.fault {
                div { class: "load-state error", "{fault}" }
            }

            // Above the rows they move, so a number is never read before the state it was read
            // under — the beta's order for the same reason. That is also why they stay OUTSIDE
            // the tabs: an adjuster resolves the numbers on every face, and one parked inside
            // Info would silently be the state an Effects row was read under. Folding the block
            // (folded by default since the owner asked for collapsible sections, 2026-11-24)
            // hides the controls, not their effect — the state they set keeps moving every
            // number below, exactly as it did unfolded.
            if !adjusters.is_empty() {
                AdjusterBlock {
                    adjusters: adjusters.clone(),
                    fold: fold(crate::info_fold_store::section::ADJUSTERS.to_string()),
                }
            }

            // The glance line (info-panel-revamp-3): what this power amounts to, before any
            // fold is opened.
            SummaryLine {
                damage: view.damage.clone(),
                rows: view.headline_rows.clone(),
                proc_per_cast,
            }

            // The one face (info-panel-revamp-10, owner 2026-12-13): the blocks the reader
            // pinned, in the registry's order, then — where the surface draws pin controls —
            // one row of pills at the foot, one per block the power holds: lit when the block
            // leads the face, grey when it hides it, and clicking one moves it between the
            // two. The Everything tab is gone, and with it the folded blocks the foot once
            // drew: the strip is the answer to "where is the rest" and the one place pinning
            // is managed, the head marks toggling the same pins from the blocks themselves.
            div { class: "info-pane",
                FaceBlockList {
                    view: view.clone(),
                    rank_options: rank_options.clone(),
                    proc_per_cast,
                    henchmen: henchmen.clone(),
                    slotted_procs: slotted_procs.clone(),
                    perma_track,
                    pin_controls,
                }
                if pin_controls && present_count > 0 && hidden_count == present_count {
                    div { class: "info-pills__empty",
                        "Nothing is pinned to this face — click a grey pill below to put its block on."
                    }
                }
                if pin_controls {
                    div { class: "info-pills",
                        span { class: "info-pills__label", "Blocks on this face" }
                        for (id, title) in blocks.iter() {
                            button {
                                key: "{id}",
                                class: if is_pinned(id) { "info-pill is-on" } else { "info-pill" },
                                "aria-pressed": is_pinned(id),
                                title: if is_pinned(id) {
                                    "On this face — click to hide it."
                                } else {
                                    "Hidden from this face — click to show it."
                                },
                                onclick: {
                                    let id = id.clone();
                                    move |_| {
                                        if let Some(pin) = pin(id.clone()) {
                                            pin.toggle();
                                        }
                                    }
                                },
                                "{title}"
                            }
                        }
                    }
                }
            }


            // Accepts rides outside the pane for the reason Description does: which sets a
            // power takes is the power's furniture, not a block the face pins or hides.
            if !view.allowed_enhancements.is_empty() {
                FoldedBlock {
                    title: "Accepts",
                    fold: fold(crate::info_fold_store::section::ACCEPTS.to_string()),
                    div { class: "info-tags",
                        for allowed in &view.allowed_enhancements {
                            span { class: "info-tag", "{allowed}" }
                        }
                    }
                }
            }

            // The power in its own words, at the foot — the beta's order, and for the beta's
            // reason: prose is the least dense thing on the card and the least often read
            // twice, so it yields the space above the fold to the numbers someone opened the
            // panel for. It sits OUTSIDE the pane rather than under the last block, because
            // it is the one piece of the card that is true whatever the face pins. Since
            // 2026-11-24 it folds like the rest of the card (owner), and folding it is what
            // this seat was always conceding: the heading costs one row, the folded prose
            // hands back several.
            //
            // The authored description, and not `shortHelp` beside it. `shortHelp`
            // is the designers' shorthand — `Ranged, DMG(Negative), Foe -To Hit` — and every
            // clause in it is said again, better, further up the card: `Ranged` is already a
            // tag, the damage type is a chip on the Damage heading, and the debuff is a row
            // under Effects. It still does the work it is good at, one layer down, where
            // [`PowerView`] reads it to decide WHICH effects lead. A power the export gave no
            // description keeps it as the fallback rather than showing nothing — and the
            // fallback folds under the same key: the one slot, one fold; a section that
            // claimed to fold but left its fallback standing would lie for exactly the
            // powers that need it most.
            if !view.description.is_empty() || view.short_help.is_some() {
                FoldedBlock {
                    title: "Description".to_string(),
                    fold: fold(crate::info_fold_store::section::DESCRIPTION.to_string()),
                    match (view.description.is_empty(), &view.short_help) {
                        (false, _) => rsx! {
                            div { class: "info-description",
                                for (index , paragraph) in view.description.iter().enumerate() {
                                    p { key: "{index}", "{paragraph}" }
                                }
                            }
                        },
                        (true, Some(help)) => rsx! {
                            p { class: "short-help", "{help}" }
                        },
                        (true, None) => rsx! {},
                    }
                }
            }
        }
    }
}

/// The card's blocks the face pins, in the registry's fixed order — the leading list. The
/// foot's pill strip (drawn by the card, not here) shows every block the power holds, lit or
/// grey; this is the list the lit ones draw as.
#[component]
fn FaceBlockList(
    view: PowerView,
    rank_options: Vec<crate::panels::combat::TargetOption>,
    /// Average slotted proc damage per cast, for the Damage block's proc switch.
    proc_per_cast: Option<f64>,
    henchmen: Option<(Db, Power)>,
    slotted_procs: Vec<SlottedProcRow>,
    perma_track: bool,
    /// Draw the pin marks (the surface's `pin_controls`). The pool preview and the slotting
    /// compare draw this list without them, the pool-preview pattern.
    pin_controls: bool,
) -> Element {
    let folds = try_use_context::<crate::info_fold_store::InfoFolds>().map(|f| f.0);
    let fold = |id: String| folds.map(|folds| crate::info_fold_store::InfoFold::new(folds, id));
    let pins = try_use_context::<crate::info_pin_store::InfoPins>().map(|p| p.0);
    let pin = move |id: String| pins.map(|pins| crate::info_pin_store::Pin::new(pins, id));
    let is_pinned = move |id: &str| match pins {
        Some(pins) => crate::info_pin_store::pinned(&pins.read(), id),
        None => crate::info_pin_store::default_pinned(id),
    };
    // The mark, only where the surface draws pin controls.
    let mark = move |id: &str| {
        let id = id.to_string();
        pin_controls.then(|| pin(id)).flatten()
    };

    rsx! {
        // Damage — a summon's pets are its damage, so they take its seat and its mark:
        // one unit, two headings, one answer to "do I look at this power's damage".
        if (view.damage.is_some() || henchmen.is_some()) && is_pinned(crate::info_pin_store::block::DAMAGE) {
            if let Some(damage) = &view.damage {
                DamageBlock {
                    damage: damage.clone(),
                    rank_options: rank_options.clone(),
                    proc_per_cast,
                    fold: fold(crate::info_pin_store::block::DAMAGE.to_string()),
                    pin: mark(crate::info_pin_store::block::DAMAGE),
                }
            }
            if let Some((database, power)) = &henchmen {
                crate::panels::henchmen::HenchmanView {
                    database: database.clone(),
                    power: power.clone(),
                    fold: fold(crate::info_pin_store::block::DAMAGE.to_string()),
                    pin: mark(crate::info_pin_store::block::DAMAGE),
                }
            }
        }
        if !view.headline_rows.is_empty() && is_pinned(crate::info_pin_store::block::EFFECTS) {
            EffectLines {
                title: "Effects",
                rows: view.headline_rows.clone(),
                fold: fold(crate::info_pin_store::block::EFFECTS.to_string()),
                pin: mark(crate::info_pin_store::block::EFFECTS),
            }
        }
        if view.damage.is_some() && is_pinned(crate::info_pin_store::block::TIERS) {
            if let Some(damage) = &view.damage {
                DamageTiers {
                    damage: damage.clone(),
                    fold: fold(crate::info_pin_store::block::TIERS.to_string()),
                    pin: mark(crate::info_pin_store::block::TIERS),
                }
            }
        }
        // The full effect grid, section by section — the Base/Slotted/Total form.
        for section in &view.sections {
            if is_pinned(&crate::info_pin_store::block::grid(section.title)) {
                EffectTable {
                    title: section.title,
                    rows: section.rows.clone(),
                    fold: fold(crate::info_pin_store::block::grid(section.title)),
                    pin: mark(&crate::info_pin_store::block::grid(section.title)),
                }
            }
        }
        for group in &view.execution_groups {
            if is_pinned(&crate::info_pin_store::block::execution(group.title)) {
                StatTiles {
                    title: group.title,
                    rows: group.rows.clone(),
                    fold: fold(crate::info_pin_store::block::execution(group.title)),
                    pin: mark(&crate::info_pin_store::block::execution(group.title)),
                    // The shape subsection rides the group that carries the radius
                    // and arc rows — Reach, by construction.
                    shape: (group.title == "Reach")
                        .then(|| {
                            crate::shape::ShapeNumbers::of(
                                view.radius,
                                view.arc,
                                view.range,
                            )
                        })
                        .flatten(),
                    shape_fold: (group.title == "Reach")
                        .then(|| {
                            fold(crate::info_fold_store::section::SHAPE.to_string())
                        })
                        .flatten(),
                }
            }
        }
        // How far into ED this power's slotting is (info-panel-revamp-4), with the
        // reader's switch between counted, slotted and both. Folded by default:
        // a slotting audit is not a headline.
        if !view.enhancement_breakdown.is_empty() && is_pinned(crate::info_pin_store::block::ED) {
            FoldedBlock {
                title: "Enhancement Diversification",
                fold: fold(crate::info_pin_store::block::ED.to_string()),
                pin: mark(crate::info_pin_store::block::ED),
                crate::ed_view::EdBreakdown {
                    rows: view.enhancement_breakdown.clone(),
                    switch: true,
                },
            }
        }
        // What is left when no aspect was slotted: the plain after-ED list.
        if view.enhancement_breakdown.is_empty()
            && !view.enhancement_bonuses.is_empty()
            && is_pinned(crate::info_pin_store::block::BONUSES)
        {
            FoldedBlock {
                title: "Enhancement bonuses (after ED)",
                fold: fold(crate::info_pin_store::block::BONUSES.to_string()),
                pin: mark(crate::info_pin_store::block::BONUSES),
                dl { class: "info-pairs",
                    for (aspect , value) in &view.enhancement_bonuses {
                        dt { "{aspect}" }
                        dd { class: "is-buffed", "{value}" }
                    }
                }
            }
        }
        if !slotted_procs.is_empty() && is_pinned(crate::info_pin_store::block::PROCS) {
            SlottedProcBlock {
                rows: slotted_procs.clone(),
                fold: fold(crate::info_pin_store::block::PROCS.to_string()),
                pin: mark(crate::info_pin_store::block::PROCS),
            }
        }
        if let Some(perma) = view.perma {
            if is_pinned(crate::info_pin_store::block::PERMA) {
                PermaTracker {
                    perma,
                    track: perma_track,
                    internal_name: view.internal_name.clone(),
                    fold: fold(crate::info_pin_store::block::PERMA.to_string()),
                    pin: mark(crate::info_pin_store::block::PERMA),
                }
            }
        }
    }
}
/// The proc pieces slotted in `selected`, each paired with what the last recalculate measured
/// it contributing. Shared by the Info panel and the floating power card, so the two can never
/// disagree about a power's procs.
pub fn slotted_proc_rows(
    database: &Db,
    build: &coh_data::CharacterState,
    totals: &coh_math::CalculatedTotals,
    selected: &crate::shell::PowerRef,
) -> Vec<SlottedProcRow> {
    let Some(power) = resolve_power_def(database, &selected.powerset_id, &selected.power) else {
        return Vec::new();
    };
    let pieces =
        coh_math::procs::slotted_procs(build, database, &selected.powerset_id, power.ident());
    crate::panels::slotted_procs::rows(pieces, &totals.proc_breakdown)
}

/// What the slotted damage procs add to one cast on average: `None` when nothing slotted here
/// deals damage per cast, so the Procs switch is not offered.
fn proc_per_cast(slotted_procs: &[SlottedProcRow]) -> Option<f64> {
    slotted_procs
        .iter()
        .any(|row| {
            row.proc
                .damage
                .as_ref()
                .is_some_and(|d| d.per_cast.is_some())
        })
        .then(|| {
            let pieces: Vec<_> = slotted_procs.iter().map(|row| row.proc.clone()).collect();
            coh_math::procs::proc_damage_per_cast(&pieces)
        })
}

/// The floating power card (beta `PowerInfoTooltip`): the Info face of [`PowerViewCard`] cut
/// to what a glance needs — name, tags, the designers' one-line summary, damage, effects and
/// cost. Built from the same [`PowerView`], so it reads the same numbers as the panel. No
/// tabs, adjusters or description: the card ignores the pointer, so nothing on it can be used.
#[component]
pub fn PowerTooltipCard(view: PowerView, slotted_procs: Vec<SlottedProcRow>) -> Element {
    rsx! {
        div { class: "info-power info-power--tooltip",
            div { class: "info-power__head",
                img {
                    class: "info-power__icon",
                    src: crate::view::icons::power_icon_url(view.icon.as_deref()),
                    alt: "",
                }
                h3 { "{view.name}" }
            }
            if !view.tags.is_empty() {
                div { class: "info-tags",
                    for tag in &view.tags {
                        span { class: "info-tag", "{tag}" }
                    }
                }
            }
            if let Some(help) = &view.short_help {
                p { class: "short-help", "{help}" }
            }
            if let Some(fault) = &view.fault {
                div { class: "load-state error", "{fault}" }
            }
            if let Some(damage) = &view.damage {
                DamageBlock {
                    damage: damage.clone(),
                    rank_options: Vec::new(),
                    proc_per_cast: proc_per_cast(&slotted_procs),
                }
            }
            if !view.headline_rows.is_empty() {
                EffectLines { title: "Effects", rows: view.headline_rows.clone() }
            }
            for group in &view.execution_groups {
                // No shape subsection here: the hover card ignores the pointer, so a fold it
                // cannot open would be chrome — the diagram lives on the Info panel's Reach
                // block, where the reader can keep it open while they toggle.
                StatTiles {
                    title: group.title,
                    rows: group.rows.clone(),
                }
            }
        }
    }
}

/// The damage block — what this power deals against the build's chosen target.
///
/// Four groups, never merged. The certain rows and their total are what every landed hit
/// deals. The conditional rows (a critical, an inert component) sit under their own heading
/// with the reason on each, because a hit-time roll averaged into the number above would be a
/// figure no single hit ever deals. The situational rows are components whose condition only the
/// fight can answer (the foe is held, it carries a debuff), stated as what they add when it
/// holds. The unresolved lines are what is left: components whose amount is unknowable too
/// (Rule 1: shown, not dropped).
///
/// A row that belongs to a named mechanic says so, in the game's own words for it — the
/// annotation reads `CritLarge · ScrapperCrit_ST · 10% chance` rather than `10% chance`. The
/// panel never looks the name up; it renders what `power_view::mechanic_names` took verbatim
/// from the export.
///
/// Slotted damage procs are flat, so a damage buff or the archetype cap that moved the hit does
/// not move them. By default their average is added into the headline, since that is the number
/// players expect, and an "In total" chip beside the switch takes it back out. The delta never
/// includes it, or it would credit the build for damage it did not scale. Either way they keep
/// their own line, their own colour on the bar, and a switch (the beta's "Procs") that also
/// governs the attack chain.
#[component]
fn DamageBlock(
    damage: DamageView,
    rank_options: Vec<crate::panels::combat::TargetOption>,
    /// Average slotted proc damage per cast, or `None` when the power holds no damage proc.
    #[props(default)]
    proc_per_cast: Option<f64>,
    /// The section's persisted fold. The head row stays whole when folded — the chips and
    /// the reading switches are the answer to "a number of what", and a folded section
    /// still has to say what it is hiding — and everything under the head folds.
    #[props(default = None)]
    fold: Option<crate::info_fold_store::InfoFold>,
    /// The block's pin, when the surface draws pin controls (info-panel-revamp-10).
    #[props(default = None)]
    pin: Option<crate::info_pin_store::Pin>,
) -> Element {
    let session = use_context::<crate::build_session::BuildSession>();
    let folded = fold.as_ref().is_some_and(|f| f.folded());
    let target_class = session.build.read().combat.target_class.clone();
    let target_held = session.build.read().combat.target_held;
    // The per-component rows only earn their space where there is more than one component to
    // tell apart — with a single one the headline number IS that row, and printing it again
    // under itself reads as a second hit rather than the same one named. `total` is `Some`
    // exactly when there were two or more, which is the same question, already answered.
    let itemised = damage.total.is_some();
    // The reading is a shell-wide preference so it holds across powers, like the beta's. A
    // surface mounted outside the shell keeps a local one rather than failing.
    let local_metric = use_signal(DamageMetric::default);
    let mut metric = try_use_context::<crate::damage_metric_store::DamageMetricPref>()
        .map_or(local_metric, |pref| pref.0);
    let local_procs = use_signal(|| true);
    let mut include_procs = try_use_context::<crate::damage_metric_store::ProcDamagePref>()
        .map_or(local_procs, |pref| pref.0);
    let local_procs_in_total = use_signal(|| true);
    let mut procs_in_total = try_use_context::<crate::damage_metric_store::ProcFoldPref>()
        .map_or(local_procs_in_total, |pref| pref.0);
    let fold_procs = procs_in_total();
    // Per cast, in damage units — what the bar draws. Zero when switched off or nothing fires.
    let procs_shown = proc_per_cast.filter(|_| include_procs()).unwrap_or(0.0);
    let hero = damage.hero(metric(), if fold_procs { procs_shown } else { 0.0 });
    let proc_reading = damage
        .proc_reading(metric(), procs_shown)
        .filter(|v| *v > 0.0);
    rsx! {
        div { class: "info-block",
            div { class: "info-block__head",
                div { class: "info-block__title",
                    InfoHeading { title: "Damage", fold }
                    if let Some(pin) = pin {
                        PinButton { pin }
                    }
                }
                if damage.capped {
                    span { class: "info-flag", "at the archetype cap" }
                }
                // 46.99 of WHAT. They sit on the same line as the word that raises the
                // question, and they are read off the components the 46.99 was read off — one
                // source, so the label can never describe a different build state than the
                // number beside it (CHIPTYPE-1).
                if !damage.types.is_empty() {
                    div { class: "damage-chips",
                        for damage_type in damage.types.iter() {
                            span { class: "damage-chip", "data-damage": "{damage_type}", "{damage_type}" }
                        }
                    }
                }
                if proc_per_cast.is_some() {
                    button {
                        r#type: "button",
                        class: "damage-procs",
                        "aria-pressed": include_procs(),
                        title: "Include the slotted damage procs' average damage, here and in the attack chain",
                        onclick: move |_| {
                            let on = include_procs();
                            include_procs.set(!on);
                        },
                        "Procs"
                    }
                    // Only while procs are counted: with them off there is nothing to add in.
                    if include_procs() {
                        button {
                            r#type: "button",
                            class: "damage-procs",
                            "aria-pressed": fold_procs,
                            title: "Add the proc average into the damage number, rather than only listing it below. The % gain leaves it out either way, since proc damage is flat",
                            onclick: move |_| procs_in_total.set(!fold_procs),
                            "In total"
                        }
                    }
                }
                // The beta's DMG / DPA / DPS / DPE switch. It changes the hero line only: the
                // bar and the component rows stay in damage per hit, which is the one unit every
                // power shares and the bar's common scale is measured in.
                div {
                    class: "damage-metric",
                    role: "radiogroup",
                    "aria-label": "Damage reading",
                    for choice in DamageMetric::ALL {
                        button {
                            key: "{choice.label()}",
                            r#type: "button",
                            role: "radio",
                            class: if metric() == choice { "damage-metric__choice is-active" } else { "damage-metric__choice" },
                            "aria-checked": metric() == choice,
                            title: choice.title(),
                            onclick: move |_| metric.set(choice),
                            "{choice.label()}"
                        }
                    }
                }
            }
            // The hit this build lands, the hit the game ships, and the gap. One line, because
            // they are one number read three ways — the base is an anchor for the headline, not
            // a second figure competing with it, and the weights say so.
            if !folded {
                match hero {
                Ok(hero) => rsx! {
                    div { class: "damage-hero",
                        // The card's biggest scan target takes the hue the dashboard gives the same
                        // number, so a damage figure looks like a damage figure in both places.
                        span { class: "damage-hero__value", "{hero.headline}" }
                        span { class: "damage-hero__base",
                            "base "
                            span { class: "damage-hero__base-value", "{hero.base_text}" }
                        }
                        if let Some(delta) = &hero.delta {
                            span { class: "damage-hero__delta", "{delta}" }
                        }
                    }
                },
                Err(why) => rsx! {
                    div { class: "damage-hero",
                        span { class: "damage-hero__value", "—" }
                        span { class: "damage-hero__base", "{why}" }
                    }
                },
            }
            if let Some(reading) = proc_reading {
                div {
                    class: "damage-proc",
                    title: "Average damage the slotted procs add per activation: each proc's hit times its chance. Flat, so damage buffs and the damage cap do not touch it, and the % above leaves it out.",
                    if fold_procs { "incl. +{reading:.1} proc" } else { "+{reading:.1} proc" }
                }
            }
            if damage.reference > 0.0 {
                DamageBar { damage: damage.clone(), procs: procs_shown }
            }
            if itemised {
                h5 { "Components" }
                div { class: "info-lines",
                    for row in damage.certain.iter() {
                        InfoLine { key: "{row.key}", row: row.clone() }
                    }
                }
            }
            if !damage.conditional.is_empty() {
                h5 { "Only on a roll" }
                div { class: "info-lines",
                    for row in damage.conditional.iter() {
                        InfoLine { key: "{row.key}", row: row.clone() }
                    }
                }
            }
            if !damage.situational.is_empty() {
                h5 { "Only in some situations" }
                div { class: "info-lines",
                    for row in damage.situational.iter() {
                        InfoLine { key: "{row.key}", row: row.clone() }
                    }
                }
            }
            // Components that turn on the enemy's rank (the Scrapper critical, chiefly) wait on a
            // choice the planner can make, so the choice is offered here rather than the gate
            // printed. It writes the same target the Combat panel's Target row does.
            // Containment and its kin wait on the foe's mez state, which the planner can't see but
            // the player can say. Kept in reach once said, on the powers it moved, so it can be
            // taken back where it was given.
            if damage.waiting_on_held > 0 || damage.held_counted > 0 {
                HeldPrompt { held: target_held }
            }
            match &damage.target_stacks {
                Ok(stacks) => rsx! {
                    for stack in stacks.iter() {
                        StacksPrompt { key: "{stack.path}", stack: stack.clone() }
                    }
                },
                Err(e) => rsx! {
                    div { class: "load-state error", "{e}" }
                },
            }
                if damage.waiting_on_rank > 0 {
                    RankPrompt {
                        count: damage.waiting_on_rank,
                        options: rank_options.clone(),
                        chosen: target_class,
                    }
                }
                for (index , note) in damage.unresolved.iter().enumerate() {
                    p { key: "{index}", class: "info-gap", "{note}" }
                }
            }
        }
    }
}

/// The held-target switch for damage that waits on the foe being controlled. Reads and writes
/// [`coh_data::CombatContext::target_held`], the same setting as the Combat panel's row.
#[component]
fn HeldPrompt(held: bool) -> Element {
    let session = use_context::<crate::build_session::BuildSession>();
    rsx! {
        label {
            class: "info-rank",
            title: "Counts damage that needs a held, stunned, slept, immobilized or afraid foe, such as Containment. Also in the Combat panel.",
            input {
                r#type: "checkbox",
                checked: held,
                onchange: move |evt: Event<FormData>| {
                    let on = evt.checked();
                    session.commit(move |s| s.combat.target_held = on);
                },
            }
            span { "Count it as if the target is held (Containment)" }
        }
    }
}

/// How many of a counted power the target carries, for damage that grows with it (Spines'
/// Poison). Reads and writes [`coh_data::CombatContext::target_stacks`], the same setting as the
/// Combat panel's row.
#[component]
pub fn StacksPrompt(stack: coh_data::target_stacks::TargetStack) -> Element {
    let session = use_context::<crate::build_session::BuildSession>();
    let count = session
        .build
        .read()
        .combat
        .target_stacks
        .get(&stack.path)
        .copied()
        .unwrap_or(0);
    let path = stack.path.clone();
    rsx! {
        label {
            class: "info-rank info-stacks",
            title: "How many {stack.name} stacks the target already carries. Each of your hits adds one. Also in the Combat panel.",
            span { "{stack.name} stacks on the target" }
            div { class: "slider info-stacks__slider",
                input {
                    r#type: "range",
                    min: "0",
                    max: stack.max_count.map(|max| max.to_string()).unwrap_or_default(),
                    step: "1",
                    value: "{count}",
                    "aria-label": "{stack.name} stacks on the target",
                    onchange: move |evt: Event<FormData>| {
                        let Ok(count) = evt.value().parse::<u32>() else {
                            return;
                        };
                        let path = path.clone();
                        session.commit(move |s| {
                            if count == 0 {
                                s.combat.target_stacks.remove(&path);
                            } else {
                                s.combat.target_stacks.insert(path.clone(), count);
                            }
                        });
                    },
                }
                span { class: "combat-value mono", "{count}" }
            }
        }
    }
}

/// The rank chooser for damage that depends on who is being hit. Reads and writes
/// [`coh_data::CombatContext::target_class`], so it and the Combat panel's Target row are one
/// setting shown in two places.
#[component]
fn RankPrompt(
    count: usize,
    options: Vec<crate::panels::combat::TargetOption>,
    chosen: Option<String>,
) -> Element {
    let session = use_context::<crate::build_session::BuildSession>();
    let what = if count == 1 {
        "One damage roll depends"
    } else {
        "Some damage rolls depend"
    };
    if options.is_empty() {
        return rsx! {
            div { class: "info-rank",
                "{what} on the enemy's rank. Set the Target in the Combat panel to see it."
            }
        };
    }
    rsx! {
        div { class: "info-rank",
            span { "{what} on the enemy's rank. Choose one to see it:" }
            select {
                class: "select-compact",
                "aria-label": "Target rank",
                value: chosen.unwrap_or_default(),
                onchange: move |evt: Event<FormData>| {
                    let chosen = evt.value();
                    session.commit(move |s| {
                        s.combat.target_class = (!chosen.is_empty()).then(|| chosen.clone());
                    });
                },
                option { value: "", "Choose a rank" }
                for option in options {
                    option { value: "{option.class}", "{option.label}" }
                }
            }
        }
    }
}

/// The card's glance line (info-panel-revamp-3): the power's damage as one figure and its
/// top-line effects as one figure each — never tiered, never broken down — above the tab strip,
/// so both faces open on the same headline. Lehrerin's sketch from the thread: total damage as
/// one figure, +def-style effects as one figure each.
///
/// The damage figure is the Damage block's own hero read — same metric, same proc switches — so
/// the line above the tabs and the headline below it can never disagree about what the power
/// hits for. The effects are the view's own headline rows — what the authored summary names,
/// plus anything the power does to the reader — deduped and capped so the line stays a line;
/// the rows past that are one heading under the tabs, and the cap says so rather than hiding
/// them silently.
#[component]
fn SummaryLine(
    damage: Option<DamageView>,
    rows: Vec<EffectRow>,
    /// The slotted procs' average per cast, as the card computes it — the hero read adds it
    /// exactly when the reader's switches say so, the same rule the Damage block follows.
    #[props(default)]
    proc_per_cast: Option<f64>,
) -> Element {
    /// How many effect figures the line carries before it stops being a line.
    const CAP: usize = 3;
    // The same three reads the Damage block makes, with the same fallbacks for a surface
    // mounted outside the shell: the glance line must show the reading the block shows.
    let local_metric = use_signal(DamageMetric::default);
    let metric = try_use_context::<crate::damage_metric_store::DamageMetricPref>()
        .map_or(local_metric, |pref| pref.0);
    let local_procs = use_signal(|| true);
    let include_procs = try_use_context::<crate::damage_metric_store::ProcDamagePref>()
        .map_or(local_procs, |pref| pref.0);
    let local_procs_in_total = use_signal(|| true);
    let procs_in_total = try_use_context::<crate::damage_metric_store::ProcFoldPref>()
        .map_or(local_procs_in_total, |pref| pref.0);
    let procs_shown = proc_per_cast.filter(|_| include_procs()).unwrap_or(0.0);
    let headline = damage.as_ref().map(|damage| {
        damage
            .hero(metric(), if procs_in_total() { procs_shown } else { 0.0 })
            .map(|hero| hero.headline)
            .unwrap_or_else(|_| damage.headline.clone())
    });

    // One figure per (what the row is, what it reads): a second instance of the same buff at
    // the same number — Soul Drain's `+Damage (others)` — is the glance line repeating itself,
    // so the first says it and the rest live under the tabs. The stem drops the parenthetical
    // that names the instance or the duration; the value is the number this build HAS.
    let mut seen: std::collections::HashSet<(String, String)> = std::collections::HashSet::new();
    let figures: Vec<&EffectRow> = rows
        .iter()
        .filter(|row| {
            let value = row
                .enhanced_final
                .clone()
                .unwrap_or_else(|| row.base.clone());
            let stem = row.label.split(" (").next().unwrap_or(&row.label);
            seen.insert((stem.to_string(), value))
        })
        .collect();

    if headline.is_none() && figures.is_empty() {
        return rsx! {};
    }
    let overflow = figures.len().saturating_sub(CAP);
    rsx! {
        div { class: "info-summary",
            if let Some(headline) = headline {
                span { class: "info-summary__fig",
                    span {
                        class: "info-summary__value",
                        style: hue_style(crate::panels::stat_registry::StatFamily::Damage.token()),
                        "{headline}"
                    }
                    span { class: "info-summary__unit", "dmg" }
                }
            }
            for row in figures.iter().take(CAP) {
                span { class: "info-summary__fig",
                    span { class: "info-summary__label", "{row.label}" }
                    span {
                        class: "info-summary__value",
                        style: hue_style(row.token),
                        {row.enhanced_final.clone().unwrap_or_else(|| row.base.clone())}
                    }
                }
            }
            if overflow > 0 {
                span { class: "info-summary__more", "+{overflow} more" }
            }
        }
    }
}

/// Effect rows at their most compact: one line each, stating the number this build HAS.
///
/// The three-tier grid this replaces on the Info face asks the reader to walk four columns to
/// reach one answer, and on the leading face the answer is the whole point — the columns are
/// still there, one tab over, for the reader who came to ask what their slotting bought.
///
/// The base is printed beside the value only where the build MOVED it. A row nothing has touched
/// showing "−9.38% base −9.38%" spends a line saying the same number twice; a row that did move
/// needs the anchor, and its presence is itself the signal that something here is enhanced.
#[component]
fn EffectLines(
    title: String,
    rows: Vec<EffectRow>,
    #[props(default = None)] fold: Option<crate::info_fold_store::InfoFold>,
    #[props(default = None)] pin: Option<crate::info_pin_store::Pin>,
) -> Element {
    rsx! {
        FoldedBlock { title, fold, pin,
            div { class: "info-lines",
                for row in rows.iter() {
                    InfoLine { key: "{row.key}", row: row.clone() }
                }
            }
        }
    }
}

/// One compact line. Its own component rather than markup inside [`EffectLines`] because the
/// damage block needs the same line under its own SUB-headings — components, and the rows that
/// only land on a roll — and reaching for `EffectLines` there would nest a titled block inside a
/// titled block, drawing that block's top rule across the middle of the damage it belongs to.
#[component]
fn InfoLine(row: EffectRow) -> Element {
    rsx! {
        div { class: "info-line",
            span { class: "info-line__label", "{row.label}" }
            // Qualifiers ride with the LABEL, not at the far edge. `(6s)` and `10% chance` say
            // which number this is rather than being numbers of their own, and parking them
            // against the right margin put them in the column the eye scans for values while
            // opening a void in the middle of every row.
            span { class: "info-line__note",
                if let Some(mechanic) = &row.mechanic {
                    span { class: "info-row__mechanic", "{mechanic}" }
                }
                if let Some(magnitude) = &row.magnitude {
                    span { "{magnitude}" }
                }
                if let Some(duration) = &row.duration {
                    span { "{duration}" }
                }
            }
            // The hairline that carries the eye across. It takes every pixel of slack, so the
            // number stays flush right at any panel width and the run between is never blank.
            span { class: "leader" }
            if row.enhanced_changed || row.final_changed {
                span { class: "info-line__base", "base {row.base}" }
            }
            // Hue says what KIND of number this is, never whether it is good news — the same
            // rule the dashboard reads by, so a defense row looks the same in both places. It
            // rides on the value rather than the label because the value is what the eye goes
            // to first, and the label beside it is already the plainer of the two.
            span { class: "info-line__value", style: hue_style(row.token),
                {row.enhanced_final.clone().unwrap_or_else(|| row.base.clone())}
            }
        }
    }
}

/// Split a tile value that states a cap inline — the hit-chance row's
/// `"47.7% (capped from 96.4%)"` — into the reading and the parenthetical, so the tile can
/// render the second at the annotation's size. `None` for every other value: the marker is
/// ours, authored in [`crate::view::power_view`], and nothing else carries it.
fn split_cap_note(value: &str) -> Option<(&str, &str)> {
    let at = value.find(" (capped from ")?;
    Some((value[..at].trim_end(), &value[at + 1..]))
}

/// What the power costs to fire and where it reaches — a value over the word for it.
///
/// Tiles rather than rows because these are the card's independent facts: nothing here is read
/// against its neighbour the way two damage components are, so the grid can wrap to whatever
/// width the panel has instead of holding a column shape it has to defend.
///
/// Each tile states the number this build HAS, with the shipped value beneath it only where
/// slotting or a global moved it — the same grammar as the damage headline, and the same reason:
/// a tile reading "4s / base 4s" spends its second line agreeing with its first.
#[component]
fn StatTiles(
    title: String,
    rows: Vec<EffectRow>,
    #[props(default = None)] fold: Option<crate::info_fold_store::InfoFold>,
    #[props(default = None)] pin: Option<crate::info_pin_store::Pin>,
    /// The Reach group's shape subsection (info-panel-revamp-6): `Some` when the power states a
    /// radius or an arc, the one group where a diagram has something to draw.
    #[props(default = None)]
    shape: Option<crate::shape::ShapeNumbers>,
    /// The subsection's own persisted fold — a key inside the Reach block, so the reader can
    /// keep the diagram open while the tiles fold away from it, or the reverse.
    #[props(default = None)]
    shape_fold: Option<crate::info_fold_store::InfoFold>,
) -> Element {
    rsx! {
        FoldedBlock { title, fold, pin,
            div { class: "stat-tiles",
                for row in rows.iter() {
                    div { key: "{row.key}", class: "stat-tile",
                        // The same `--stat-hue` channel the dashboard's rows carry, and the same
                        // rule: hue says what KIND of number this is so the eye can find the one
                        // it wants, never whether the number is good news. A family with no hue
                        // of its own sets nothing and the value falls back to plain ink, which
                        // is what keeps the coloured tiles worth finding.
                        span { class: "stat-tile__value", style: hue_style(row.token),
                            {
                                let value =
                                    row.enhanced_final.clone().unwrap_or_else(|| row.base.clone());
                                match split_cap_note(&value) {
                                    // The hit-chance tile states its cap inline ("47.7% (capped
                                    // from 96.4%)"); the parenthetical is provenance, not the
                                    // reading, so it drops to the annotation's size instead of
                                    // shouting with the value.
                                    Some((main, note)) => rsx! {
                                        "{main}"
                                        span { class: "stat-tile__cap", "{note}" }
                                    },
                                    None => rsx! { "{value}" },
                                }
                            }
                        }
                        span { class: "stat-tile__label", "{row.label}" }
                        if row.enhanced_changed || row.final_changed {
                            span { class: "stat-tile__base", "base {row.base}" }
                        }
                    }
                }
            }
            if let Some(shape) = shape {
                crate::shape::ShapeSubsection { shape, fold: shape_fold }
            }
        }
    }
}

/// The hit at a glance — three nested fills on one shared scale.
///
/// The three tiers are drawn as overlapping fills rather than a stacked bar, because they are
/// three readings of ONE hit and not three hits to add up: base sits in front of slotted, which
/// sits in front of the build's total, so each is read as how far along the same track that
/// tier reaches. Where slotting moved nothing the fills coincide and the bar reads as one
/// block, which is the honest picture of a power nothing has been spent on.
///
/// The scale is [`DamageView::reference`] — the hardest hit this build's chosen powersets can
/// produce, shared across every power — so two powers' bars can be compared directly. That is
/// the whole point of the bar: the numbers beside it already say what one power does, and only a
/// common scale says which of two hits harder without the reader doing arithmetic.
///
/// It matters that the scale is the SETS and not the build's hardest pick. A reference taken over
/// picked powers is always attained by one of them, so every build had a power pegged at full and
/// a reader learned nothing from seeing it there. Measured against the sets, a full bar is a
/// thing a build can fail to be — which is the only way a full bar carries information.
///
/// Slotted damage procs take their own segment past the final fill, in their own colour, as in
/// the beta. They are flat damage that no buff and no cap reaches, so they sit after the edge the
/// cap tick marks rather than inside it. A Build Up proc is different: its +damage is a buff, and
/// it is already inside the final fill. The scale widens to fit the procs where the hit and its
/// procs together out-reach the sets' hardest hit, so the segment is never cut off.
#[component]
fn DamageBar(damage: DamageView, #[props(default)] procs: f64) -> Element {
    let reference = damage.reference.max(damage.tiers.r#final + procs);
    let width = |value: f64| (value / reference * 100.0).clamp(0.0, 100.0);
    let base = width(damage.tiers.base);
    let enhanced = width(damage.tiers.enhanced);
    let total = width(damage.tiers.r#final);
    let proc_width = width(procs).min(100.0 - total);
    // What a full bar MEANS depends on what the track is, so the title says which. Reaching the
    // ceiling is an achievement about the build; reaching the end of a track that is only this
    // power itself (no ceiling could be stated) is not a claim about anything at all.
    let scale_note = if damage.tiers.r#final >= damage.reference {
        "full bar — nothing in these powersets hits harder, even slotted out"
    } else {
        "scaled to the hardest hit these powersets can produce"
    };
    rsx! {
        div {
            class: "damage-bar",
            role: "img",
            title: "{scale_note}",
            "aria-label": "Damage relative to the hardest hit these powersets can produce",
            div { class: "damage-bar__fill damage-bar__fill--total", style: "width: {total}%;" }
            div {
                class: "damage-bar__fill damage-bar__fill--enhanced",
                style: "width: {enhanced}%;",
            }
            div { class: "damage-bar__fill damage-bar__fill--base", style: "width: {base}%;" }
            if proc_width > 0.0 {
                div {
                    class: "damage-bar__procs",
                    style: "left: {total}%; width: {proc_width}%;",
                }
            }
            // The cap is a fact about the number, not about the length: a capped hit and an
            // uncapped one of the same size draw the same bar, so without this the reader has
            // no way to tell that more damage buff would do nothing.
            if damage.capped {
                div { class: "damage-bar__cap", style: "left: {total}%;" }
            }
        }
    }
}

/// The damage components tier by tier — what the game ships, what this power's slotting did to
/// it, and what the build's globals made of that.
///
/// The Info face states the hit as one headline number because that is the question a power is
/// opened for; this is the same hit taken apart, and it is the only place the MIDDLE tier of a
/// component survives. The headline's delta compares the two ends, and the bar draws all three
/// in aggregate — neither can say which of two components your slotting reached.
#[component]
fn DamageTiers(
    damage: DamageView,
    #[props(default = None)] fold: Option<crate::info_fold_store::InfoFold>,
    #[props(default = None)] pin: Option<crate::info_pin_store::Pin>,
) -> Element {
    rsx! {
        FoldedBlock { title: "Damage tiers", fold, pin,
            if !damage.certain.is_empty() || damage.total.is_some() {
                div { class: "info-rows",
                    div { class: "info-rows__head",
                        span { "" }
                        span { "Base" }
                        span { "Slotted" }
                        span { "Total" }
                    }
                    for row in damage.certain.iter().chain(damage.total.iter()) {
                        DamageRow { row: row.clone() }
                    }
                }
            }
            if !damage.conditional.is_empty() {
                h5 { "Only on a roll" }
                div { class: "info-rows",
                    for row in damage.conditional.iter() {
                        DamageRow { row: row.clone() }
                    }
                }
            }
            if !damage.situational.is_empty() {
                h5 { "Only in some situations" }
                div { class: "info-rows",
                    for row in damage.situational.iter() {
                        DamageRow { row: row.clone() }
                    }
                }
            }
        }
    }
}

/// The `--stat-hue` declaration for a row's stat family, or none at all.
///
/// Neutral is the families' own "this number has no hue" — recharge, cast time, arc — and it
/// resolves to a DIMMER ink than body text. Setting it would push most of a card's numbers a
/// rung down to make a minority stand out, which is the opposite trade: the point of the channel
/// is that a coloured number is findable, and that only holds while the uncoloured ones are
/// still fully legible. So a neutral family declares nothing and the CSS fallback keeps plain
/// ink.
fn hue_style(token: &'static str) -> String {
    match token == crate::panels::stat_registry::StatFamily::Neutral.token() {
        true => String::new(),
        false => format!("--stat-hue: {token};"),
    }
}

/// One damage row. Shares the three-column shape of [`EffectTable`]'s rows but not its markup:
/// a damage row's annotation carries the tick arithmetic and the roll, which is more than a
/// mez magnitude, and every damage tier is always present (an em dash would read as "slotting
/// cannot move this").
#[component]
fn DamageRow(row: EffectRow) -> Element {
    rsx! {
        div { class: "info-row",
            span { class: "info-row__label", style: "color: {row.token};",
                "{row.label}"
                if let Some(mechanic) = &row.mechanic {
                    span { class: "info-row__mechanic", "{mechanic}" }
                }
                if let Some(annotation) = &row.magnitude {
                    span { class: "info-row__note", "{annotation}" }
                }
                if let Some(duration) = &row.duration {
                    span { class: "info-row__duration", "{duration}" }
                }
            }
            span { class: "info-row__base", "{row.base}" }
            span {
                class: if row.enhanced_changed { "info-row__tier is-buffed" } else { "info-row__tier" },
                {row.enhanced.clone().unwrap_or_default()}
            }
            span {
                class: if row.final_changed { "info-row__total is-global" } else { "info-row__total" },
                {row.enhanced_final.clone().unwrap_or_default()}
            }
        }
    }
}

/// One titled block of effect rows, three-tier: base · with this power's slotting · with the
/// build's globals folded in.
///
/// The three numeric columns are three CLAIMS — what the game ships, what this power's slotting
/// did, what the build gets — and a row no enhancement aspect reaches has only one claim, true
/// in all three. So it renders as one figure spanning them, carried over by a leader, rather
/// than as a base and two em dashes. Two cells saying "not here" is the same defect the
/// execution block had: the pair used to be a second `facts` list beside this one, two thirds
/// of whose cells were that dash, and PR4 answered it there by making those rows tiles
/// ([`StatTiles`]) grouped by meaning.
///
/// What does NOT follow from that is splitting a section into an enhanceable half and a fixed
/// half. That is the enhancement system wearing a heading again — the thing PR4 took OUT of the
/// execution block — and inside Debuffs it would file a −Regen away from the −Recovery a reader
/// compares it against. The rows stay in one list in the view's order; only the shape of the
/// untouched row's own cells changes.
///
/// The Details face's form, and only its form.
#[component]
fn EffectTable(
    title: String,
    rows: Vec<EffectRow>,
    #[props(default = None)] fold: Option<crate::info_fold_store::InfoFold>,
    #[props(default = None)] pin: Option<crate::info_pin_store::Pin>,
) -> Element {
    rsx! {
        FoldedBlock { title, fold, pin,
            if !rows.is_empty() {
            div { class: "info-rows",
                div { class: "info-rows__head",
                    span { "" }
                    span { "Base" }
                    span { "Slotted" }
                    span { "Total" }
                }
                for row in rows.iter() {
                    div { key: "{row.key}", class: "info-row",
                        span { class: "info-row__label", style: "color: {row.token};",
                            "{row.label}"
                            if let Some(magnitude) = &row.magnitude {
                                span { class: "info-row__mag", "{magnitude}" }
                            }
                            if let Some(duration) = &row.duration {
                                span { class: "info-row__duration", "{duration}" }
                            }
                        }
                        // `enhanced` and `enhanced_final` are set together by `effect_row` —
                        // one `enhanceable.then()` each off the same flag — so the row is
                        // wholly tiered or wholly fixed, and this reads the pair off the
                        // first. A future shape where only one resolves would need its own
                        // arm rather than falling into the fixed one, which is why the match
                        // is on the tuple.
                        match (&row.enhanced, &row.enhanced_final) {
                            (Some(value), Some(total)) => rsx! {
                                span { class: "info-row__base", "{row.base}" }
                                span { class: if row.enhanced_changed { "info-row__tier is-buffed" } else { "info-row__tier" }, "{value}" }
                                span { class: if row.final_changed { "info-row__total is-global" } else { "info-row__total" }, "{total}" }
                            },
                            // The leader spans the columns this row has no separate answer
                            // for, and the figure lands in Total — so the column a reader
                            // scans for "what do I have" is answered on every row in the
                            // block, which is what two em dashes cost it. `title` carries the
                            // reason for anyone who wonders why the run is empty; the game's
                            // own words for it are "Ignores Buffs and Enhancements".
                            _ => rsx! {
                                span { class: "info-row__fixed", title: "Slotting cannot move this",
                                    span { class: "leader" }
                                    span { class: "info-row__total", "{row.base}" }
                                }
                            },
                        }
                    }
                }
            }
            }
        }
    }
}

/// Perma tracking for a click power whose effect outlasts — or doesn't — its own recharge.
/// Every value is [`coh_math::perma`]'s; the bar is the engine's `perma_percent`.
///
/// `track` offers the pin to the pinned-powers strip (beta `InfoPanel`'s Track button); the
/// `internal_name` it keys on is `None` only for a view that could not be resolved, which
/// has no perma row to render in the first place.
#[component]
fn PermaTracker(
    perma: PermaInfo,
    #[props(default)] track: bool,
    #[props(default)] internal_name: Option<String>,
    /// The section's persisted fold. The Track button stays on the head row when folded:
    /// deciding to follow a power is not something the fold should hide behind.
    #[props(default = None)]
    fold: Option<crate::info_fold_store::InfoFold>,
    /// The block's pin, when the surface draws pin controls (info-panel-revamp-10).
    #[props(default = None)]
    pin: Option<crate::info_pin_store::Pin>,
) -> Element {
    let folded = fold.as_ref().is_some_and(|f| f.folded());
    let recharge_in_hand = (perma.total_recharge * 100.0).round();
    let recharge_needed = (perma.recharge_needed * 100.0).round();
    let gap = match perma.is_perma {
        true => "None".to_string(),
        false => format!("{:.1}s", perma.effective_recharge - perma.duration),
    };
    // The recast row states what an early re-fire buys: nothing extra (the running copy
    // just restarts its clock) or a second stacked copy for the overlap. Absent when the
    // atoms don't state a single answer — no row rather than a guess.
    let recast = perma.recast.map(|behavior| match behavior {
        coh_math::perma::RecastBehavior::Refreshes => "Refreshes (recasting early never overlaps)",
        coh_math::perma::RecastBehavior::Stacks => "Stacks (recasting early overlaps copies)",
    });
    rsx! {
        div { class: "info-block",
            div { class: "perma-track-head",
                div { class: "info-block__title",
                    InfoHeading { title: "Perma tracker", fold }
                    if let Some(pin) = pin {
                        PinButton { pin }
                    }
                }
                if track {
                    if let Some(internal_name) = internal_name {
                        PermaTrackButton { internal_name }
                    }
                }
            }
            if !folded {
                div { class: "perma-bar",
                    div {
                        class: "perma-bar__fill",
                        style: "width: {perma.perma_percent}%;",
                    }
                }
                div { class: "perma-state",
                    if perma.is_perma {
                        span { class: "is-perma", "Permanent" }
                    } else {
                        span { "{perma.perma_percent:.1}% of the way" }
                    }
                }
                dl { class: "info-pairs",
                    dt { "+Recharge" }
                    dd { "{recharge_in_hand:.0}% of {recharge_needed:.0}%" }
                    dt { "Effective recharge" }
                    dd { "{perma.effective_recharge:.1}s" }
                    dt { "Base / duration" }
                    dd { "{perma.base_recharge:.1}s / {perma.duration:.1}s" }
                    dt { "Gap" }
                    dd { class: if perma.is_perma { "is-buffed" } else { "is-short" }, "{gap}" }
                    if let Some(recast) = recast {
                        dt { "Recast" }
                        dd { "{recast}" }
                    }
                }
            }
        }
    }
}

#[component]
pub fn Info(
    database: Db,
    selection: Signal<Selection>,
    /// Show `selection` and only it: the phone's details sheet, which names one power and must
    /// neither follow nor touch the desktop pin. No lock control is drawn.
    #[props(default)]
    fixed: bool,
) -> Element {
    let session = use_context::<BuildSession>();
    let totals = use_context::<BuildTotals>().0;
    // What the panel shows: the locked power while there is one, and the hovered one otherwise
    // (beta `infoPanel.locked ? lockedContent : content`). Everything below reads `shown`, never
    // `selection` directly, so a lock holds the whole panel — view, adjusters and procs alike.
    let lock = use_context::<crate::shell::InfoLock>().0;
    let shown: Memo<Selection> = use_memo(move || {
        if fixed {
            selection()
        } else {
            lock().or(selection())
        }
    });
    // Derived once per (database, build, totals, selection) change — resolving a view runs the
    // engine's projection, and for a power the build does not hold that means a whole
    // `recalculate_projecting` pass, so it belongs in a memo rather than in render.
    let selected_view: Memo<Option<Result<PowerView, String>>> =
        use_memo(use_reactive!(|database| {
            let build = session.build.read();
            let totals = totals.read();
            resolve_selected_view(&database, &build, &totals, &shown())
        }));

    // Owner ruling: a summon power keeps its card and adds its pets' damage readout below it,
    // as a damage section — not in place of the card.
    let henchman_power: Memo<Option<Power>> = use_memo(use_reactive!(|database| {
        let selected = shown()?;
        let build = session.build.read();
        let power = resolve_power_def(&database, &selected.powerset_id, &selected.power)?;
        (!coh_math::henchmen::power_roster(&database, power, build.level).is_empty())
            .then(|| power.clone())
    }));

    // What the selected power lets this build adjust. Read off the power AS AUTHORED, not off
    // the effective one: a conditional's contribution is measured against the base effects it
    // merges into, and the effective power has already merged the active ones in. The two are
    // the same list either way — no `modeVariants`, `quickSnipe` or `formVariants` record on any
    // fork carries `conditionalEffects` of its own, which `adjuster_corpus` pins.
    let adjusters: Memo<PowerAdjusters> = use_memo(use_reactive!(|database| {
        let Some(selected) = shown() else {
            return PowerAdjusters::default();
        };
        let build = session.build.read();
        let Some(power) = resolve_power_def(&database, &selected.powerset_id, &selected.power)
        else {
            return PowerAdjusters::default();
        };
        let internal_name = power.ident().to_string();
        // The buff-pet opt-in folds into the totals, and the fold walks the build's own
        // selections — so it is offered only where it can move something. Matched on the whole
        // address, not the name: the key this control writes names a set, so a same-named pick
        // in a DIFFERENT set would offer a switch whose key the fold never reads.
        let held = build.all_selected().any(|held| {
            held.powerset == selected.powerset_id && held.internal_name == internal_name
        });
        let buff_pet_toggle = held.then(|| {
            let key =
                coh_math::buff_pets::buff_pet_toggle_key(&selected.powerset_id, &internal_name);
            let active = build.combat.power_state.get(&key).copied().unwrap_or(false);
            (key, active)
        });
        // Only a held pick has somewhere to keep the count. Matched on the whole address for
        // the same reason as the buff-pet switch above.
        let targets_hit = coh_math::stacking::stacking_slider(power).and_then(|slider| {
            let pick = build.all_selected().find(|held| {
                held.powerset == selected.powerset_id && held.internal_name == internal_name
            })?;
            Some(crate::panels::adjusters::TargetsHit {
                powerset: pick.powerset.clone(),
                internal_name: pick.internal_name.clone(),
                slider,
                value: pick.targets_hit,
            })
        });
        // The same held-pick rule as the count: the choice is stored on the pick. The bands come
        // off the projection, which offers them only where a pick would settle something.
        let distance = totals
            .read()
            .power_projection
            .iter()
            .find(|projection| {
                projection.power_set == selected.powerset_id
                    && projection.power_internal_name == internal_name
            })
            .map(|projection| projection.distance_bands.clone())
            .filter(|bands| !bands.is_empty())
            .and_then(|bands| {
                let pick = build.all_selected().find(|held| {
                    held.powerset == selected.powerset_id && held.internal_name == internal_name
                })?;
                Some(crate::panels::adjusters::TargetDistance {
                    powerset: pick.powerset.clone(),
                    internal_name: pick.internal_name.clone(),
                    bands,
                    value: pick.target_distance,
                })
            });
        PowerAdjusters {
            targets_hit,
            distance,
            conditionals: coh_math::adjusters::power_adjusters(
                power,
                &build,
                coh_data::caster_class_name(&build, &database),
            ),
            buff_pets: match buff_pet_toggle.is_some() {
                true => coh_math::buff_pets::buff_pet_sources(power, &database, &build),
                false => Vec::new(),
            },
            buff_pet_toggle,
        }
    }));

    // The proc pieces slotted in the selected power, paired with what the LAST recalculate
    // measured each one contributing — so a row reports the arithmetic that ran rather than a
    // second description of it.
    let slotted_procs: Memo<Vec<SlottedProcRow>> = use_memo(use_reactive!(|database| {
        let Some(selected) = shown() else {
            return Vec::new();
        };
        slotted_proc_rows(&database, &session.build.read(), &totals.read(), &selected)
    }));

    rsx! {
        div { class: "info",
            // The lock control, top right (beta `InfoPanel`'s padlock). Locked, it is a button that
            // unlocks. Unlocked, it is a quiet mark that says how to lock, because right-click is
            // not something anyone discovers on their own.
            if fixed {
            } else if lock().is_some() {
                button {
                    class: "info-lock info-lock--on",
                    "aria-label": "Unlock info panel",
                    title: "Locked — this panel won’t change as you hover. Click (or press L) to unlock and go back to following the pointer.",
                    onclick: move |_| {
                        let mut lock = lock;
                        lock.set(None);
                    },
                    LockMark { closed: true }
                    span { "Locked" }
                }
            } else if shown().is_some() {
                span {
                    class: "info-lock",
                    "aria-label": "Info panel follows the pointer",
                    title: "Following the pointer — the panel shows whatever power you hover. Right-click a power, or press L, to lock it here.",
                    LockMark { closed: false }
                }
            }
            match selected_view() {
                Some(Ok(view)) => rsx! {
                    PowerViewCard {
                        view,
                        adjusters: adjusters(),
                        slotted_procs: slotted_procs(),
                        perma_track: true,
                        rank_options: crate::panels::combat::target_options(&database),
                        henchmen: henchman_power().map(|power| (database.clone(), power)),
                        pin_controls: true,
                    }
                },
                Some(Err(power)) => rsx! {
                    div { class: "info-power",
                        p { class: "faint", "“{power}” isn’t in the {database.manifest.dataset} dataset." }
                    }
                },
                // Nothing pointed at. The panel names what fills it rather than sitting blank,
                // since hovering a card is not a discoverable act on its own.
                None => rsx! {
                    div { class: "empty-state",
                        "Point at a power to read it here."
                        div { class: "hint", "Its stats, effects and slotting all resolve against this build." }
                    }
                },
            }
        }
    }
}

/// The padlock the lock control draws: shut while locked, open while following the pointer.
/// Drawn rather than an emoji, so it takes the control's colour like every other mark.
#[component]
fn LockMark(closed: bool) -> Element {
    rsx! {
        svg {
            class: "info-lock__mark",
            view_box: "0 0 16 16",
            width: "12",
            height: "12",
            "aria-hidden": "true",
            fill: "none",
            stroke: "currentColor",
            stroke_width: "1.6",
            stroke_linecap: "round",
            rect { x: "3", y: "7", width: "10", height: "7", rx: "1.5" }
            if closed {
                path { d: "M5.5 7V5a2.5 2.5 0 0 1 5 0v2" }
            } else {
                path { d: "M5.5 7V5a2.5 2.5 0 0 1 4.9-.7" }
            }
        }
    }
}
