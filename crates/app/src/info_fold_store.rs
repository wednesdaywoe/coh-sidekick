//! Which sections of the Info card are open and which are folded, kept across reloads on the
//! same `localStorage` channel as [`crate::inherent_fold_store`].
//!
//! **A preference, not build state** — as [`crate::inherent_fold_store`] argues for the
//! inherent panels: folding is a statement about the reader, not the power or the build. On
//! [`coh_data::CharacterState`] one reader's folds would travel to every other reader of a
//! shared build.
//!
//! **One preference overall, not one per power**: the sections repeat across every power —
//! the question "do I read mez tables?" has one answer, and folding per power would spend
//! memory re-asking it for every card.
//!
//! **Seeded with the authored defaults.** A section the store says nothing about keeps
//! [`default_folded`]'s answer, so a fresh profile opens on the damage-first card the sprawl
//! work asked for, and the first fold or expand writes the memory.
//!
//! **Keys are the card's block ids, shared with the pin store** (info-panel-revamp-9). The
//! card's faces were restructured around a named block registry, so a fold is keyed by the
//! block it folds: the fixed blocks take `info_pin_store::block`'s constants (one unit, two
//! memories — the pin store asks "is this on the first face", this store asks "is its body
//! open"), and the derived keys slugify headings this crate authors
//! ([`block::execution`], [`block::grid`]) — a renamed heading silently resets that
//! section's memory, the reason the fixed keys are fixed. The re-key drops whatever the old
//! `info:` / `details:` keys remembered, by design: the two faces it named no longer exist.

use dioxus::prelude::*;

use crate::info_pin_store::block;

const KEY_INFO_FOLDS: &str = "sk-info-folds";

/// The stable id of every foldable section of the Info card.
///
/// Block keys are the pin store's own — a block and its pin are the same unit, so a heading
/// rename resets both memories together rather than splitting them. Callers name them at
/// [`crate::info_pin_store::block`]; this module keeps only the keys that are NOT blocks.
/// Sections outside the card pane take `card:`: the description, Accepts and adjusters are
/// true on every face, so a block key would falsely claim they are one.
pub mod section {
    /// The authored prose at the foot of the card, on every face — with the `shortHelp`
    /// fallback folded in beside it, because a power with no authored description occupies
    /// the same slot and a section that folds but leaves its fallback standing would lie
    /// exactly for those powers (decided 2026-11-24).
    pub const DESCRIPTION: &str = "card:description";
    /// The adjuster inputs above the tab strip. Folding hides the controls, never their
    /// effect on the numbers the faces show.
    pub const ADJUSTERS: &str = "card:adjusters";
    /// Which enhancement sets this power takes. True on both faces, so it rides outside the pane.
    pub const ACCEPTS: &str = "card:accepts";

    /// The Reach block's shape subsection (info-panel-revamp-6, owner review 2026-12-13): the
    /// diagram opens with the block it lives in, because the owner wants it open while they
    /// toggle — Reach itself starts folded, so a fresh card pays nothing for it. Namespaced
    /// under the block it is a sub-fold of, since it is one, not a unit of its own.
    pub const SHAPE: &str = "block:execution:reach:shape";

    /// The Incarnate panel's stage scrubs — the Destiny time and the Hybrid's foe count —
    /// under the `incarnate:` namespace: they belong to neither the card nor a face, and each
    /// can sit on two surfaces at once, so the state is one answer for both.
    pub const INCARNATE_DESTINY_TIME: &str = "incarnate:destiny-time";
    pub const INCARNATE_HYBRID_FOES: &str = "incarnate:hybrid-foes";
}

/// The sections a card shows before the reader has touched a fold: the number the power is
/// picked for, what it does, and what it costs. Everything a veteran reads from memory starts
/// folded (owner, 2026-11-24: most players "are mostly just interested in seeing the damage
/// meter"); the rest is one click away, and the click sticks.
///
/// The Incarnate stages are the exception (owner, 2026-12-03): they answer "where do I check
/// my Destiny across its stages" and open on a fresh profile. `Cost and timing` is spelled
/// here rather than derived; a test pins it so a slug move cannot silently drop a section.
const OPEN_BY_DEFAULT: &[&str] = &[
    block::DAMAGE,
    block::EFFECTS,
    "block:execution:cost-and-timing",
    // The Reach block's shape subsection: it opens with the block it lives in, and Reach
    // itself starts folded — a fresh card pays nothing for it (owner review 2026-12-13: the
    // diagram is meant to stay open while the reader toggles).
    section::SHAPE,
    section::INCARNATE_DESTINY_TIME,
    section::INCARNATE_HYBRID_FOES,
];

/// Whether a section is folded when nothing is stored.
pub fn default_folded(id: &str) -> bool {
    !OPEN_BY_DEFAULT.contains(&id)
}

/// The fold state, provided once at the shell root. `true` = folded. A section missing from
/// the map is on its authored default.
#[derive(Clone, Copy)]
pub struct InfoFolds(pub Signal<std::collections::BTreeMap<String, bool>>);

/// The fold for one section: the stored answer when there is one, the default when not.
pub fn folded(folds: &std::collections::BTreeMap<String, bool>, id: &str) -> bool {
    folds.get(id).copied().unwrap_or_else(|| default_folded(id))
}

/// One section's fold, read and written through the shared persisted map.
///
/// Unlike [`crate::inherent_fold_store::InherentFold`] this is not `Copy` — the id is a
/// `String`, not a variant — which is why it travels behind an `Option` by reference like
/// that one does. `PartialEq` because the component memoizes props with it.
#[derive(Clone, PartialEq)]
pub struct InfoFold {
    folds: Signal<std::collections::BTreeMap<String, bool>>,
    id: String,
}

impl InfoFold {
    pub fn new(folds: Signal<std::collections::BTreeMap<String, bool>>, id: String) -> Self {
        Self { folds, id }
    }

    /// Whether the section's body is folded right now.
    pub fn folded(&self) -> bool {
        folded(&self.folds.read(), &self.id)
    }

    /// Fold the body, or open it, whichever it is not. The write lands in the map;
    /// persisting it is the shell's effect, like every other preference.
    pub fn toggle(mut self) {
        let next = !self.folded();
        self.folds.write().insert(self.id.clone(), next);
    }
}

/// Persist the map (fire-and-forget, like [`crate::inherent_fold_store::persist`]).
///
/// Written as one JSON object keyed by the section ids. Anything unreadable on the way back
/// in is treated as nothing stored — a corrupt key must not fold sections the user left open.
///
/// An empty map stores nothing: the map only ever grows, so empty means no section was
/// touched yet, and the start-up restore would otherwise write the defaults to storage on
/// every fresh profile. A key the app never wrote is worth more than a key saying `{}`, one
/// stale answer away from overriding a future one.
pub fn persist(folds: &std::collections::BTreeMap<String, bool>) {
    if folds.is_empty() {
        return;
    }
    let Ok(json) = serde_json::to_string(folds) else {
        return;
    };
    let js =
        format!("try {{ localStorage.setItem({KEY_INFO_FOLDS:?}, {json:?}); }} catch (_) {{}}");
    crate::storage::commit(js);
}

/// The persisted map; `None` (missing, or anything we didn't write) keeps the defaults.
pub async fn load() -> Option<std::collections::BTreeMap<String, bool>> {
    let js = format!(
        "try {{ return localStorage.getItem({KEY_INFO_FOLDS:?}); }} catch (_) {{ return null; }}"
    );
    let value = document::eval(&js).await.ok()?;
    let text = value.as_str()?;
    serde_json::from_str(text).ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The damage-first card: Damage, Effects and Cost and timing open, the Reach block's
    /// shape subsection opens with it (Reach itself starts folded, so the fresh card hides
    /// both), everything else — tiers, the grid, ED, bonuses, procs, perma — folded. If this
    /// drifts, a fresh profile changes shape with no store behind it.
    #[test]
    fn damage_effects_cost_and_the_reach_shape_open_the_card() {
        let all = [
            block::DAMAGE,
            block::EFFECTS,
            "block:execution:cost-and-timing",
            section::SHAPE,
            "block:execution:reach",
            "block:execution:other",
            block::PROCS,
            block::PERMA,
            section::DESCRIPTION,
            section::ADJUSTERS,
            block::TIERS,
            &block::grid("Mez"),
            &block::grid("Buffs"),
            &block::grid("Debuffs"),
            &block::grid("Damage"),
            &block::grid("Special"),
            block::ED,
            block::BONUSES,
            section::ACCEPTS,
        ];
        let open: Vec<_> = all.into_iter().filter(|id| !default_folded(id)).collect();
        assert_eq!(
            open,
            vec![
                block::DAMAGE,
                block::EFFECTS,
                "block:execution:cost-and-timing",
                section::SHAPE
            ]
        );
    }

    /// Every block beyond the leading open set ships folded — the tier table, the grid
    /// sections, the ED breakdown (Gor Coron's density caveat is why it never opens on a
    /// fresh card), the bonuses fallback, procs and perma. New foldable blocks must join
    /// this list folded, one click away, not open.
    #[test]
    fn every_block_beyond_the_leading_set_starts_folded() {
        for id in [
            block::TIERS,
            block::ED,
            block::BONUSES,
            block::PROCS,
            block::PERMA,
            "block:execution:reach",
            "block:execution:other",
            &block::grid("Mez"),
            &block::grid("Buffs"),
            &block::grid("Debuffs"),
            &block::grid("Damage"),
            &block::grid("Special"),
        ] {
            assert!(default_folded(id), "{id} must start folded");
        }
    }

    /// The Incarnate panel's stage rows open on a fresh profile — they answer "where do I
    /// check my Destiny across its stages", so folding them away by default would hide the
    /// thing they exist to show.
    #[test]
    fn the_incarnate_stage_rows_default_open() {
        for id in [
            section::INCARNATE_DESTINY_TIME,
            section::INCARNATE_HYBRID_FOES,
        ] {
            assert!(!default_folded(id), "{id} must open on a fresh profile");
        }
    }

    /// The description, the adjusters and Accepts ride OUTSIDE the card pane — the prose is
    /// true on both faces, the inputs resolve the numbers on every face, the slotting list
    /// answers on either — so their keys carry the `card:` namespace, no block's, and all
    /// three start folded: the fresh card stays damage-first (owner, 2026-11-24).
    #[test]
    fn the_card_sections_are_outside_the_pane_and_folded() {
        for id in [section::DESCRIPTION, section::ADJUSTERS, section::ACCEPTS] {
            assert!(id.starts_with("card:"), "{id} must not claim a block");
            assert!(default_folded(id), "{id} must start folded");
        }
    }

    /// The default list's one derived-looking key IS the derived key for the heading the
    /// card draws. A rename of `Cost and timing` that moves the slug must red here,
    /// not quietly fold a section the fresh card promised to show.
    #[test]
    fn the_cost_and_timing_key_matches_its_derived_key() {
        assert_eq!(
            block::execution("Cost and timing"),
            "block:execution:cost-and-timing",
            "the open-by-default key and the slug must agree"
        );
    }

    /// A stored answer wins over the default, and a section the store says nothing about
    /// keeps the default — the shape of a map written by toggles alone.
    #[test]
    fn stored_fold_wins_and_missing_section_keeps_the_default() {
        let mut folds = std::collections::BTreeMap::new();
        folds.insert(block::DAMAGE.to_string(), true);
        folds.insert(section::ACCEPTS.to_string(), false);
        assert!(folded(&folds, block::DAMAGE));
        assert!(!folded(&folds, section::ACCEPTS));
        assert!(!folded(&folds, block::EFFECTS));
        assert!(folded(&folds, block::PERMA));
    }

    /// The map round-trips through the JSON it is stored as — the contract [`load`] reads
    /// back.
    #[test]
    fn the_map_round_trips_through_its_stored_json() {
        let mut folds = std::collections::BTreeMap::new();
        folds.insert(block::PERMA.to_string(), false);
        folds.insert(block::grid("Mez"), true);
        let json = serde_json::to_string(&folds).expect("a map of string keys");
        let back: std::collections::BTreeMap<String, bool> =
            serde_json::from_str(&json).expect("the stored shape");
        assert_eq!(back, folds);
        assert!(
            json.contains("\"block:grid:mez\":true"),
            "derived keys must survive: {json}"
        );
    }

    /// The damage hero and the tier table are different keys — folding one says nothing
    /// about the other, and neither is the grid's own "Damage" section.
    #[test]
    fn the_damage_blocks_are_separate_keys() {
        assert_ne!(block::DAMAGE, block::TIERS);
        assert_ne!(block::DAMAGE, block::grid("Damage"));
        assert_ne!(block::TIERS, block::grid("Damage"));
    }
}
