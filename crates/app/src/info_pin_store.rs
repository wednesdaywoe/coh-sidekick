//! Which blocks of the power card show on the first face, kept across reloads on the same
//! `localStorage` channel as [`crate::info_fold_store`].
//!
//! **A preference, not build state** — as the fold store argues: which blocks a reader wants
//! on the leading face is a statement about the reader, not the power or the build.
//!
//! **One preference overall, not one per power**: the blocks repeat across every power, so
//! "do I read the tier table on my first face?" has one answer.
//!
//! **A separate preference from folds.** A pinned block can be folded and a folded block can
//! be unpinned; the two stores never read each other.
//!
//! **Seeded with the authored defaults.** A block the store says nothing about keeps
//! [`default_pinned`]'s answer — the set the Info face showed before pinning existed (damage,
//! effects headline, every execution group, ED, procs, perma) — so a fresh profile's first
//! face reads exactly as it did, and the first pin or unpin writes the memory.
//!
//! **Pin units are headings.** One unit per block heading on the card: the fixed ones are
//! authored constants in [`block`]; the effect-grid sections and the execution groups take the
//! fold store's slug of their authored heading (`block:grid:mez`, `block:execution:reach`), so
//! a renamed heading silently resets that unit's pin memory — the same trade the fold store
//! makes, for the same reason.

use dioxus::prelude::*;

const KEY_INFO_PINS: &str = "sk-info-pins";

/// The stable id of every pin unit of the power card.
pub mod block {
    /// The damage hero block; a summon's henchmen roster rides it (one unit, the pets are the
    /// power's damage).
    pub const DAMAGE: &str = "block:damage";
    /// The tier-by-tier damage table.
    pub const TIERS: &str = "block:tiers";
    /// The headline effects block.
    pub const EFFECTS: &str = "block:effects";
    /// The merged ED breakdown block (info-panel-revamp-9).
    pub const ED: &str = "block:ed";
    /// The after-ED enhancement-bonus fallback list.
    pub const BONUSES: &str = "block:bonuses";
    /// The slotted procs block.
    pub const PROCS: &str = "block:procs";
    /// The perma tracker.
    pub const PERMA: &str = "block:perma";

    /// One of the full effect grid's sections, keyed by its authored heading (`Mez`, `Buffs`,
    /// `Debuffs`, `Damage`, `Special`).
    pub fn grid(title: &str) -> String {
        namespaced("grid", title)
    }

    /// One of the execution groups (`Cost and timing`, `Reach`, `Other`).
    pub fn execution(title: &str) -> String {
        namespaced("execution", title)
    }

    fn namespaced(kind: &str, title: &str) -> String {
        format!("block:{kind}:{}", title.to_lowercase().replace(' ', "-"))
    }
}

/// The blocks pinned on a fresh profile: what the Info face showed before pinning existed
/// (decided 2026-12-13, owner: preselect a default set). Every execution group is in by the
/// prefix rule — the face showed all of them — and the grid sections, the tier table and the
/// bonuses fallback were Details-only, so they start unpinned.
const DEFAULT_PINNED: &[&str] = &[
    block::DAMAGE,
    block::EFFECTS,
    block::ED,
    block::PROCS,
    block::PERMA,
];

/// Whether a block is pinned when nothing is stored.
pub fn default_pinned(id: &str) -> bool {
    DEFAULT_PINNED.contains(&id) || id.starts_with("block:execution:")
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

    /// The fresh-profile first face is the pre-pin Info face: damage (henchmen riding), the
    /// effects headline, every execution group, ED, procs and perma open — and the three
    /// Details-only units (the tier table, the grid sections, the bonuses fallback) not. If
    /// this drifts, a fresh profile's first face changes shape with no store behind it.
    #[test]
    fn the_default_set_is_the_pre_pin_info_face() {
        for id in [
            block::DAMAGE,
            block::EFFECTS,
            block::ED,
            block::PROCS,
            block::PERMA,
            &block::execution("Cost and timing"),
            &block::execution("Reach"),
            &block::execution("Other"),
        ] {
            assert!(default_pinned(id), "{id} must pin on a fresh profile");
        }
        for id in [
            block::TIERS,
            block::BONUSES,
            &block::grid("Mez"),
            &block::grid("Buffs"),
            &block::grid("Debuffs"),
            &block::grid("Damage"),
            &block::grid("Special"),
        ] {
            assert!(!default_pinned(id), "{id} must start unpinned");
        }
    }

    /// A stored answer wins over the default, and a block the store says nothing about keeps
    /// the default — the shape of a map written by toggles alone.
    #[test]
    fn stored_pin_wins_and_missing_block_keeps_the_default() {
        let mut pins = std::collections::BTreeMap::new();
        pins.insert(block::DAMAGE.to_string(), false);
        pins.insert(block::TIERS.to_string(), true);
        pins.insert(block::execution("Reach").to_string(), false);
        assert!(!pinned(&pins, block::DAMAGE));
        assert!(pinned(&pins, block::TIERS));
        assert!(
            !pinned(&pins, &block::execution("Reach")),
            "the unpin of a default-pinned group must win over the prefix rule"
        );
        assert!(pinned(&pins, &block::execution("Other")));
        assert!(pinned(&pins, block::EFFECTS));
    }

    /// The map round-trips through the JSON it is stored as — the contract [`load`] reads
    /// back — derived ids and all.
    #[test]
    fn the_map_round_trips_through_its_stored_json() {
        let mut pins = std::collections::BTreeMap::new();
        pins.insert(block::PERMA.to_string(), false);
        pins.insert(block::grid("Mez").to_string(), true);
        let json = serde_json::to_string(&pins).expect("a map of string keys");
        let back: std::collections::BTreeMap<String, bool> =
            serde_json::from_str(&json).expect("the stored shape");
        assert_eq!(back, pins);
        assert!(
            json.contains("\"block:grid:mez\":true"),
            "derived ids must survive: {json}"
        );
    }
}
