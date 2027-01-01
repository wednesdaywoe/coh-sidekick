//! Notes the app adds under a power's description when the game's description
//! does not match up with the effects a power has. This is written as a note after
//! the description and never inside it. The description is faithful to the game
//! and is not open to corrections.
//!
//! A note fires only while the claim it annotates is still in the text — the trigger is the
//! claim itself — so a future text that drops the claim drops the note with it.

/// (internal name, the claim the note annotates, the note itself).
const NOTES: [(&str, &str, &str); 1] = [(
    "Power_Boost",
    "Knockback",
    "Note: the game's description lists Knockback among the boosted effects, but this power's \
     effects have no Knockback enhancement.",
)];

/// The note for an annotated power whose description still carries the claim, `None` for every
/// other power and for an annotated power whose text no longer claims what the note corrects.
pub(crate) fn note_for(internal_name: Option<&str>, description: &str) -> Option<&'static str> {
    NOTES
        .iter()
        .find(|(name, claim, _)| Some(*name) == internal_name && description.contains(claim))
        .map(|(_, _, note)| *note)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::PathBuf;

    /// The gate: an annotated name with the claim in the text, and nothing else.
    #[test]
    fn a_note_fires_only_where_the_text_still_claims() {
        let claimed = "…Disorients, Holds, Immobilizes, Knockbacks and more, are all improved.";
        assert!(note_for(Some("Power_Boost"), claimed).is_some());
        assert!(
            note_for(
                Some("Power_Boost"),
                "Disorients, Holds, Immobilizes and more."
            )
            .is_none(),
            "a text that dropped the claim kept the note"
        );
        assert!(note_for(Some("Dual_Wield"), claimed).is_none());
        assert!(note_for(None, claimed).is_none());
    }

    /// Over the committed contract: the blaster's Energy Manipulation Power Boost lists
    /// Knockback and fires; the dominator's Energy Assault Power Boost, whose text does not
    /// list it, stays quiet.
    #[test]
    fn the_contract_splits_the_two_power_boost_texts() {
        let path = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("../../contract/homecoming/bundle.json.gz");
        let bytes = std::fs::read(&path).unwrap_or_else(|e| panic!("read {path:?}: {e}"));
        let database = coh_data::PowerDatabase::from_gz_bytes(&bytes).expect("bundle loads");
        let description = |set: &str| {
            database
                .find_power(set, "Power_Boost")
                .and_then(|power| power.extra.get("description"))
                .and_then(|value| value.as_str())
                .unwrap_or_default()
                .to_string()
        };
        assert!(
            note_for(
                Some("Power_Boost"),
                &description("blaster/energy-manipulation")
            )
            .is_some(),
            "the blaster's text claims Knockback and drew no note"
        );
        assert!(
            note_for(
                Some("Power_Boost"),
                &description("dominator/energy-assault")
            )
            .is_none(),
            "the dominator's text lists no Knockback but grew a note"
        );
    }
}
