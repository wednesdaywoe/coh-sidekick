//! Geode switches your attacks off while you're encased: a hidden −999 Damage and Accuracy
//! strength on yourself. The game's info window never shows it, but the card read it as a
//! 99900% debuff and the totals as −99900% damage for the whole build.

use coh_data::{CharacterState, DatasetId, PowerDatabase, SelectedPower};
use std::path::PathBuf;

fn load(dataset: DatasetId) -> PowerDatabase {
    let path = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../../contract")
        .join(dataset.as_str())
        .join("bundle.json.gz");
    let bytes = std::fs::read(&path).unwrap_or_else(|e| panic!("read {path:?}: {e}"));
    PowerDatabase::from_gz_bytes(&bytes).unwrap_or_else(|e| panic!("load {dataset:?}: {e}"))
}

/// A level-50 build holding one power, switched on: its total damage bonus and card labels.
fn toggled_on(
    db: &PowerDatabase,
    dataset: DatasetId,
    archetype: &str,
    set: &str,
    power: &str,
) -> (f64, Vec<String>) {
    let mut state = CharacterState::empty(dataset);
    state.level = 50;
    state.archetype.id = Some(archetype.into());
    let mut pick = SelectedPower::picked(power, set, 35);
    pick.is_active = true;
    if set.contains("/primary/") || archetype == "tanker" {
        state.primary.id = Some(set.into());
        state.primary.powers = vec![pick];
    } else {
        state.secondary.id = Some(set.into());
        state.secondary.powers = vec![pick];
    }
    let totals = coh_math::recalculate(&state, db);
    let labels = totals
        .power_projection
        .iter()
        .find(|p| p.power_internal_name == power)
        .unwrap_or_else(|| panic!("{dataset:?}: {power} projected"))
        .granted_magnitudes
        .iter()
        .map(|row| row.label.clone())
        .collect();
    (totals.bonuses.damage, labels)
}

#[test]
fn geode_does_not_debuff_the_build() {
    // dataset-absent: rebirth, thunderspy — neither has Geode.
    for dataset in [DatasetId::Homecoming, DatasetId::Brainstorm] {
        let db = load(dataset);
        for archetype in ["scrapper", "sentinel", "stalker"] {
            let set = format!("{archetype}/stone-armor");
            let (damage, labels) = toggled_on(&db, dataset, archetype, &set, "Geode");
            assert_eq!(damage, 0.0, "{dataset:?} {archetype}: {labels:?}");
            for hidden in ["-Damage", "-Accuracy"] {
                assert!(
                    !labels.iter().any(|l| l == hidden),
                    "{dataset:?} {archetype}: card shows {hidden}: {labels:?}"
                );
            }
            // Its real effects stay.
            assert!(labels.iter().any(|l| l == "+Regen"), "{labels:?}");
            assert!(labels.iter().any(|l| l == "Intangible"), "{labels:?}");
        }
    }
}

/// The filter is the game's hidden flag, not the shape: Granite Armor's −30% damage is shown in
/// game and still counts.
#[test]
fn granite_armor_still_costs_damage() {
    let db = load(DatasetId::Homecoming);
    let (damage, labels) = toggled_on(
        &db,
        DatasetId::Homecoming,
        "tanker",
        "tanker/stone-armor",
        "Granite_Armor",
    );
    assert!(damage < -1.0, "Granite's crash counts: {damage} {labels:?}");
    assert!(labels.iter().any(|l| l == "-Damage"), "{labels:?}");
}
