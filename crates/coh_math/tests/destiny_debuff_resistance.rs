//! Ageless Radial's debuff resistance reaches the totals (unfiled-169). The beta never read
//! the Destiny `debuffResistance` key, so a build running Ageless showed no debuff resistance
//! from it. The value is the raw scale times its `Ranged_ArchVillain_Res` table (0.85 at 50),
//! on the nine kinds its template names. Clarion's Repel and Taunt/Placate resistance used to
//! be filed under the same key, so it must add none.

use coh_data::{CharacterState, DatasetId, IncarnateSlot, PowerDatabase};
use std::path::PathBuf;

fn load(dataset: DatasetId) -> PowerDatabase {
    let path = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../../contract")
        .join(dataset.as_str())
        .join("bundle.json.gz");
    let bytes = std::fs::read(&path).unwrap_or_else(|e| panic!("read {path:?}: {e}"));
    PowerDatabase::from_gz_bytes(&bytes).unwrap_or_else(|e| panic!("load {dataset:?}: {e}"))
}

/// The nine debuff resistances a level-50 Tanker shows with `destiny` active, at `time`
/// seconds after the cast (`None` = the sustained floor the planner defaults to).
fn debuff_resistances(db: &PowerDatabase, destiny: &str, time: Option<f64>) -> [f64; 9] {
    let mut state = CharacterState::empty(DatasetId::Homecoming);
    state.level = 50;
    state.archetype.id = Some("tanker".into());
    state.incarnates.destiny = Some(IncarnateSlot {
        power_name: destiny.into(),
        active: true,
    });
    state.combat.destiny_time = time;
    let totals = coh_math::recalculate(&state, db);
    assert!(
        totals.bonuses.errors.is_empty(),
        "{:?}",
        totals.bonuses.errors
    );
    let b = totals.bonuses;
    [
        b.debuff_resist_defense,
        b.debuff_resist_endurance,
        b.debuff_resist_to_hit,
        b.debuff_resist_slow,
        b.debuff_resist_perception,
        b.debuff_resist_regeneration,
        b.debuff_resist_recovery,
        b.debuff_resist_accuracy,
        b.debuff_resist_recharge,
    ]
}

/// The game's tables are 32-bit floats (0.85 is stored as 0.8500000238), so a few millionths
/// of a percent of slack.
fn close(got: f64, want: f64) -> bool {
    (got - want).abs() < 1e-4
}

/// Epiphany's tiers are 0.5 (30s), 0.25 (60s) and 0.25 (120s), each × 0.85. Right after the
/// cast all three run: 85%. At the sustained floor (60s, where the planner reads a perma
/// Destiny) only the 120s tier is left: 21.25%. Every one of the nine kinds gets it.
#[test]
fn ageless_radial_epiphany_adds_its_table_scaled_debuff_resistance() {
    let db = load(DatasetId::Homecoming);
    for (time, want) in [(Some(0.0), 85.0), (None, 21.25)] {
        let got = debuff_resistances(&db, "Ageless_Radial_Epiphany", time);
        assert!(
            got.iter().all(|v| close(*v, want)),
            "at {time:?}s every kind should read {want}, got {got:?}"
        );
    }
}

/// Clarion resists Repel and Taunt/Placate, which are not debuffs: no debuff resistance.
#[test]
fn clarion_adds_no_debuff_resistance() {
    let db = load(DatasetId::Homecoming);
    for time in [Some(0.0), None] {
        let got = debuff_resistances(&db, "Clarion_Radial_Epiphany", time);
        assert!(got.iter().all(|v| *v == 0.0), "at {time:?}s: {got:?}");
    }
}
