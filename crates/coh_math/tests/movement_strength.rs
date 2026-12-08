//! A +Strength travel buff scales the travel buffs on the axis it names. Homecoming's and
//! Brainstorm's Afterburner (`Fly_Boost`) is +Max fly speed plus +Strength fly speed; the
//! strength was collected and never read, so the cap rose and the speed didn't.

use coh_data::{CharacterState, DatasetId, PoolSelection, PowerDatabase, SelectedPower};
use std::path::PathBuf;

fn load(dataset: DatasetId) -> PowerDatabase {
    let path = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../../contract")
        .join(dataset.as_str())
        .join("bundle.json.gz");
    let bytes = std::fs::read(&path).unwrap_or_else(|e| panic!("read {path:?}: {e}"));
    PowerDatabase::from_gz_bytes(&bytes).unwrap_or_else(|e| panic!("load {dataset:?}: {e}"))
}

/// Run, fly, jump speed and jump height (buff %) for a level-50 Blaster running Fly (and Group
/// Fly, whose buff survives combat, when asked), with the granted Afterburner on or off.
fn movement(
    db: &PowerDatabase,
    dataset: DatasetId,
    afterburner: bool,
    combat: bool,
    group_fly: bool,
) -> [f64; 4] {
    let mut state = CharacterState::empty(dataset);
    state.level = 50;
    state.archetype.id = Some("blaster".into());
    state.combat.in_combat = combat;
    let mut fly = SelectedPower::picked("Fly", "flight", 4);
    fly.is_active = true;
    let mut group = SelectedPower::picked("Group_Fly", "flight", 14);
    group.is_active = group_fly;
    state.pools = vec![PoolSelection {
        id: "flight".into(),
        name: "Flight".into(),
        powers: vec![fly, group],
    }];
    let faults = coh_data::granted_powers::sync_granted_powers(&mut state, db);
    assert!(faults.is_empty(), "{dataset:?}: {faults:?}");
    let boost = state.pools[0]
        .powers
        .iter_mut()
        .find(|p| p.internal_name == "Fly_Boost")
        .unwrap_or_else(|| panic!("{dataset:?}: Fly should grant Fly_Boost"));
    boost.is_active = afterburner;
    let b = coh_math::recalculate(&state, db).bonuses;
    [b.run_speed, b.fly_speed, b.jump_speed, b.jump_height]
}

#[test]
fn afterburner_strengthens_fly_and_nothing_else() {
    // 0.35 × the Blaster's level-50 `Ranged_SpeedFlying` (1.365, an f32 in the export).
    let strength = 0.35 * 1.365_000_009_536_743_2;
    for dataset in [DatasetId::Homecoming, DatasetId::Brainstorm] {
        let db = load(dataset);
        let off = movement(&db, dataset, false, false, false);
        let on = movement(&db, dataset, true, false, false);
        assert!(
            off[1] > 0.0,
            "{dataset:?}: Fly alone buffs nothing: {off:?}"
        );
        let want = off[1] * (1.0 + strength);
        assert!(
            (on[1] - want).abs() < 1e-6,
            "{dataset:?}: fly {} with Afterburner, want {want}",
            on[1]
        );
        for axis in [0, 2, 3] {
            assert_eq!(on[axis], off[axis], "{dataset:?}: axis {axis} moved");
        }
    }
}

/// Afterburner's strength is suppressible: in combat it is off, like the cap raise beside it.
/// Group Fly keeps a fly buff up in combat for it to (wrongly) strengthen.
#[test]
fn afterburner_strength_drops_in_combat() {
    for dataset in [DatasetId::Homecoming, DatasetId::Brainstorm] {
        let db = load(dataset);
        let off = movement(&db, dataset, false, true, true);
        assert!(
            off[1] > 0.0,
            "{dataset:?}: no fly buff left in combat: {off:?}"
        );
        assert_eq!(movement(&db, dataset, true, true, true), off, "{dataset:?}");
    }
}
