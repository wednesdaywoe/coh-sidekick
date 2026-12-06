//! The authored stat table covers every set a build can hold on all four servers, and names
//! nothing that isn't there. A set a server adds turns these red until it gets a stat.

use coh_data::{DatasetId, PowerDatabase};
use paragon_radios::stat_table::powerset_slug;
use paragon_radios::StatTable;
use std::collections::{BTreeMap, BTreeSet};
use std::path::PathBuf;

fn load(dataset: DatasetId) -> PowerDatabase {
    let path = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../../contract")
        .join(dataset.as_str())
        .join("bundle.json.gz");
    let bytes = std::fs::read(&path).unwrap_or_else(|e| panic!("read {path:?}: {e}"));
    PowerDatabase::from_gz_bytes(&bytes).unwrap_or_else(|e| panic!("load {dataset:?}: {e}"))
}

fn table() -> StatTable {
    StatTable::bundled().expect("hand-data/paragon-radios-stats.json parses")
}

#[derive(Default)]
struct Corpus {
    powersets: BTreeMap<String, BTreeSet<String>>,
    pools: BTreeMap<String, BTreeSet<String>>,
    epic_pools: BTreeMap<String, BTreeSet<String>>,
}

fn corpus() -> Corpus {
    let mut corpus = Corpus::default();
    for dataset in DatasetId::ALL {
        let db = load(dataset);
        // Only sets some archetype offers: the bundle also holds accolades and inherents.
        let archetypes = db.archetypes().expect("archetypes decode");
        let offered: BTreeSet<&str> = archetypes
            .all()
            .iter()
            .flat_map(|at| {
                let branch_sets = at
                    .branches
                    .iter()
                    .flat_map(|b| b.primary_set.iter().chain(b.secondary_set.iter()));
                at.primary_sets
                    .iter()
                    .chain(at.secondary_sets.iter())
                    .chain(branch_sets)
            })
            .map(String::as_str)
            .collect();
        for powerset in db
            .powersets
            .iter()
            .filter(|ps| offered.contains(ps.id.as_str()))
        {
            corpus
                .powersets
                .entry(powerset_slug(&powerset.id).to_owned())
                .or_default()
                .extend(powerset.powers.iter().map(|p| p.ident().to_owned()));
        }
        for pool in &db.pool_catalog.pools {
            corpus.pools.entry(pool.id.clone()).or_default();
        }
        for epic in &db.pool_catalog.epics {
            corpus.epic_pools.entry(epic.id.clone()).or_default();
        }
        for power in &db.pool_powers {
            if let Some(idents) = corpus.pools.get_mut(&power.set_id) {
                idents.insert(power.power.ident().to_owned());
            }
        }
        for power in &db.epic_powers {
            if let Some(idents) = corpus.epic_pools.get_mut(&power.set_id) {
                idents.insert(power.power.ident().to_owned());
            }
        }
    }
    corpus
}

#[test]
fn every_powerset_has_a_stat_and_theme() {
    let table = table();
    let corpus = corpus();
    let missing: Vec<String> = corpus
        .powersets
        .keys()
        .filter(|slug| !table.powersets.contains_key(*slug))
        .map(|slug| format!("powerset {slug}"))
        .chain(
            corpus
                .pools
                .keys()
                .filter(|id| !table.pools.contains_key(*id))
                .map(|id| format!("pool {id}")),
        )
        .chain(
            corpus
                .epic_pools
                .keys()
                .filter(|id| !table.epic_pools.contains_key(*id))
                .map(|id| format!("epic pool {id}")),
        )
        .collect();
    assert!(
        missing.is_empty(),
        "no stat in hand-data/paragon-radios-stats.json for:\n  {}",
        missing.join("\n  ")
    );
}

#[test]
fn every_table_entry_is_a_set_some_server_has() {
    let table = table();
    let corpus = corpus();
    let stale: Vec<String> = table
        .powersets
        .keys()
        .filter(|slug| !corpus.powersets.contains_key(*slug))
        .map(|slug| format!("powerset {slug}"))
        .chain(
            table
                .pools
                .keys()
                .filter(|id| !corpus.pools.contains_key(*id))
                .map(|id| format!("pool {id}")),
        )
        .chain(
            table
                .epic_pools
                .keys()
                .filter(|id| !corpus.epic_pools.contains_key(*id))
                .map(|id| format!("epic pool {id}")),
        )
        .collect();
    assert!(stale.is_empty(), "no server has:\n  {}", stale.join("\n  "));
}

#[test]
fn every_override_and_travel_power_names_a_power_of_its_set() {
    let table = table();
    let corpus = corpus();
    let named = |overrides: &BTreeMap<String, paragon_radios::Stat>,
                 travel: &BTreeMap<String, paragon_radios::TravelStyle>| {
        overrides
            .keys()
            .chain(travel.keys())
            .cloned()
            .collect::<Vec<String>>()
    };
    let mut entries: Vec<(String, &String, Vec<String>, &BTreeSet<String>)> = Vec::new();
    for (key, entry) in &table.powersets {
        if let Some(held) = corpus.powersets.get(key) {
            entries.push((
                "powerset".into(),
                key,
                named(&entry.overrides, &entry.travel),
                held,
            ));
        }
    }
    for (kind, section, held) in [
        ("pool", &table.pools, &corpus.pools),
        ("epic pool", &table.epic_pools, &corpus.epic_pools),
    ] {
        for (key, entry) in section {
            if let Some(idents) = held.get(key) {
                entries.push((
                    kind.into(),
                    key,
                    named(&entry.overrides, &entry.travel),
                    idents,
                ));
            }
        }
    }
    let unknown: Vec<String> = entries
        .iter()
        .flat_map(|(kind, key, names, idents)| {
            names
                .iter()
                .filter(|ident| !idents.contains(*ident))
                .map(move |ident| format!("{kind} {key}: {ident}"))
        })
        .collect();
    assert!(
        unknown.is_empty(),
        "powers naming nothing in their set:\n  {}",
        unknown.join("\n  ")
    );
}

#[test]
fn an_override_changes_only_its_own_power() {
    let table = table();
    let (slug, entry) = table
        .powersets
        .iter()
        .find(|(_, e)| !e.overrides.is_empty())
        .expect("the table has at least one override");
    let (ident, stat) = entry.overrides.iter().next().expect("non-empty");
    assert_ne!(
        *stat, entry.stat,
        "{slug}: an override equal to its set's stat is noise"
    );
    assert_eq!(
        table
            .powerset(&format!("tanker/{slug}"))
            .map(|e| e.stat_of(ident)),
        Some(*stat)
    );
    assert_eq!(entry.stat_of("No_Such_Power"), entry.stat);
}
