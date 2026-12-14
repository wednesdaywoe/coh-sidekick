//! Which foldable sections are open and which are folded, kept across reloads on the same
//! `localStorage` channel as [`crate::inherent_fold_store`].
//!
//! Only the Incarnate panel's stage scrubs fold today. The power card stopped folding on
//! 2026-12-14 (owner): a card section is on or off, and [`crate::info_pin_store`] says which.
//! The `sk-info-folds` key keeps its name, so any old card keys still stored are inert.
//!
//! **A preference, not build state**: folding is a statement about the reader, not the build.
//! **Seeded with the authored defaults**: a section the store says nothing about keeps
//! [`default_folded`]'s answer, and the first fold or expand writes the memory.

use dioxus::prelude::*;

const KEY_INFO_FOLDS: &str = "sk-info-folds";

/// The stable id of every foldable section.
pub mod section {
    /// The Incarnate panel's stage scrubs — the Destiny time and the Hybrid's foe count —
    /// under the `incarnate:` namespace: each can sit on two surfaces at once, so the state is
    /// one answer for both.
    pub const INCARNATE_DESTINY_TIME: &str = "incarnate:destiny-time";
    pub const INCARNATE_HYBRID_FOES: &str = "incarnate:hybrid-foes";
}

/// The sections that start open. The Incarnate stages open on a fresh profile (owner,
/// 2026-12-03): they answer "where do I check my Destiny across its stages".
const OPEN_BY_DEFAULT: &[&str] = &[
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

    /// The Incarnate panel's stage rows open on a fresh profile — folding them away by
    /// default would hide the thing they exist to show.
    #[test]
    fn the_incarnate_stage_rows_default_open() {
        for id in [
            section::INCARNATE_DESTINY_TIME,
            section::INCARNATE_HYBRID_FOES,
        ] {
            assert!(!default_folded(id), "{id} must open on a fresh profile");
        }
        assert!(default_folded("incarnate:something-new"));
    }

    /// A stored answer wins over the default, and a section the store says nothing about
    /// keeps the default — the shape of a map written by toggles alone.
    #[test]
    fn stored_fold_wins_and_missing_section_keeps_the_default() {
        let mut folds = std::collections::BTreeMap::new();
        folds.insert(section::INCARNATE_DESTINY_TIME.to_string(), true);
        assert!(folded(&folds, section::INCARNATE_DESTINY_TIME));
        assert!(!folded(&folds, section::INCARNATE_HYBRID_FOES));
    }

    /// The map round-trips through the JSON it is stored as — the contract [`load`] reads
    /// back.
    #[test]
    fn the_map_round_trips_through_its_stored_json() {
        let mut folds = std::collections::BTreeMap::new();
        folds.insert(section::INCARNATE_HYBRID_FOES.to_string(), true);
        let json = serde_json::to_string(&folds).expect("a map of string keys");
        let back: std::collections::BTreeMap<String, bool> =
            serde_json::from_str(&json).expect("the stored shape");
        assert_eq!(back, folds);
    }
}
