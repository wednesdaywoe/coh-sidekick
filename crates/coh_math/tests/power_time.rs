//! Tiered click buffs: Obscure Sustenance states its decay as three same-effect atoms with
//! growing durations (10s, 20s, 60s). With no scrub every atom counts (the peak), and choosing
//! an elapsed time keeps only the bands whose own duration still runs.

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

const SET: &str = "brute/dark-armor";

fn obscure(time: Option<f64>) -> CharacterState {
    let mut state = CharacterState::empty(DatasetId::Homecoming);
    state.level = 50;
    state.archetype.id = Some("brute".into());
    state.primary.id = Some("brute/stone-melee".into());
    state.secondary.id = Some(SET.into());
    let mut power = SelectedPower::picked("Obscure_Sustenance", SET, 15);
    power.is_active = true;
    state.secondary.powers = vec![power];
    state.combat.power_time.insert(
        coh_data::power_address(SET, "Obscure_Sustenance"),
        time.unwrap_or(0.0),
    );
    if time.is_none() {
        state.combat.power_time.clear();
    }
    state
}

#[test]
fn obscure_sustenance_declares_its_three_bands() {
    let db = load(DatasetId::Homecoming);
    let power = db.resolve_power(SET, "Obscure_Sustenance").expect("power");
    assert_eq!(
        coh_math::power_time::tiered_buff_stops(power),
        Some(vec![0.0, 10.0, 20.0, 60.0])
    );
    // The same helper leaves a single-band click buff alone.
    let flare = db
        .resolve_power("corruptor/fire-blast", "Flares")
        .expect("Flares");
    assert_eq!(coh_math::power_time::tiered_buff_stops(flare), None);
}

#[test]
fn obscure_sustenance_regen_steps_down_at_each_band() {
    let db = load(DatasetId::Homecoming);
    let bonus = |time: Option<f64>| {
        let totals = coh_math::recalculate(&obscure(time), &db);
        assert!(
            totals.bonuses.errors.is_empty(),
            "{:?}",
            totals.bonuses.errors
        );
        (totals.bonuses.regeneration, totals.bonuses.recovery)
    };
    let peak = bonus(None);
    assert!((peak.0 - bonus(Some(0.0)).0).abs() < 1e-9);
    let at10 = bonus(Some(10.0));
    let at20 = bonus(Some(20.0));
    let at60 = bonus(Some(60.0));
    // Band drops: 1.72 regen and 0.60 recovery leave at 10s, the second 1.72/0.38 at 20s,
    // and the 1.0/0.10 band at 60s.
    assert!(
        (peak.0 - at10.0 - 172.0).abs() < 1e-6,
        "{peak:?} -> {at10:?}"
    );
    assert!(
        (at10.0 - at20.0 - 172.0).abs() < 1e-6,
        "{at10:?} -> {at20:?}"
    );
    assert!(
        (at20.0 - at60.0 - 100.0).abs() < 1e-6,
        "{at20:?} -> {at60:?}"
    );
    assert!((peak.1 - at10.1 - 60.0).abs() < 1e-6);
    assert!((at10.1 - at20.1 - 38.0).abs() < 1e-6);
    assert!((at20.1 - at60.1 - 10.0).abs() < 1e-6);
}
