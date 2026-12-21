//! Info adjusters follow the export's references to build-wide mechanics, not a named powerset.

use coh_data::{CharacterState, DatasetId, PowerDatabase, SelectedPower};
use std::path::PathBuf;

fn load() -> PowerDatabase {
    let path =
        PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../contract/homecoming/bundle.json.gz");
    let bytes = std::fs::read(&path).unwrap_or_else(|e| panic!("read {path:?}: {e}"));
    PowerDatabase::from_gz_bytes(&bytes).unwrap_or_else(|e| panic!("load Homecoming: {e}"))
}

fn build(archetype: &str, primary: &str, picks: &[&str]) -> CharacterState {
    let mut state = CharacterState::empty(DatasetId::Homecoming);
    state.level = 50;
    state.archetype.id = Some(archetype.into());
    state.primary.id = Some(primary.into());
    state.primary.powers = picks
        .iter()
        .map(|power| SelectedPower::picked((*power).to_string(), primary, 1))
        .collect();
    state
}

fn controls(
    state: &CharacterState,
    db: &PowerDatabase,
    powerset: &str,
    internal_name: &str,
    group: &str,
) -> Vec<String> {
    let power = db
        .resolve_power(powerset, internal_name)
        .unwrap_or_else(|| panic!("missing {powerset}/{internal_name}"));
    coh_data::global_mechanics_for_power(power, state, db)
        .into_iter()
        .filter(|mechanic| mechanic.group.as_deref() == Some(group))
        .map(|mechanic| mechanic.id)
        .collect()
}

#[test]
fn water_blast_builders_and_finishers_share_the_tidal_choice() {
    let db = load();
    let primary = "blaster/water-blast";
    let state = build("blaster", primary, &["Aqua_Bolt", "Water_Burst"]);
    let expected = vec![
        "tidal_power-1".to_string(),
        "tidal_power-2".to_string(),
        "tidal_power-3".to_string(),
    ];
    for power in ["Aqua_Bolt", "Water_Burst", "Water_Jet"] {
        assert_eq!(
            controls(&state, &db, primary, power, "tidal_power-stacks"),
            expected
        );
    }
}

#[test]
fn wind_control_references_share_the_pressure_choice_without_leaking_to_other_powers() {
    let db = load();
    let primary = "controller/wind-control";
    let state = build("controller", primary, &["Breathless", "Microburst"]);
    let expected = vec![
        "wind_control_pressure-5".to_string(),
        "wind_control_pressure-6".to_string(),
    ];
    for power in ["Breathless", "Microburst", "Vacuum"] {
        assert_eq!(
            controls(&state, &db, primary, power, "wind_control_pressure-stacks"),
            expected
        );
    }
    assert!(controls(
        &state,
        &db,
        primary,
        "Updraft",
        "wind_control_pressure-stacks"
    )
    .is_empty());
}
