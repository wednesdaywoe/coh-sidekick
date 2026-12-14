//! Which sections of the power card are on it, kept across reloads in `localStorage`.
//!
//! **The card's one hiding control** (owner, 2026-12-14). A section is on the card and open,
//! or off it and a grey pill at the foot; nothing on the card folds. The fold store used to
//! be a second answer to the same question, and two ways to hide a section was the clutter.
//!
//! **A preference, not build state**: which sections a reader wants is a statement about the
//! reader, not the power or the build. **One preference overall, not one per power**: the
//! sections repeat across every power, so "do I read the tier table?" has one answer.
//!
//! **Seeded with the authored defaults.** A section the store says nothing about keeps
//! [`default_pinned`]'s answer, and the first toggle writes the memory.
//!
//! **Ids are headings.** The fixed ones are constants in [`block`]; the execution groups slug
//! their authored heading (`block:execution:reach`), so a renamed heading resets that
//! section's memory. Ids a retired section left in a stored map (`block:tiers`, the old
//! `block:grid:*` effect groups) are simply never read.

use dioxus::prelude::*;

const KEY_INFO_PINS: &str = "sk-info-pins";

/// The stable id of every pin unit of the power card.
pub mod block {
    /// The damage hero block; a summon's henchmen roster rides it (one unit, the pets are the
    /// power's damage).
    pub const DAMAGE: &str = "block:damage";
    /// Every effect row the power has, grouped (info-panel-revamp-14).
    pub const EFFECTS: &str = "block:effects";
    /// The merged ED breakdown block (info-panel-revamp-9).
    pub const ED: &str = "block:ed";
    /// The after-ED enhancement-bonus fallback list.
    pub const BONUSES: &str = "block:bonuses";
    /// The slotted procs block.
    pub const PROCS: &str = "block:procs";
    /// The perma tracker.
    pub const PERMA: &str = "block:perma";
    /// Which enhancement sets the power takes.
    pub const ACCEPTS: &str = "block:accepts";
    /// The power's authored description, or its shortHelp where it has none.
    pub const DESCRIPTION: &str = "block:description";

    /// One of the execution groups (`Cost and timing`, `Reach`, `Other`).
    pub fn execution(title: &str) -> String {
        namespaced("execution", title)
    }

    fn namespaced(kind: &str, title: &str) -> String {
        format!("block:{kind}:{}", title.to_lowercase().replace(' ', "-"))
    }
}

/// The sections on a fresh profile's card: the number the power is picked for, what it does,
/// what it costs, and where it reaches. The first three are the sections the card used to show
/// OPEN before the fold went (owner, 2026-11-24: most players "are mostly just interested in
/// seeing the damage meter"); Reach joined them so the shape drawing is seen (owner,
/// 2026-12-14). Everything else is one pill away.
const DEFAULT_PINNED: &[&str] = &[
    block::DAMAGE,
    block::EFFECTS,
    "block:execution:cost-and-timing",
    "block:execution:reach",
];

/// Whether a section is on the card when nothing is stored.
pub fn default_pinned(id: &str) -> bool {
    DEFAULT_PINNED.contains(&id)
}

/// The pin state, provided once at the shell root. `true` = pinned. A block missing from the
/// map is on its authored default.
#[derive(Clone, Copy)]
pub struct InfoPins(pub Signal<std::collections::BTreeMap<String, bool>>);

/// Whether a block is pinned, reading the stored answer when there is one and the default
/// when not.
pub fn pinned(pins: &std::collections::BTreeMap<String, bool>, id: &str) -> bool {
    pins.get(id).copied().unwrap_or_else(|| default_pinned(id))
}

/// One block's pin, read and written through the shared persisted map — the pin store's answer
/// to [`crate::info_fold_store::InfoFold`], same shape and same reasoning.
#[derive(Clone, PartialEq)]
pub struct Pin {
    pins: Signal<std::collections::BTreeMap<String, bool>>,
    id: String,
}

impl Pin {
    pub fn new(pins: Signal<std::collections::BTreeMap<String, bool>>, id: String) -> Self {
        Self { pins, id }
    }

    /// Whether the block is pinned to the first face right now.
    pub fn pinned(&self) -> bool {
        pinned(&self.pins.read(), &self.id)
    }

    /// Pin the block, or unpin it, whichever it is not. The write lands in the map;
    /// persisting it is the shell's effect, like every other preference.
    pub fn toggle(mut self) {
        let next = !self.pinned();
        self.pins.write().insert(self.id.clone(), next);
    }
}

/// Persist the map (fire-and-forget, like the fold store's).
///
/// An empty map stores nothing: the map only ever grows by a toggle, so empty means no block
/// was touched yet, and the start-up restore would otherwise write the defaults to storage on
/// every fresh profile. A key the app never wrote is worth more than a key saying `{}`, one
/// stale answer away from overriding a future one.
pub fn persist(pins: &std::collections::BTreeMap<String, bool>) {
    if pins.is_empty() {
        return;
    }
    let Ok(json) = serde_json::to_string(pins) else {
        return;
    };
    let js = format!("try {{ localStorage.setItem({KEY_INFO_PINS:?}, {json:?}); }} catch (_) {{}}");
    crate::storage::commit(js);
}

/// The persisted map; `None` (missing, or anything we didn't write) keeps the defaults.
pub async fn load() -> Option<std::collections::BTreeMap<String, bool>> {
    let js = format!(
        "try {{ return localStorage.getItem({KEY_INFO_PINS:?}); }} catch (_) {{ return null; }}"
    );
    let value = document::eval(&js).await.ok()?;
    let text = value.as_str()?;
    serde_json::from_str(text).ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A fresh card shows Damage, Effects, Cost and timing and Reach, and nothing else. If this
    /// drifts, a fresh profile's card changes shape with no store behind it.
    #[test]
    fn a_fresh_card_shows_damage_effects_cost_and_reach() {
        for id in [
            block::DAMAGE,
            block::EFFECTS,
            &block::execution("Cost and timing"),
            &block::execution("Reach"),
        ] {
            assert!(default_pinned(id), "{id} must be on a fresh card");
        }
        for id in [
            block::BONUSES,
            block::ED,
            block::PROCS,
            block::PERMA,
            block::ACCEPTS,
            block::DESCRIPTION,
            &block::execution("Accuracy"),
            &block::execution("Other"),
        ] {
            assert!(!default_pinned(id), "{id} must start off the card");
        }
    }

    /// A stored answer wins over the default, and a block the store says nothing about keeps
    /// the default — the shape of a map written by toggles alone.
    #[test]
    fn stored_pin_wins_and_missing_block_keeps_the_default() {
        let mut pins = std::collections::BTreeMap::new();
        pins.insert(block::DAMAGE.to_string(), false);
        pins.insert(block::PERMA.to_string(), true);
        pins.insert(block::execution("Cost and timing").to_string(), false);
        assert!(!pinned(&pins, block::DAMAGE));
        assert!(pinned(&pins, block::PERMA));
        assert!(!pinned(&pins, &block::execution("Cost and timing")));
        assert!(!pinned(&pins, &block::execution("Other")));
        assert!(pinned(&pins, block::EFFECTS));
    }

    /// The map round-trips through the JSON it is stored as — the contract [`load`] reads
    /// back — derived ids and all.
    #[test]
    fn the_map_round_trips_through_its_stored_json() {
        let mut pins = std::collections::BTreeMap::new();
        pins.insert(block::PERMA.to_string(), false);
        pins.insert(block::execution("Reach").to_string(), true);
        let json = serde_json::to_string(&pins).expect("a map of string keys");
        let back: std::collections::BTreeMap<String, bool> =
            serde_json::from_str(&json).expect("the stored shape");
        assert_eq!(back, pins);
        assert!(
            json.contains("\"block:execution:reach\":true"),
            "derived ids must survive: {json}"
        );
    }
}
