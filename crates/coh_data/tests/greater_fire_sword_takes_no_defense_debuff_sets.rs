//! A set slots only where the power accepts its pieces' kind. Reported 2026-12-13: Homecoming
//! took Defense Debuff off Greater Fire Sword's accepted enhancements but left the two
//! defense-debuff set categories on it, and the planner offered sets the game refuses
//! (checked in game by the owner, 2026-12-14). Fire Sword and Fire Sword Circle still take them.

use coh_data::{DatasetId, PowerDatabase};
use std::path::PathBuf;

fn load(dataset: DatasetId) -> PowerDatabase {
    let path = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../../contract")
        .join(dataset.as_str())
        .join("bundle.json.gz");
    let bytes = std::fs::read(&path).unwrap_or_else(|e| panic!("read {path:?}: {e}"));
    PowerDatabase::from_gz_bytes(&bytes).unwrap_or_else(|e| panic!("load {dataset:?}: {e}"))
}

/// The set names the picker offers this power.
fn offered_sets(db: &PowerDatabase, powerset: &str, power: &str) -> Vec<String> {
    let power = db
        .find_power(powerset, power)
        .unwrap_or_else(|| panic!("{powerset} {power} missing"));
    let catalog = db.io_sets.as_ref().expect("io-sets section");
    catalog
        .sets_for_power(power.allowed_set_categories.as_deref().unwrap_or(&[]))
        .into_iter()
        .map(|(_, set)| set.set_type.clone())
        .collect()
}

const FIERY_MELEE: [&str; 4] = [
    "tanker/fiery-melee",
    "brute/fiery-melee",
    "scrapper/fiery-melee",
    "stalker/fiery-melee",
];

#[test]
fn greater_fire_sword_offers_no_defense_debuff_sets() {
    for dataset in [DatasetId::Homecoming, DatasetId::Brainstorm] {
        let db = load(dataset);
        for set in FIERY_MELEE {
            let offered = offered_sets(&db, set, "Greater_Fire_Sword");
            assert!(
                !offered.iter().any(|t| t.contains("Defense Debuff")),
                "{dataset:?} {set}: {offered:?}"
            );
            assert!(
                offered.iter().any(|t| t == "Melee Damage"),
                "{dataset:?} {set}: {offered:?}"
            );
            for still in ["Fire_Sword", "Fire_Sword_Circle"] {
                let offered = offered_sets(&db, set, still);
                assert!(
                    offered.iter().any(|t| t == "Defense Debuff"),
                    "{dataset:?} {set} {still}: {offered:?}"
                );
            }
        }
    }
}
