//! Archetype weights come from each server's own AT tables and say what the game says: the
//! archetype a player would name as best at a stat is the one weighted highest for it.

use coh_data::{DatasetId, PowerDatabase};
use paragon_radios::{archetype_weights, Stat, StatTable};
use std::path::PathBuf;

fn load(dataset: DatasetId) -> PowerDatabase {
    let path = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../../contract")
        .join(dataset.as_str())
        .join("bundle.json.gz");
    let bytes = std::fs::read(&path).unwrap_or_else(|e| panic!("read {path:?}: {e}"));
    PowerDatabase::from_gz_bytes(&bytes).unwrap_or_else(|e| panic!("load {dataset:?}: {e}"))
}

#[test]
fn weights_follow_the_server_tables() {
    let table = StatTable::bundled().expect("table parses");
    for dataset in DatasetId::ALL {
        let database = load(dataset);
        let archetypes = database.archetypes().expect("archetypes decode");
        for archetype in archetypes.all() {
            let weights = archetype_weights(&table, &database.at_tables, &archetype.id)
                .unwrap_or_else(|e| panic!("{dataset:?} {}: {e}", archetype.id));
            assert_eq!(
                weights.get(Stat::Mobility),
                1.0,
                "{dataset:?} {}",
                archetype.id
            );
            for stat in Stat::ALL {
                let weight = weights.get(stat);
                assert!(
                    weight.is_finite() && weight > 0.0,
                    "{dataset:?} {} {stat:?}: {weight}",
                    archetype.id
                );
            }
        }
        let names: Vec<String> = database
            .at_tables
            .archetype_names()
            .map(str::to_owned)
            .collect();
        for stat in Stat::ALL {
            let mean = names
                .iter()
                .map(|at| {
                    archetype_weights(&table, &database.at_tables, at)
                        .expect("weights")
                        .get(stat)
                })
                .sum::<f64>()
                / names.len() as f64;
            assert!(
                (mean - 1.0).abs() < 1e-9,
                "{dataset:?} {stat:?} averages {mean}"
            );
        }
    }
}

#[test]
fn on_homecoming_each_stat_is_led_by_the_archetype_built_for_it() {
    let table = StatTable::bundled().expect("table parses");
    let database = load(DatasetId::Homecoming);
    let leaders = |stat: Stat| -> Vec<String> {
        let mut weighted: Vec<(f64, String)> = database
            .at_tables
            .archetype_names()
            .map(|at| {
                let weight = archetype_weights(&table, &database.at_tables, at)
                    .expect("weights")
                    .get(stat);
                (weight, at.to_owned())
            })
            .collect();
        weighted.sort_by(|a, b| b.0.total_cmp(&a.0));
        let best = weighted[0].0;
        weighted
            .into_iter()
            .filter(|(w, _)| (best - w).abs() < 1e-9)
            .map(|(_, at)| at)
            .collect()
    };
    assert_eq!(leaders(Stat::Defense), ["tanker"]);
    assert_eq!(leaders(Stat::Control), ["controller"]);
    assert_eq!(leaders(Stat::Support), ["defender"]);
    let mut offense = leaders(Stat::Offense);
    offense.sort();
    assert_eq!(offense, ["blaster", "scrapper"]);
}
