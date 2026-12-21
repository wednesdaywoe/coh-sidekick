//! Street Justice's combo meter is global to the set: its controls must survive when the finisher
//! that authors the declarations is not in the build.

use coh_data::{CharacterState, DatasetId, PowerDatabase, SelectedPower};
use std::path::PathBuf;

const PRIMARY: &str = "scrapper/street-justice";
const SECONDARY: &str = "scrapper/shield-defense";

fn load() -> PowerDatabase {
    let path =
        PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../contract/homecoming/bundle.json.gz");
    let bytes = std::fs::read(&path).unwrap_or_else(|e| panic!("read {path:?}: {e}"));
    PowerDatabase::from_gz_bytes(&bytes).unwrap_or_else(|e| panic!("load Homecoming: {e}"))
}

fn build(picks: &[&str]) -> CharacterState {
    let mut state = CharacterState::empty(DatasetId::Homecoming);
    state.level = 50;
    state.archetype.id = Some("scrapper".into());
    state.primary.id = Some(PRIMARY.into());
    state.primary.powers = picks
        .iter()
        .map(|power| SelectedPower::picked((*power).to_string(), PRIMARY, 1))
        .collect();
    state.secondary.id = Some(SECONDARY.into());
    state.secondary.powers = vec![SelectedPower::picked(
        "Active_Defense".to_string(),
        SECONDARY,
        1,
    )];
    state
}

fn combo_controls(state: &CharacterState, db: &PowerDatabase) -> Vec<(String, String)> {
    let mut controls: Vec<_> = coh_data::global_mechanics(state, db)
        .into_iter()
        .filter(|mechanic| mechanic.group.as_deref() == Some("combo-levels"))
        .map(|mechanic| (mechanic.id, mechanic.label))
        .collect();
    controls.sort();
    controls
}

fn info_combo_controls(
    state: &CharacterState,
    db: &PowerDatabase,
    powerset: &str,
    internal_name: &str,
) -> Vec<String> {
    let power = db
        .resolve_power(powerset, internal_name)
        .unwrap_or_else(|| panic!("missing {powerset}/{internal_name}"));
    coh_data::global_mechanics_for_power(power, state, db)
        .into_iter()
        .filter(|mechanic| mechanic.group.as_deref() == Some("combo-levels"))
        .map(|mechanic| mechanic.id)
        .collect()
}

#[test]
fn combo_controls_do_not_require_the_finisher() {
    let db = load();
    let expected = vec![
        ("combo_level_1".into(), "Combo Level 1".into()),
        ("combo_level_2".into(), "Combo Level 2".into()),
        ("combo_level_3".into(), "Combo Level 3".into()),
    ];
    for picks in [
        &["Initial_Strike", "Heavy_Blow"][..],
        &["Initial_Strike", "Heavy_Blow", "Crushing_Uppercut"][..],
    ] {
        assert_eq!(combo_controls(&build(picks), &db), expected, "{picks:?}");
    }
}

#[test]
fn combo_toggle_without_the_finisher_drives_ownership() {
    let db = load();
    let mut state = build(&["Initial_Strike", "Heavy_Blow"]);
    let mechanics = coh_data::global_mechanics(&state, &db);
    coh_data::set_global_mechanic(&mut state, &mechanics, "combo_level_2", true);

    assert_eq!(
        state.combat.global_conditionals.get("combo_level_1"),
        Some(&false)
    );
    assert_eq!(
        state.combat.global_conditionals.get("combo_level_2"),
        Some(&true)
    );
    assert_eq!(
        state.combat.global_conditionals.get("combo_level_3"),
        Some(&false)
    );

    let owned = coh_math::gather::owned_powers(&state, &db);
    assert_eq!(
        owned.get("temporary_powers.temporary_powers.combo_level_2"),
        Some(&1.0)
    );
    assert!(!owned.contains_key("temporary_powers.temporary_powers.combo_level_1"));
    assert!(!owned.contains_key("temporary_powers.temporary_powers.combo_level_3"));
}

#[test]
fn info_combo_controls_follow_builders_without_the_finisher() {
    let db = load();
    let state = build(&["Initial_Strike", "Heavy_Blow"]);
    let expected = vec![
        "combo_level_1".to_string(),
        "combo_level_2".to_string(),
        "combo_level_3".to_string(),
    ];
    for power in ["Initial_Strike", "Heavy_Blow"] {
        assert_eq!(info_combo_controls(&state, &db, PRIMARY, power), expected);
    }

    let unrelated = db.resolve_power(SECONDARY, "Active_Defense").unwrap();
    assert!(coh_data::global_mechanics_for_power(unrelated, &state, &db)
        .into_iter()
        .all(|mechanic| mechanic.group.as_deref() != Some("combo-levels")));
}
