//! A targeted AoE that hits its main target harder than the foes around it shows both. Envenom
//! puts −15% Def on the foe clicked and −7.5% on the rest; the card showed only the weaker one,
//! because the two copies shared a slot and the second overwrote the first (and its −Regen added
//! the two up instead).

use coh_data::{CharacterState, DatasetId, PowerDatabase, SelectedPower};
use std::path::PathBuf;

const SET: &str = "controller/poison";

fn load(dataset: DatasetId) -> PowerDatabase {
    let path = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../../contract")
        .join(dataset.as_str())
        .join("bundle.json.gz");
    let bytes = std::fs::read(&path).unwrap_or_else(|e| panic!("read {path:?}: {e}"));
    PowerDatabase::from_gz_bytes(&bytes).unwrap_or_else(|e| panic!("load {dataset:?}: {e}"))
}

/// Envenom's rows on a level-50 Controller, as (label, base), rounded to 0.01.
fn envenom_rows(dataset: DatasetId) -> Vec<(String, f64)> {
    let db = load(dataset);
    let mut state = CharacterState::empty(dataset);
    state.level = 50;
    state.archetype.id = Some("controller".into());
    state.secondary.id = Some(SET.into());
    state.secondary.powers = vec![SelectedPower::picked("Envenom", SET, 1)];
    coh_math::recalculate(&state, &db)
        .power_projection
        .into_iter()
        .find(|p| p.power_internal_name == "Envenom")
        .expect("Envenom projected")
        .granted_magnitudes
        .into_iter()
        .map(|row| {
            let label = match &row.by_type_label {
                Some(types) => format!("{} ({types})", row.label),
                None => row.label.clone(),
            };
            (label, (row.value.base * 100.0).round() / 100.0)
        })
        .collect()
}

fn base(rows: &[(String, f64)], label: &str) -> f64 {
    rows.iter()
        .find(|(l, _)| l == label)
        .unwrap_or_else(|| panic!("no {label:?} row in {rows:?}"))
        .1
}

#[test]
fn envenom_shows_the_main_target_and_the_others() {
    // dataset-absent: thunderspy — its Envenom is single-target.
    for dataset in [
        DatasetId::Homecoming,
        DatasetId::Rebirth,
        DatasetId::Brainstorm,
    ] {
        let rows = envenom_rows(dataset);
        let main_def = base(&rows, "-Defense");
        let others_def = base(&rows, "-Defense (others)");
        assert!(
            (main_def - 2.0 * others_def).abs() < 0.01,
            "{dataset:?}: main −Def is twice the others' (scale 3 vs 1.5): {rows:?}"
        );
        assert_eq!(base(&rows, "-Regen"), 50.0, "{dataset:?}: {rows:?}");
        assert_eq!(
            base(&rows, "-Regen (others)"),
            25.0,
            "{dataset:?}: {rows:?}"
        );
    }
}
