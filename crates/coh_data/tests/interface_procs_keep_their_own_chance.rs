//! Each Interface proc states its own chance, and Core/Radial split the numbers.
//!
//! Reported by a user 2026-12-04: "For [the] Incarnate, Core and Radial should proc differently —
//! Radial proc'ing more for dmg and Core proc'ing more for the non-dmg bonus. The stats just show
//! 75% which might confuse those who don't already know."
//!
//! The game authors one `Global_Chance_Mod` per proc a power grants, tagged with the Interface
//! category it fires for (`InterfaceResistance`, `InterfaceDoT`, …). The converter collapsed them
//! to the highest chance on the power, so Reactive Radial Flawless Interface (25% resistance
//! debuff / 75% Fire DoT) and its Core twin (75% / 25%) both shipped `procChance: 0.75` and read
//! identically in the picker. The fix emits one entry per proc with its own chance.
//!
//! Both variants are graded, plus a single-DoT tree (where the two numbers differ the other way
//! round) and the two-proc Diamagnetic tree whose procs are both debuffs — the shape a
//! "chance belongs to the power" model cannot represent at all.

use coh_data::{DatasetId, PowerDatabase};
use std::path::PathBuf;

fn bundle(dataset: DatasetId) -> PowerDatabase {
    let path = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../../contract")
        .join(dataset.as_str())
        .join("bundle.json.gz");
    let bytes = std::fs::read(&path).unwrap_or_else(|e| panic!("read {path:?}: {e}"));
    PowerDatabase::from_gz_bytes(&bytes).expect("bundle loads")
}

fn procs<'a>(db: &'a PowerDatabase, id: &str) -> &'a [coh_data::InterfaceProc] {
    let effects = db
        .incarnate_effects
        .interface_effects
        .get(id)
        .unwrap_or_else(|| panic!("{id} has interface effects"));
    &effects.procs
}

fn chance(proc: &coh_data::InterfaceProc) -> f64 {
    proc.chance
        .unwrap_or_else(|| panic!("{} carries a chance", proc.label))
}

#[test]
fn reactive_variants_trade_the_chances_between_their_two_procs() {
    let db = bundle(DatasetId::Homecoming);

    let radial = procs(&db, "reactive_radial_flawless_interface");
    assert_eq!(radial.len(), 2, "Radial grants a debuff and a DoT");
    assert_eq!(
        (radial[0].label.as_str(), chance(&radial[0])),
        ("-Damage", 0.25)
    );
    assert_eq!(
        (radial[1].label.as_str(), chance(&radial[1])),
        ("Fire", 0.75)
    );

    let core = procs(&db, "reactive_core_flawless_interface");
    assert_eq!(core.len(), 2, "Core grants the same two procs");
    assert_eq!(
        (core[0].label.as_str(), chance(&core[0])),
        ("-Damage", 0.75)
    );
    assert_eq!((core[1].label.as_str(), chance(&core[1])), ("Fire", 0.25));

    assert_ne!(
        (chance(&radial[0]), chance(&radial[1])),
        (chance(&core[0]), chance(&core[1])),
        "Radial leans on the damage proc and Core on the debuff — they must not read the same"
    );
}

#[test]
fn a_mez_plus_dot_tree_keeps_each_chance_separate() {
    let db = bundle(DatasetId::Homecoming);
    for (id, mez, dot) in [
        ("cognitive_radial_flawless_interface", 0.1, 0.75),
        ("cognitive_core_flawless_interface", 0.2, 0.25),
    ] {
        let list = procs(&db, id);
        assert_eq!(
            list.iter()
                .map(|p| (p.kind.as_str(), chance(p)))
                .collect::<Vec<_>>(),
            vec![("mez", mez), ("dot", dot)],
            "{id} keeps the confuse and its Psionic DoT on separate chances"
        );
    }
}

#[test]
fn two_debuff_procs_each_keep_their_own_chance() {
    let db = bundle(DatasetId::Homecoming);
    let list = procs(&db, "diamagnetic_core_flawless_interface");
    assert_eq!(
        list.iter()
            .map(|p| (p.label.as_str(), chance(p)))
            .collect::<Vec<_>>(),
        vec![("-ToHit", 1.0), ("-Regen", 0.5)]
    );
}

#[test]
fn every_dataset_ships_per_proc_chances() {
    for dataset in [
        DatasetId::Homecoming,
        DatasetId::Rebirth,
        DatasetId::Thunderspy,
        DatasetId::Brainstorm,
    ] {
        let db = bundle(dataset);
        let radial = procs(&db, "reactive_radial_flawless_interface");
        assert_eq!(
            radial.iter().map(chance).collect::<Vec<_>>(),
            vec![0.25, 0.75],
            "{dataset:?}: Radial is the damage-leaning variant"
        );
        assert_eq!(
            procs(&db, "reactive_core_flawless_interface")
                .iter()
                .map(chance)
                .collect::<Vec<_>>(),
            vec![0.75, 0.25],
            "{dataset:?}: Core is the debuff-leaning variant"
        );
    }
}

#[test]
fn thunderspy_preemptive_interface_shows_the_pve_recovery_debuff() {
    let db = bundle(DatasetId::Thunderspy);
    let effects = procs(&db, "preemptive_core_flawless_interface");
    let debuff = effects.iter().find(|p| p.kind == "debuff").unwrap();
    assert_eq!(debuff.label, "-Recovery");
    assert_eq!(debuff.magnitude, Some(0.05));
    assert_eq!(chance(debuff), 0.75);
}
