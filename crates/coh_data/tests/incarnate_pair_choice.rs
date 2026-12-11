//! A Very Rare's six Rare pairs: enumerated, selectable, and the craft tree
//! descends through the chosen one — falling back to the same-branch default
//! when no pair is stored or the stored pair matches no recipe.

use coh_data::{CraftNode, IncarnateSlotCatalog, PowerDatabase};
use std::path::PathBuf;

fn homecoming() -> PowerDatabase {
    let path =
        PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../contract/homecoming/bundle.json.gz");
    let bytes = std::fs::read(&path).unwrap_or_else(|e| panic!("read {path:?}: {e}"));
    PowerDatabase::from_gz_bytes(&bytes).expect("bundle loads")
}

const PARAGON: &str = "Incarnate.Alpha.Cardiac_Core_Paragon";
const TOTAL_CORE: &str = "Cardiac_Total_Core_Revamp";
const PARTIAL_CORE: &str = "Cardiac_Partial_Core_Revamp";
const TOTAL_RADIAL: &str = "Cardiac_Total_Radial_Revamp";
const PARTIAL_RADIAL: &str = "Cardiac_Partial_Radial_Revamp";

fn alpha(db: &PowerDatabase) -> IncarnateSlotCatalog {
    db.incarnate_catalog
        .slot("alpha")
        .expect("alpha slot")
        .clone()
}

/// The two consumed Rares at a tree's root, as sorted internal names.
fn root_children(tree: &CraftNode) -> Vec<String> {
    let mut names: Vec<String> = tree
        .children
        .iter()
        .map(|c| c.power.rsplit('.').next().unwrap_or(&c.power).to_string())
        .collect();
    names.sort();
    names
}

#[test]
fn a_very_rare_enumerates_six_pairs() {
    let db = homecoming();
    let pairs = db.incarnate_crafting.pair_variants(PARAGON);
    assert_eq!(pairs.len(), 6, "{pairs:?}");
    for pair in &pairs {
        assert_ne!(pair[0], pair[1], "a pair of one Rare: {pair:?}");
        assert!(pair[0] < pair[1], "pair not sorted: {pair:?}");
    }
    let mut sorted = pairs.clone();
    sorted.sort();
    sorted.dedup();
    assert_eq!(pairs, sorted, "pair list not canonical");
}

#[test]
fn the_default_tree_takes_the_same_branch_pair() {
    let db = homecoming();
    let slot = alpha(&db);
    let tree = db
        .incarnate_crafting
        .craft_tree(&slot, PARAGON, None)
        .expect("tree");
    assert_eq!(
        root_children(&tree),
        vec![PARTIAL_CORE.to_string(), TOTAL_CORE.to_string()]
    );
}

#[test]
fn a_chosen_pair_selects_its_recipe() {
    let db = homecoming();
    let slot = alpha(&db);
    // A cross-branch pair: Total Core + Partial Radial.
    let pair = vec![TOTAL_CORE.to_string(), PARTIAL_RADIAL.to_string()];
    let tree = db
        .incarnate_crafting
        .craft_tree(&slot, PARAGON, Some(&pair))
        .expect("tree");
    assert_eq!(
        root_children(&tree),
        vec![PARTIAL_RADIAL.to_string(), TOTAL_CORE.to_string()]
    );
}

#[test]
fn an_unmatched_pair_falls_back_to_the_default() {
    let db = homecoming();
    let slot = alpha(&db);
    // Not one of the six pairs (a Common and an Uncommon) — same-branch default.
    let pair = vec![
        "Cardiac_Boost".to_string(),
        "Cardiac_Core_Boost".to_string(),
    ];
    let tree = db
        .incarnate_crafting
        .craft_tree(&slot, PARAGON, Some(&pair))
        .expect("tree");
    assert_eq!(
        root_children(&tree),
        vec![PARTIAL_CORE.to_string(), TOTAL_CORE.to_string()]
    );
}

#[test]
fn the_same_branch_default_follows_the_goals_branch() {
    let db = homecoming();
    let slot = alpha(&db);
    // Radial Paragon's own-branch pair is the two Radial Rares, not the Core ones.
    let tree = db
        .incarnate_crafting
        .craft_tree(&slot, "Incarnate.Alpha.Cardiac_Radial_Paragon", None)
        .expect("tree");
    assert_eq!(
        root_children(&tree),
        vec![PARTIAL_RADIAL.to_string(), TOTAL_RADIAL.to_string()]
    );
}

#[test]
fn a_lower_tier_has_no_pair_choice() {
    let db = homecoming();
    // A Rare is crafted from one Uncommon — no pair to choose.
    let pairs = db
        .incarnate_crafting
        .pair_variants("Incarnate.Alpha.Cardiac_Total_Core_Revamp");
    assert!(pairs.is_empty(), "{pairs:?}");
}

#[test]
fn the_default_pair_is_the_same_branch_pair() {
    let db = homecoming();
    let slot = alpha(&db);
    // Core Paragon's own-branch pair: the two Core Rares, sorted.
    let default = db
        .incarnate_crafting
        .default_pair(&slot, PARAGON)
        .expect("default pair");
    let mut names = vec![default[0].clone(), default[1].clone()];
    names.sort();
    assert_eq!(
        names,
        vec![PARTIAL_CORE.to_string(), TOTAL_CORE.to_string()]
    );
    // The default is one of the six enumerated pairs, so the cycler can locate it.
    let pairs = db.incarnate_crafting.pair_variants(PARAGON);
    assert!(
        pairs.iter().any(|p| p.as_slice() == &default),
        "default {default:?} not among {pairs:?}"
    );
}

#[test]
fn the_default_pair_follows_the_goals_branch() {
    let db = homecoming();
    let slot = alpha(&db);
    // Radial Paragon's own-branch pair is the two Radial Rares, not the Core ones.
    let default = db
        .incarnate_crafting
        .default_pair(&slot, "Incarnate.Alpha.Cardiac_Radial_Paragon")
        .expect("default pair");
    let mut names = vec![default[0].clone(), default[1].clone()];
    names.sort();
    assert_eq!(
        names,
        vec![PARTIAL_RADIAL.to_string(), TOTAL_RADIAL.to_string()]
    );
}

#[test]
fn path_to_follows_the_chosen_pair() {
    let db = homecoming();
    let slot = alpha(&db);
    let tree = slot
        .trees()
        .into_iter()
        .find(|t| {
            t.powers
                .iter()
                .any(|p| p.internal_name.eq_ignore_ascii_case("Cardiac_Core_Paragon"))
        })
        .expect("Cardiac tree");
    let paragon = tree
        .powers
        .iter()
        .copied()
        .find(|p| p.internal_name.eq_ignore_ascii_case("Cardiac_Core_Paragon"))
        .expect("paragon");

    // No pair: the same-branch default — the two Core Rares on the ladder.
    let default_path: Vec<String> = tree
        .path_to(paragon, None)
        .iter()
        .map(|p| p.internal_name.clone())
        .collect();
    assert!(
        default_path.contains(&TOTAL_CORE.to_string()),
        "{default_path:?}"
    );
    assert!(
        default_path.contains(&PARTIAL_CORE.to_string()),
        "{default_path:?}"
    );

    // A cross-branch pair: the ladder roots through those two Rares instead.
    let pair = vec![TOTAL_CORE.to_string(), PARTIAL_RADIAL.to_string()];
    let chosen_path: Vec<String> = tree
        .path_to(paragon, Some(&pair))
        .iter()
        .map(|p| p.internal_name.clone())
        .collect();
    assert!(
        chosen_path.contains(&TOTAL_CORE.to_string()),
        "{chosen_path:?}"
    );
    assert!(
        chosen_path.contains(&PARTIAL_RADIAL.to_string()),
        "{chosen_path:?}"
    );
    // The Core Partial Rare drops off the path once the pair changes.
    assert!(
        !chosen_path.contains(&PARTIAL_CORE.to_string()),
        "{chosen_path:?}"
    );
}
