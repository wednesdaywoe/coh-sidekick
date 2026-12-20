//! Mez protection and mez resistance stack when the power's atoms say `Stack`.
//!
//! Practiced Brawler's mez rows are `Stack` cap 2 on every fork, so a second cast
//! applies the same protection and resistance again — but the mez passes never
//! applied the stacking transform, and the slider moved nothing (unfiled-179).
//! Battle Agility exercises the mez-resistance half in PvE, where Practiced
//! Brawler's `MezResist` rows are gated PvP-only; Granite Armor is the
//! `Replace`-only control.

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

fn bonuses(
    db: &PowerDatabase,
    dataset: DatasetId,
    archetype: &str,
    set: &str,
    power: &str,
    targets_hit: Option<u32>,
) -> coh_math::GlobalBonuses {
    let mut state = CharacterState::empty(dataset);
    state.level = 50;
    state.archetype.id = Some(archetype.into());
    state.primary.id = Some(set.into());
    let mut pick = SelectedPower::picked(power, set, 1);
    pick.is_active = true;
    pick.targets_hit = targets_hit;
    state.primary.powers = vec![pick];
    coh_math::recalculate(&state, db).bonuses
}

fn assert_doubles(one: f64, two: f64, what: &str) {
    assert!(
        (two - 2.0 * one).abs() < 1e-6 && one > 0.0,
        "{what}: 1 stack {one}, 2 stacks {two} (expected double)"
    );
}

#[test]
fn practiced_brawler_protection_doubles_at_two_stacks() {
    for dataset in [
        DatasetId::Homecoming,
        DatasetId::Brainstorm,
        DatasetId::Rebirth,
        DatasetId::Thunderspy,
    ] {
        let db = load(dataset);
        let one = bonuses(
            &db,
            dataset,
            "tanker",
            "tanker/super-reflexes",
            "Practiced_Brawler",
            Some(1),
        );
        let two = bonuses(
            &db,
            dataset,
            "tanker",
            "tanker/super-reflexes",
            "Practiced_Brawler",
            Some(2),
        );
        let absent = bonuses(
            &db,
            dataset,
            "tanker",
            "tanker/super-reflexes",
            "Practiced_Brawler",
            None,
        );
        for (name, a, b) in [
            ("protection_hold", one.protection_hold, two.protection_hold),
            ("protection_stun", one.protection_stun, two.protection_stun),
            (
                "protection_immobilize",
                one.protection_immobilize,
                two.protection_immobilize,
            ),
            (
                "protection_sleep",
                one.protection_sleep,
                two.protection_sleep,
            ),
            (
                "protection_knockback",
                one.protection_knockback,
                two.protection_knockback,
            ),
        ] {
            assert_doubles(a, b, &format!("{dataset:?} {name}"));
        }
        assert_eq!(
            absent.protection_hold, one.protection_hold,
            "{dataset:?}: an untouched slider reads one stack"
        );
        if dataset == DatasetId::Thunderspy {
            assert!(
                (one.regeneration - 125.0).abs() < 1e-6 && (two.regeneration - 150.0).abs() < 1e-6,
                "{dataset:?}: Thunderspy regeneration still stacks 125 -> 150 ({} -> {})",
                one.regeneration,
                two.regeneration
            );
        }
    }
}

#[test]
fn battle_agility_stacks_protection_and_resistance() {
    for dataset in [
        DatasetId::Homecoming,
        DatasetId::Brainstorm,
        DatasetId::Rebirth,
        DatasetId::Thunderspy,
    ] {
        let db = load(dataset);
        let one = bonuses(
            &db,
            dataset,
            "brute",
            "brute/shield-defense",
            "Battle_Agility",
            Some(1),
        );
        let two = bonuses(
            &db,
            dataset,
            "brute",
            "brute/shield-defense",
            "Battle_Agility",
            Some(2),
        );
        for (name, a, b) in [
            ("protection_hold", one.protection_hold, two.protection_hold),
            (
                "protection_confuse",
                one.protection_confuse,
                two.protection_confuse,
            ),
            (
                "protection_knockback",
                one.protection_knockback,
                two.protection_knockback,
            ),
            (
                "protection_repel",
                one.protection_repel,
                two.protection_repel,
            ),
            (
                "mez_resist_knockback",
                one.mez_resist_knockback,
                two.mez_resist_knockback,
            ),
            (
                "mez_resist_repel",
                one.mez_resist_repel,
                two.mez_resist_repel,
            ),
        ] {
            assert_doubles(a, b, &format!("{dataset:?} {name}"));
        }
    }
}

#[test]
fn granite_armor_replace_protection_does_not_stack() {
    let db = load(DatasetId::Homecoming);
    let one = bonuses(
        &db,
        DatasetId::Homecoming,
        "brute",
        "brute/stone-armor",
        "Granite_Armor",
        Some(1),
    );
    let two = bonuses(
        &db,
        DatasetId::Homecoming,
        "brute",
        "brute/stone-armor",
        "Granite_Armor",
        Some(2),
    );
    assert!(
        one.protection_hold > 0.0,
        "Granite Armor grants hold protection"
    );
    assert_eq!(
        two.protection_hold, one.protection_hold,
        "Replace fold stays put"
    );
    assert_eq!(two.protection_knockback, one.protection_knockback);
    assert_eq!(two.protection_repel, one.protection_repel);
}

fn display_scale(bag: &serde_json::Map<String, serde_json::Value>, key: &str) -> f64 {
    bag.get(key)
        .and_then(|v| v.get("scale"))
        .and_then(serde_json::Value::as_f64)
        .unwrap_or_else(|| panic!("display bag has no scale for {key}: {bag:?}"))
}

#[test]
fn practiced_brawler_display_rows_stack_with_the_slider() {
    let dataset = DatasetId::Homecoming;
    let db = load(dataset);
    let power = db
        .find_power("tanker/super-reflexes", "Practiced_Brawler")
        .expect("Practiced Brawler");
    let one = coh_math::granted::display_effects(power, power, Some(1), dataset, &db);
    let two = coh_math::granted::display_effects(power, power, Some(2), dataset, &db);
    for key in [
        "hold",
        "stun",
        "immobilize",
        "sleep",
        "knockback",
        "knockup",
    ] {
        let (a, b) = (display_scale(&one, key), display_scale(&two, key));
        assert!(
            (b - 2.0 * a).abs() < 1e-9 && a != 0.0,
            "display {key}: 1 stack {a}, 2 stacks {b} (expected double)"
        );
    }
    let resist = |bag: &serde_json::Map<String, serde_json::Value>| {
        bag.get("mezResistance")
            .and_then(serde_json::Value::as_object)
            .and_then(|m| m.get("knockback"))
            .and_then(|v| v.get("scale"))
            .and_then(serde_json::Value::as_f64)
            .expect("mezResistance.knockback scale")
    };
    assert!(
        (resist(&two) - 2.0 * resist(&one)).abs() < 1e-9,
        "display mezResistance.knockback: 1 stack {}, 2 stacks {}",
        resist(&one),
        resist(&two)
    );
}
