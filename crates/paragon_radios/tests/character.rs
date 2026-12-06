//! Real builds become characters: the `.skif` corpus in `fixtures/skif`, and builds the vault's
//! send-to-Sidekick button wrote (Eidothea in `fixtures/import-link/vault`, Charnel here).

use coh_data::character::CharacterState;
use coh_data::{client_build, game_import, import_link, skif, DatasetId, PowerDatabase};
use paragon_radios::{
    archetype_weights, character_from_build, Character, CharacterError, Stat, StatTable, Theme,
    TravelStyle,
};
use std::collections::BTreeSet;
use std::path::{Path, PathBuf};

fn repo() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../..")
}

fn load(dataset: DatasetId) -> PowerDatabase {
    let path = repo()
        .join("contract")
        .join(dataset.as_str())
        .join("bundle.json.gz");
    let bytes = std::fs::read(&path).unwrap_or_else(|e| panic!("read {path:?}: {e}"));
    PowerDatabase::from_gz_bytes(&bytes).unwrap_or_else(|e| panic!("load {dataset:?}: {e}"))
}

fn skif_build(name: &str) -> CharacterState {
    let path = repo().join("fixtures/skif").join(name);
    let text = std::fs::read_to_string(&path).unwrap_or_else(|e| panic!("read {path:?}: {e}"));
    let database = load(skif::probe_dataset(&text).unwrap_or(DatasetId::Homecoming));
    let decoded = match skif::probe_version(&text) {
        Some(skif::VERSION) => skif::decode(&text, &database),
        _ => skif::legacy::decode_legacy(&text, &database),
    };
    decoded
        .unwrap_or_else(|e| panic!("decode {path:?}: {e:?}"))
        .build
}

/// The app's own route for a send-to-Sidekick link (`build_file::decode_client_build`), minus
/// the accolades and incarnates, which no stat reads.
fn vault_build(path: &Path) -> CharacterState {
    let fragment = std::fs::read_to_string(path).unwrap_or_else(|e| panic!("read {path:?}: {e}"));
    let import_link::LinkPayload::Json(json) =
        import_link::decode_fragment(fragment.trim()).expect("fragment decodes")
    else {
        panic!("{path:?}: the vault sends JSON");
    };
    let database = load(DatasetId::Homecoming);
    let document = client_build::parse(&json).expect("client build parses");
    let read = client_build::read(&document, database.boost_index.as_ref()).expect("reads");
    let converted = game_import::to_skif_build(&read.export, &database, DatasetId::Homecoming);
    let file = skif::SkifFile {
        version: skif::VERSION,
        authored_against: None,
        meta: None,
        build: converted.build,
    };
    skif::hydrate(file, &database).expect("hydrates").build
}

fn character(build: &CharacterState) -> Result<Character, CharacterError> {
    let table = StatTable::bundled().expect("table parses");
    character_from_build(build, &load(build.dataset), &table)
}

/// Complete level 50 builds: every pick the schedule grants is spent.
const COMPLETE: [&str; 7] = [
    "v4/controller_import_1785756407256.skif",
    "v4/homcoming-level-up-arachnos.skif",
    "v4/homecoming-kheldian.skif",
    "v4/homecoming-troller.skif",
    "v4/rebirth_dominator.skif",
    "v4/sojourner_1784025393210.skif",
    "v4/thunderpy-primalist.skif",
];

#[test]
fn every_complete_build_scores_one_point_per_pick() {
    for name in COMPLETE {
        let build = skif_build(name);
        let picks = load(build.dataset)
            .leveling_schedule
            .as_ref()
            .expect("schedule")
            .pick_levels()
            .into_iter()
            .filter(|&level| level <= build.level)
            .count() as u32;
        let character = character(&build).unwrap_or_else(|e| panic!("{name}: {e}"));
        assert_eq!(character.points.total(), picks, "{name}");
    }
}

#[test]
fn stats_are_weighted_points_rounded_to_the_nearest_whole_number() {
    let table = StatTable::bundled().expect("table parses");
    let mut builds: Vec<CharacterState> = COMPLETE.iter().map(|name| skif_build(name)).collect();
    builds.push(vault_build(
        &repo().join("crates/paragon_radios/tests/fixtures/charnel.frag"),
    ));
    for build in builds {
        let database = load(build.dataset);
        let character = character_from_build(&build, &database, &table).expect("character");
        let weights =
            archetype_weights(&table, &database.at_tables, &character.archetype).expect("weights");
        for stat in Stat::ALL {
            let exact = f64::from(character.points.get(stat)) * weights.get(stat);
            let rounded = f64::from(character.stats.get(stat));
            assert!(
                (rounded - exact).abs() <= 0.5,
                "{} {stat:?}: {exact} became {rounded}",
                character.name
            );
        }
    }
}

#[test]
fn a_kheldian_form_attack_is_not_a_pick() {
    // The file lists White Dwarf's and Bright Nova's form attacks beside the picks.
    let build = skif_build("v4/homecoming-kheldian.skif");
    let listed = build.primary.powers.len() + build.secondary.powers.len();
    let character = character(&build).expect("character");
    assert!(listed > 24, "the fixture still lists its form attacks");
    assert_eq!(character.points.total(), 24);
}

#[test]
fn fastest_travel_power_sets_travel_style() {
    let style = |build: &CharacterState| character(build).expect("character").travel;

    let mut sojourner = skif_build("v4/sojourner_1784025393210.skif");
    assert_eq!(
        style(&sojourner),
        TravelStyle::Teleport,
        "Super Speed and Teleport"
    );
    sojourner.pools.retain(|pool| pool.id != "teleportation");
    assert_eq!(
        style(&sojourner),
        TravelStyle::SuperSpeed,
        "Super Speed alone"
    );
    sojourner.pools.retain(|pool| pool.id != "speed");
    assert_eq!(style(&sojourner), TravelStyle::SuperJump, "Super Jump left");

    let controller = skif_build("v4/controller_import_1785756407256.skif");
    assert_eq!(style(&controller), TravelStyle::SuperJump);
    let dominator = skif_build("v4/rebirth_dominator.skif");
    assert_eq!(style(&dominator), TravelStyle::Flight);
    let kheldian = skif_build("v4/homecoming-kheldian.skif");
    assert_eq!(style(&kheldian), TravelStyle::Flight);
    let arachnos = skif_build("v4/homcoming-level-up-arachnos.skif");
    assert_eq!(style(&arachnos), TravelStyle::Running, "no travel power");
}

#[test]
fn themes_come_from_the_primary_and_secondary() {
    let dominator = character(&skif_build("v4/rebirth_dominator.skif")).expect("character");
    assert_eq!(
        dominator.themes,
        BTreeSet::from([Theme::Nature, Theme::Martial])
    );
}

#[test]
fn a_vault_build_becomes_a_character() {
    let build = vault_build(&repo().join("crates/paragon_radios/tests/fixtures/charnel.frag"));
    let charnel = character(&build).expect("character");
    assert_eq!(charnel.name, "Charnel");
    assert_eq!(charnel.archetype, "tanker");
    assert_eq!(charnel.origin.as_deref(), Some("magic"));
    assert_eq!(charnel.themes, BTreeSet::from([Theme::Dark]));
    assert_eq!(charnel.points.total(), 24);
    assert!(
        charnel.stats.get(Stat::Defense) > charnel.stats.get(Stat::Offense),
        "a Tanker is a tank first"
    );
    assert_eq!(
        charnel.portrait_url, None,
        "the roster attaches the portrait"
    );
}

#[test]
fn a_build_below_level_fifty_is_refused_plainly() {
    let eidothea = vault_build(&repo().join("fixtures/import-link/vault/eidothea.frag"));
    let refusal = character(&eidothea).expect_err("level 30");
    assert_eq!(refusal, CharacterError::NotLevelFifty { level: 30 });
    assert_eq!(
        refusal.to_string(),
        "Paragon Radios needs a level 50 build. This one is level 30."
    );
}

#[test]
fn a_set_the_table_does_not_know_is_refused_not_scored_as_nothing() {
    let mut build = skif_build("v4/sojourner_1784025393210.skif");
    build.primary.powers[0].powerset = "blaster/no-such-set".into();
    assert_eq!(
        character(&build),
        Err(CharacterError::UnknownPowerset {
            powerset_id: "blaster/no-such-set".into()
        })
    );
}
