//! A set piece may be picked again into the slot it already occupies.
//!
//! Reported on a level-50 Sentinel: "Slotting the same enhancement in the same slot stopped
//! working." The picker grades a piece against the destination's slots, and the destination it
//! was handed still held the piece — so the piece in the slot being edited read as "already
//! slotted" and refused itself. Re-picking a piece is the only way to change a slotted piece's
//! level, booster or attunement, so every one of those edits was impossible.
//!
//! The rule is asked twice: once for a single click, against the slots with the opened slot
//! emptied (`picker_queue::slots_being_replaced`), and once for a build-wide unique piece, where
//! the destination power's own copy must not be counted a second time. Both are pinned here
//! against the real bundle; the app side that builds the emptied slot list is checked in the app.

use coh_data::slotting_rules::{piece_slottable_now, UniqueScope};
use coh_data::{
    CharacterState, DatasetId, Enhancement, IoSetCatalog, IoSlotting, PowerDatabase, SelectedPower,
};
use std::path::PathBuf;

const POWERSET: &str = "tanker/dark-armor";
const POWER: &str = "Dark_Embrace";
const SET: &str = "unbreakable_guard";

fn homecoming() -> PowerDatabase {
    let path = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../../contract")
        .join(DatasetId::Homecoming.as_str())
        .join("bundle.json.gz");
    let bytes = std::fs::read(&path).unwrap_or_else(|e| panic!("read {path:?}: {e}"));
    PowerDatabase::from_gz_bytes(&bytes).expect("bundle loads")
}

/// Unbreakable Guard's piece `num` as the picker would build it at level 50, un-attuned.
fn piece(catalog: &IoSetCatalog, num: u8) -> Enhancement {
    let set = catalog
        .get(SET)
        .expect("homecoming ships Unbreakable Guard");
    let index = set
        .pieces
        .iter()
        .position(|piece| piece.num == num)
        .unwrap_or_else(|| panic!("{SET} has no piece {num}"));
    Enhancement::io_set(
        SET,
        set.name.clone(),
        index,
        &set.pieces[index],
        set.min_level,
        set.max_level,
        set.attuned_only,
        IoSlotting {
            attuned: false,
            io_level: 50,
            boost: 0,
        },
    )
}

/// Dark Embrace holding what the reporter's power holds: four pieces, the first slot being the
/// one the picker was opened on.
fn build(slots: Vec<Option<Enhancement>>) -> CharacterState {
    let mut state = CharacterState::empty(DatasetId::Homecoming);
    state.secondary.id = Some(POWERSET.to_string());
    let mut power = SelectedPower::picked(POWER, POWERSET, 1);
    power.slots = slots;
    state.secondary.powers.push(power);
    state
}

/// The destination's slots as a placement leaves them — the opened slot emptied, exactly as
/// `picker_queue::slots_being_replaced` hands them to the rule.
fn as_replaced(slots: &[Option<Enhancement>], opened: usize) -> Vec<Option<Enhancement>> {
    let mut cleared = slots.to_vec();
    cleared[opened] = None;
    cleared
}

fn piece_def(catalog: &IoSetCatalog, num: u8) -> &coh_data::IoSetPiece {
    let set = catalog
        .get(SET)
        .expect("homecoming ships Unbreakable Guard");
    set.pieces
        .iter()
        .find(|piece| piece.num == num)
        .unwrap_or_else(|| panic!("{SET} has no piece {num}"))
}

#[test]
fn the_piece_in_the_opened_slot_can_be_picked_again() {
    let db = homecoming();
    let catalog = db
        .io_sets
        .as_ref()
        .expect("homecoming ships an IO set catalog");
    let slots = vec![
        Some(piece(catalog, 1)),
        Some(piece(catalog, 2)),
        Some(piece(catalog, 3)),
        None,
    ];
    let state = build(slots.clone());
    let scope = UniqueScope::Build {
        state: &state,
        catalog,
        destination: (POWERSET, POWER),
    };
    let resistance = piece_def(catalog, 1);

    assert!(
        piece_slottable_now(SET, resistance, &as_replaced(&slots, 0), &scope),
        "Unbreakable Guard's Resistance was refused in the slot already holding it — \
         re-picking a piece is how its level, booster or attunement changes",
    );

    // A piece the power does not hold is offered in that fourth slot — the emptied slot list
    // narrows nothing but the piece being replaced.
    let endurance = piece_def(catalog, 5);
    assert!(
        piece_slottable_now(SET, endurance, &as_replaced(&slots, 3), &scope),
        "Resistance/Endurance/Recharge is slotted nowhere, so it must be offered",
    );
}

#[test]
fn a_second_copy_of_the_same_piece_is_still_refused() {
    let db = homecoming();
    let catalog = db
        .io_sets
        .as_ref()
        .expect("homecoming ships an IO set catalog");
    let slots = vec![Some(piece(catalog, 1)), None, None];
    let state = build(slots.clone());
    let scope = UniqueScope::Build {
        state: &state,
        catalog,
        destination: (POWERSET, POWER),
    };
    let resistance = piece_def(catalog, 1);

    assert!(
        !piece_slottable_now(SET, resistance, &slots, &scope),
        "the game forbids two copies of one set piece in one power, and this one was offered",
    );
    // Opening the SECOND slot changes nothing: the piece is in the first, and the rule is about
    // the power, not the slot.
    assert!(
        !piece_slottable_now(SET, resistance, &as_replaced(&slots, 1), &scope),
        "opening an empty slot offered a piece the power already holds",
    );
}

#[test]
fn a_unique_piece_is_offered_in_the_slot_holding_the_builds_only_copy() {
    let db = homecoming();
    let catalog = db
        .io_sets
        .as_ref()
        .expect("homecoming ships an IO set catalog");
    let slots = vec![Some(piece(catalog, 6)), Some(piece(catalog, 1))];
    let state = build(slots.clone());
    let scope = UniqueScope::Build {
        state: &state,
        catalog,
        destination: (POWERSET, POWER),
    };
    let max_hp = piece_def(catalog, 6);

    assert!(
        piece_slottable_now(SET, max_hp, &as_replaced(&slots, 0), &scope),
        "+7.5% Max HP is a unique piece, and it was refused in the very slot holding the \
         build's only copy — the destination power was counted against itself",
    );

    // Spent anywhere else in the build it is still one per build: Dark Embrace holds it, and
    // Death Shroud is asking.
    let mut elsewhere = CharacterState::empty(DatasetId::Homecoming);
    elsewhere.secondary.id = Some(POWERSET.to_string());
    let mut holder = SelectedPower::picked(POWER, POWERSET, 1);
    holder.slots = vec![Some(piece(catalog, 6))];
    elsewhere.secondary.powers.push(holder);
    let mut other = SelectedPower::picked("Death_Shroud", POWERSET, 2);
    other.slots = vec![None, None];
    elsewhere.secondary.powers.push(other);
    let elsewhere_scope = UniqueScope::Build {
        state: &elsewhere,
        catalog,
        destination: (POWERSET, "Death_Shroud"),
    };
    assert!(
        !piece_slottable_now(SET, max_hp, &[None, None], &elsewhere_scope),
        "a second copy of a unique piece was offered to a build already holding one",
    );
}
