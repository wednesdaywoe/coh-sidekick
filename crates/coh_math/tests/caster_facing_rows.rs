//! The granted row carries the bag's recipient mark (info-panel-revamp-1): a surface can
//! tell a caster-facing row from a foe-facing one without re-reading the atoms.
//!
//! The pair that grades it shares one slot key. Hasten's End Drain is an `Endurance` crash
//! aimed at the caster (target Self, scale −15), folded into `enduranceDrain` with the
//! `toWho: "Self"` stamp the resource fold now carries; Rebirth's Transference drains the
//! FOE through the same key, and its row carries no stamp. The mark is the converter's and
//! the mirror's penalty stamp — absence means "no self mark", not "foe-facing": a buff slot
//! claims what the power adds, and a self-only power's buffs are reader-facing by the
//! power's own targeting, which no row field states.

use coh_data::{DatasetId, PowerDatabase};
use coh_math::enhancement::EnhancementBonuses;
use coh_math::granted::GrantedMagnitude;
use coh_math::totals::GlobalBonuses;
use std::path::PathBuf;

fn load(dataset: DatasetId) -> PowerDatabase {
    let path = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../../contract")
        .join(dataset.as_str())
        .join("bundle.json.gz");
    let bytes = std::fs::read(&path).unwrap_or_else(|e| panic!("read {path:?}: {e}"));
    PowerDatabase::from_gz_bytes(&bytes).unwrap_or_else(|e| panic!("load {dataset:?}: {e}"))
}

fn rows_for(
    db: &PowerDatabase,
    dataset: DatasetId,
    set: &str,
    name: &str,
) -> Vec<GrantedMagnitude> {
    let power = db
        .resolve_power(set, name)
        .unwrap_or_else(|| panic!("{set}/{name} resolved"));
    coh_math::granted::resolve_granted_magnitudes(
        power,
        power,
        "blaster",
        50,
        &EnhancementBonuses::default(),
        &GlobalBonuses::default(),
        db,
        None,
        dataset,
    )
}

fn row<'a>(rows: &'a [GrantedMagnitude], key: &str) -> &'a GrantedMagnitude {
    rows.iter()
        .find(|m| m.row_key == key)
        .unwrap_or_else(|| panic!("no {key} row among {rows:?}"))
}

/// Hasten's End Drain: the caster's own crash, marked. The +Recharge buff beside it carries
/// no recipient mark — the stamp is the penalty mark, and a buff slot states what the power
/// adds, to whom the power's own targeting answers.
#[test]
fn hastens_end_drain_is_marked_the_casters_own() {
    let db = load(DatasetId::Homecoming);
    let rows = rows_for(&db, DatasetId::Homecoming, "speed", "Hasten");

    let drain = row(&rows, "enduranceDrain");
    assert!(
        drain.caster_facing,
        "End Drain (-Endurance, target Self) is the caster's own crash"
    );

    let recharge = row(&rows, "rechargeBuff");
    assert!(
        !recharge.caster_facing,
        "a buff slot carries no recipient mark: {}",
        recharge.label
    );
}

/// The same slot key aimed elsewhere: Transference drains the foe (the end_mod_display pin's
/// power), and its row carries no stamp.
#[test]
fn a_foe_facing_drain_carries_no_mark() {
    let db = load(DatasetId::Rebirth);
    let rows = rows_for(
        &db,
        DatasetId::Rebirth,
        "guardian/energy-composition",
        "Transference",
    );
    let drain = row(&rows, "enduranceDrain");
    assert!(
        !drain.caster_facing,
        "Transference's drain lands on the foe: {}",
        drain.label
    );
}

/// The by-type penalty family reads its mark per entry: Bio Armor's Offensive Adaptation is
/// the self-directed −Res the converter stamps `toWho: "Self"` on, and the collapsed row's
/// mark follows the same authored entry its number comes from.
#[test]
fn a_self_marked_res_penalty_row_is_marked() {
    let db = load(DatasetId::Homecoming);
    let rows = rows_for(
        &db,
        DatasetId::Homecoming,
        "brute/bio-armor",
        "Offensive_Adaptation",
    );
    let res = row(&rows, "resistanceDebuff");
    assert!(
        res.caster_facing,
        "Offensive Adaptation's -Res is the caster's own penalty: {}",
        res.label
    );
}
