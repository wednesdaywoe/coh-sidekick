//! Moving a slot, enhancement and all, from one power to another — what Mids users do by
//! dragging a slot across, and what the beta reached through a slot's right-click menu.
//!
//! One function decides every move ([`trial_move`]): it runs the move on a copy of the build and
//! either hands back the moved build with the level the slot lands at, or names why the game
//! would not allow it. The drag preview, the picker's Move this slot route and the commit all go
//! through it, so what the preview promises is what a release writes.
//!
//! The slot carries its enhancement, and a destination that cannot hold it still takes the slot
//! with the enhancement off, named in the description before the release commits it (slot-move-4).
//! The slot keeps the level it was earned at wherever its new power is taken by then: every
//! other slot is pinned first, so the grant it leaves is the one it takes up again.

use crate::archetype_convert::fits;
use crate::naming;
use crate::panels::powers::slot_room;
use crate::shell::{Db, PowerRef};
use crate::view::power_view::resolve_power_def;
use coh_data::slot_levels::{self, SlotCategory};
use coh_data::{CharacterState, Enhancement, EnhancementKind, LevelingSchedule, SelectedPower};
use std::fmt;

/// One slot of one picked power, by its position in [`SelectedPower::slots`].
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct SlotRef {
    pub power: PowerRef,
    pub index: usize,
}

/// Why a slot cannot move to a power, worded for the label beside the pointer.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum SlotMoveRefusal {
    /// The build holds no such slot (a stale reference).
    NoSuchSlot,
    /// Index 0 comes with the pick and leaves only with it.
    FreeSlot {
        power: String,
    },
    /// A trailing slot the game grants with the power (Rebirth's Health and Stamina).
    GrantedSlot {
        power: String,
    },
    SamePower,
    NoSuchPower,
    TakesNoEnhancements {
        power: String,
    },
    Full {
        power: String,
    },
    /// Level Up mode refuses a slot placed before its power is taken, as adding one does.
    BeforePick {
        level: Option<u8>,
        power: String,
        pick: u8,
    },
}

impl fmt::Display for SlotMoveRefusal {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::NoSuchSlot => write!(f, "That slot is no longer in the build"),
            Self::FreeSlot { power } => {
                write!(f, "{power}'s first slot comes with the power, so it can't move")
            }
            Self::GrantedSlot { power } => {
                write!(f, "This slot is granted with {power}, so it can't move")
            }
            Self::SamePower => write!(f, "The slot is already on this power"),
            Self::NoSuchPower => write!(f, "That power is no longer in the build"),
            Self::TakesNoEnhancements { power } => write!(f, "{power} takes no enhancements"),
            Self::Full { power } => write!(f, "{power} already has all the slots it can take"),
            Self::BeforePick {
                level: Some(level),
                power,
                pick,
            } => write!(
                f,
                "In Level Up mode the slot would land at level {level}, before {power} is taken at {pick}"
            ),
            Self::BeforePick {
                level: None, power, ..
            } => write!(
                f,
                "In Level Up mode there's no slot level left for {power} to take it at"
            ),
        }
    }
}

/// A move the game allows: the build after it, and where the slot landed.
#[derive(Clone, Debug)]
pub(crate) struct SlotMove {
    pub build: CharacterState,
    /// The level the slot is earned at on its new power; `None` without a schedule, or when the
    /// schedule has no grant left for it (drawn as unplaced, as any such slot is).
    pub level: Option<u8>,
    pub to_name: String,
    /// The enhancement's name, when the slot holds one.
    pub piece: Option<String>,
    /// The piece that comes off because the destination cannot hold it, or already holds that
    /// set piece; `None` when the slot arrives with whatever it carried.
    pub dropped: Option<String>,
}

impl SlotMove {
    /// What release does, for the label beside the pointer.
    pub fn describe(&self) -> String {
        let what = match &self.dropped {
            Some(_) => "the slot",
            None => self.piece.as_deref().unwrap_or("the empty slot"),
        };
        let base = match self.level {
            Some(level) => format!("Move {what} to {}, slot at level {level}", self.to_name),
            None => format!("Move {what} to {}", self.to_name),
        };
        match &self.dropped {
            Some(piece) => format!("{base}; {piece} comes off"),
            None => base,
        }
    }
}

/// A piece as the move's label names it: a set piece with its set, so "Damage/Recharge" says
/// which of a dozen sets it is.
pub(crate) fn piece_label(piece: &Enhancement) -> String {
    let name = naming::enhancement_name(piece);
    match &piece.kind {
        EnhancementKind::IoSet { set_name, .. } if !set_name.is_empty() => {
            format!("{set_name}: {name}")
        }
        _ => name.to_string(),
    }
}

fn power_name(database: &Db, power: &PowerRef) -> String {
    resolve_power_def(database, &power.powerset_id, &power.power)
        .map_or_else(|| power.power.clone(), |def| def.name.clone())
}

/// The slot index a new user slot takes on `power`: the end of the user band, ahead of the
/// trailing inherent auto-slots — where [`crate::panels::powers::add_slot_to_power`] puts one.
fn user_band_end(power: &SelectedPower) -> usize {
    power
        .slots
        .len()
        .saturating_sub(power.inherent_slot_count as usize)
        .max(1)
}

/// Run moving `from` onto `to` against a copy of `state`, returning the moved build or why the
/// game would not allow it. `level_up` is Level Up mode, which refuses a slot landing before its
/// destination is taken.
pub(crate) fn trial_move(
    state: &CharacterState,
    database: &Db,
    leveling: Option<&LevelingSchedule>,
    level_up: bool,
    from: &SlotRef,
    to: &PowerRef,
) -> Result<SlotMove, SlotMoveRefusal> {
    let from_name = power_name(database, &from.power);
    let to_name = power_name(database, to);
    let source = state
        .selected_power(&from.power.powerset_id, &from.power.power)
        .filter(|power| from.index < power.slots.len())
        .ok_or(SlotMoveRefusal::NoSuchSlot)?;
    if from.index == 0 {
        return Err(SlotMoveRefusal::FreeSlot { power: from_name });
    }
    if from.index >= user_band_end(source) {
        return Err(SlotMoveRefusal::GrantedSlot { power: from_name });
    }
    if *to == from.power {
        return Err(SlotMoveRefusal::SamePower);
    }
    let destination = state
        .selected_power(&to.powerset_id, &to.power)
        .ok_or(SlotMoveRefusal::NoSuchPower)?;
    let to_def = resolve_power_def(database, &to.powerset_id, &to.power);
    if to_def.is_some_and(|def| !def.accepts_enhancements()) {
        return Err(SlotMoveRefusal::TakesNoEnhancements { power: to_name });
    }
    // A move spends no budget, so only the destination's own room counts.
    let (room, _) = slot_room(to_def, destination, Some(usize::MAX), 0);
    if room == 0 {
        return Err(SlotMoveRefusal::Full { power: to_name });
    }

    let piece = source.slots[from.index].clone();
    // The destination keeps only what it can hold: a piece it refuses, or a copy of a set
    // piece it already wears, comes off rather than refusing the move (slot-move-4).
    let dropped = piece.as_ref().filter(|piece| {
        to_def.is_some_and(|def| {
            !fits(
                piece,
                def,
                database.io_sets.as_ref(),
                database.enhancements.as_ref(),
            )
        }) || matches!(&piece.kind, EnhancementKind::IoSet { set_id, piece_num, .. }
            if destination.slots.iter().flatten().any(|held| matches!(&held.kind,
                EnhancementKind::IoSet { set_id: s, piece_num: n, .. } if s == set_id && n == piece_num)))
    }).map(piece_label);
    let carried = dropped.as_ref().map_or_else(|| piece.clone(), |_| None);

    let (Some(from_category), Some(to_category)) = (
        SlotCategory::of(state, &from.power.powerset_id, &from.power.power),
        SlotCategory::of(state, &to.powerset_id, &to.power),
    ) else {
        return Err(SlotMoveRefusal::NoSuchSlot);
    };
    let pick = destination.level;

    let mut build = state.clone();
    // Pin every other slot first, so the move re-houses nothing but the slot that moved: the
    // grant it leaves behind is then the one it takes up again, so it keeps its level wherever
    // its new power is taken by then.
    if let Some(schedule) = leveling {
        slot_levels::freeze(schedule, &mut build);
    }
    if let Some(power) = build.selected_power_mut(&from.power.powerset_id, &from.power.power) {
        power.slots.remove(from.index);
    }
    slot_levels::forget_removed_slot(&mut build, from_category, &from.power.power, from.index);
    let Some(power) = build.selected_power_mut(&to.powerset_id, &to.power) else {
        return Err(SlotMoveRefusal::NoSuchPower);
    };
    let index = user_band_end(power);
    power.slots.insert(index, carried);
    slot_levels::record_added_slot(&mut build, to_category, &to.power, index, None);

    let landed = leveling.and_then(|schedule| {
        let levels = slot_levels::slot_levels(schedule, &build);
        let moved = build.selected_power(&to.powerset_id, &to.power)?;
        slot_levels::levels_of(&levels, &build, moved).map(<[Option<u8>]>::to_vec)
    });
    let level = landed
        .as_ref()
        .and_then(|levels| levels.get(index).copied().flatten());
    // Appended, the slot sits after every other one; sort it into level order, so a slot earned
    // at 7 does not read 6, 15, 17, 7 on its new power. Pinned first, so the slide re-houses
    // nothing.
    if let (Some(schedule), Some(levels), Some(level)) = (leveling, &landed, level) {
        let target = (1..index)
            .find(|&slot| levels[slot].is_some_and(|other| other > level))
            .unwrap_or(index);
        if target < index {
            slot_levels::freeze(schedule, &mut build);
            if let Some(power) = build.selected_power_mut(&to.powerset_id, &to.power) {
                power.slots[target..=index].rotate_right(1);
            }
            slot_levels::reorder_slot(&mut build, to_category, &to.power, index, target);
        }
    }
    if level_up && level.is_none_or(|level| level < pick.max(1)) {
        return Err(SlotMoveRefusal::BeforePick {
            level,
            power: to_name,
            pick,
        });
    }
    Ok(SlotMove {
        build,
        level,
        to_name,
        piece: piece.as_ref().map(piece_label),
        dropped,
    })
}

/// Commit moving `from` onto `to` into `state`, returning the level the slot landed at; a move
/// the game would not allow leaves `state` untouched and says why.
pub(crate) fn move_slot(
    state: &mut CharacterState,
    database: &Db,
    leveling: Option<&LevelingSchedule>,
    level_up: bool,
    from: &SlotRef,
    to: &PowerRef,
) -> Result<Option<u8>, SlotMoveRefusal> {
    let moved = trial_move(state, database, leveling, level_up, from, to)?;
    *state = moved.build;
    Ok(moved.level)
}

#[cfg(test)]
mod tests {
    use super::*;
    use coh_data::{DatasetId, PowerDatabase};
    use std::path::PathBuf;

    fn homecoming() -> Db {
        let path = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("../../contract/homecoming/bundle.json.gz");
        let bytes = std::fs::read(&path).expect("bundle reads");
        Db(std::sync::Arc::new(
            PowerDatabase::from_gz_bytes(&bytes).expect("bundle loads"),
        ))
    }

    /// A real level-50 Blaster, read the way File ▸ Open reads it.
    fn sisterachlys(database: &Db) -> CharacterState {
        let text = std::fs::read_to_string(
            PathBuf::from(env!("CARGO_MANIFEST_DIR"))
                .join("../../fixtures/buildsave/homecoming/sisterachlys.txt"),
        )
        .expect("fixture reads");
        crate::build_file::decode_import(&text, database, DatasetId::Homecoming)
            .expect("fixture decodes")
            .build
    }

    fn find(state: &CharacterState, database: &Db, name: &str) -> PowerRef {
        state
            .all_selected()
            .find(|power| {
                power.internal_name == name
                    || resolve_power_def(database, &power.powerset, &power.internal_name)
                        .is_some_and(|def| def.name == name)
            })
            .map(|power| PowerRef {
                powerset_id: power.powerset.clone(),
                power: power.internal_name.clone(),
            })
            .unwrap_or_else(|| panic!("{name} is in the build"))
    }

    fn slots(state: &CharacterState, power: &PowerRef) -> Vec<Option<String>> {
        state
            .selected_power(&power.powerset_id, &power.power)
            .unwrap()
            .slots
            .iter()
            .map(|slot| slot.as_ref().map(|piece| piece.name.clone()))
            .collect()
    }

    fn schedule(database: &Db) -> &LevelingSchedule {
        database
            .leveling_schedule
            .as_ref()
            .expect("homecoming has a schedule")
    }

    fn emptied(state: &CharacterState, power: &PowerRef, index: usize) -> CharacterState {
        let mut copy = state.clone();
        copy.selected_power_mut(&power.powerset_id, &power.power)
            .unwrap()
            .slots[index] = None;
        copy
    }

    // The fixture's facts these tests lean on (read 2026-12-01): Hailstones (taken at 1) holds
    // six slots earned at 1, 5, 5, 7, 7, 9, filled with Blaster archetype set pieces; Gust (2)
    // and Tactics (49) hold one slot each; Storm Cell (6) holds five; Chain Lightning holds six,
    // its cap; Double Jump takes no enhancements.

    #[test]
    fn a_moved_slot_takes_its_enhancement_and_its_level() {
        let database = homecoming();
        let state = sisterachlys(&database);
        let leveling = Some(schedule(&database));
        let schedule = schedule(&database);
        let hailstones = find(&state, &database, "Hailstones");
        let gust = find(&state, &database, "Gust");
        let from = SlotRef {
            power: hailstones.clone(),
            index: 1,
        };
        let piece = slots(&state, &hailstones)[1]
            .clone()
            .expect("a filled slot");

        let moved = trial_move(&state, &database, leveling, false, &from, &gust).unwrap();
        assert_eq!(
            slots(&moved.build, &gust),
            vec![slots(&state, &gust)[0].clone(), Some(piece)]
        );
        assert_eq!(slots(&moved.build, &hailstones).len(), 5);
        assert_eq!(
            moved.level,
            Some(5),
            "the slot keeps the level it was earned at"
        );
        assert!(moved
            .describe()
            .starts_with("Move Superior Defiant Barrage: "));
        assert!(moved.describe().ends_with(" to Gust, slot at level 5"));

        // No other power's slots change level.
        let before = slot_levels::slot_levels(schedule, &state);
        let after = slot_levels::slot_levels(schedule, &moved.build);
        for power in state.all_selected() {
            if power.internal_name == hailstones.power || power.internal_name == gust.power {
                continue;
            }
            let same = moved
                .build
                .selected_power(&power.powerset, &power.internal_name)
                .unwrap();
            assert_eq!(
                slot_levels::levels_of(&before, &state, power),
                slot_levels::levels_of(&after, &moved.build, same),
                "{} kept its slot levels",
                power.internal_name
            );
        }

        // The commit writes exactly what the trial promised.
        let mut committed = state.clone();
        assert_eq!(
            move_slot(&mut committed, &database, leveling, false, &from, &gust),
            Ok(moved.level)
        );
        assert_eq!(slots(&committed, &gust), slots(&moved.build, &gust));
    }

    #[test]
    fn every_moved_slot_keeps_the_level_it_showed() {
        // Every user slot in the build, emptied and moved to Gust (taken at 2), with a spare
        // grant at 9 left free by taking Hailstones' last slot off, so a slot could drift to it.
        let database = homecoming();
        let leveling = Some(schedule(&database));
        let schedule = schedule(&database);
        let mut state = sisterachlys(&database);
        let hailstones = find(&state, &database, "Hailstones");
        state
            .selected_power_mut(&hailstones.powerset_id, &hailstones.power)
            .unwrap()
            .slots
            .pop();
        let gust = find(&state, &database, "Gust");
        let shown = slot_levels::slot_levels(schedule, &state);
        let mut moves = 0;
        for power in state.all_selected() {
            let address = PowerRef {
                powerset_id: power.powerset.clone(),
                power: power.internal_name.clone(),
            };
            let levels = slot_levels::levels_of(&shown, &state, power).unwrap();
            for (index, level) in levels.iter().enumerate().skip(1) {
                let from = SlotRef {
                    power: address.clone(),
                    index,
                };
                let state = emptied(&state, &address, index);
                let Ok(moved) = trial_move(&state, &database, leveling, false, &from, &gust) else {
                    continue;
                };
                moves += 1;
                assert_eq!(
                    moved.level, *level,
                    "{}[{index}] moved off its level",
                    power.internal_name
                );
            }
        }
        assert!(moves > 50, "only {moves} moves ran");
    }

    #[test]
    fn a_slot_never_lands_before_its_new_power_is_taken_when_a_later_level_is_free() {
        // Storm Cell is taken at 6, so the level-5 slot cannot stay at 5 there.
        let database = homecoming();
        let state = sisterachlys(&database);
        let leveling = Some(schedule(&database));
        let schedule = schedule(&database);
        let from = SlotRef {
            power: find(&state, &database, "Hailstones"),
            index: 1,
        };
        let storm_cell = find(&state, &database, "Storm Cell");
        let piece = slots(&state, &from.power)[1].clone();
        let moved = trial_move(&state, &database, leveling, true, &from, &storm_cell).unwrap();
        assert!(
            moved.level.is_some_and(|level| level >= 6),
            "{:?}",
            moved.level
        );
        // It sits in level order on its new power, not appended after the 17s.
        let levels = slot_levels::slot_levels(schedule, &moved.build);
        let storm = moved
            .build
            .selected_power(&storm_cell.powerset_id, &storm_cell.power)
            .unwrap();
        let storm_levels: Vec<u8> = slot_levels::levels_of(&levels, &moved.build, storm)
            .unwrap()
            .iter()
            .map(|level| level.unwrap())
            .collect();
        let mut sorted = storm_levels.clone();
        sorted.sort_unstable();
        assert_eq!(storm_levels, sorted);
        let at = storm_levels
            .iter()
            .position(|&l| Some(l) == moved.level)
            .unwrap();
        assert_eq!(
            slots(&moved.build, &storm_cell)[at],
            piece,
            "the piece sits with its level"
        );
    }

    #[test]
    fn the_moves_the_game_does_not_allow_are_refused_and_say_why() {
        let database = homecoming();
        let state = sisterachlys(&database);
        let leveling = Some(schedule(&database));
        let hailstones = find(&state, &database, "Hailstones");
        let gust = find(&state, &database, "Gust");
        let slot = |power: &PowerRef, index| SlotRef {
            power: power.clone(),
            index,
        };
        let refusal = |state: &CharacterState, from: &SlotRef, to: &str| {
            let to = find(state, &database, to);
            trial_move(state, &database, leveling, false, from, &to).unwrap_err()
        };
        let second = slot(&hailstones, 1);

        assert!(matches!(
            refusal(&state, &slot(&hailstones, 0), "Gust"),
            SlotMoveRefusal::FreeSlot { .. }
        ));
        assert_eq!(
            refusal(&state, &second, "Hailstones"),
            SlotMoveRefusal::SamePower
        );
        assert!(matches!(
            refusal(&state, &second, "Chain Lightning"),
            SlotMoveRefusal::Full { .. }
        ));
        assert!(matches!(
            refusal(&emptied(&state, &hailstones, 1), &second, "Double Jump"),
            SlotMoveRefusal::TakesNoEnhancements { .. }
        ));

        // A trailing slot the game grants with the power stays where the game put it.
        let mut granted = state.clone();
        let power = granted
            .selected_power_mut(&gust.powerset_id, &gust.power)
            .unwrap();
        power.slots.push(None);
        power.inherent_slot_count = 1;
        assert!(matches!(
            refusal(&granted, &slot(&gust, 1), "Storm Cell"),
            SlotMoveRefusal::GrantedSlot { .. }
        ));
    }

    #[test]
    fn a_slot_the_destination_cannot_hold_moves_empty_and_says_so() {
        // Tactics takes no Blaster piece and Gust can be wearing a copy of the very set piece:
        // both destinations take the slot and let the enhancement come off (slot-move-4).
        let database = homecoming();
        let state = sisterachlys(&database);
        let leveling = Some(schedule(&database));
        let hailstones = find(&state, &database, "Hailstones");
        let gust = find(&state, &database, "Gust");
        let tactics = find(&state, &database, "Tactics");
        let from = SlotRef {
            power: hailstones.clone(),
            index: 1,
        };
        let piece = state
            .selected_power(&hailstones.powerset_id, &hailstones.power)
            .unwrap()
            .slots[1]
            .clone()
            .expect("a filled slot");
        let label = piece_label(&piece);

        // A piece the destination's own slots refuse.
        let moved = trial_move(&state, &database, leveling, false, &from, &tactics).unwrap();
        assert_eq!(moved.dropped.as_deref(), Some(label.as_str()));
        assert_eq!(
            slots(&moved.build, &tactics).last(),
            Some(&None),
            "the slot lands empty"
        );
        assert_eq!(slots(&moved.build, &hailstones).len(), 5);
        assert!(moved.describe().starts_with("Move the slot to Tactics"));
        assert!(moved.describe().ends_with(&format!("{label} comes off")));

        // The commit writes the empty slot the preview promised.
        let mut committed = state.clone();
        move_slot(&mut committed, &database, leveling, false, &from, &tactics).unwrap();
        assert_eq!(slots(&committed, &tactics), slots(&moved.build, &tactics));

        // A duplicate set piece: Gust wears a copy of it already.
        let mut holds = state.clone();
        holds
            .selected_power_mut(&gust.powerset_id, &gust.power)
            .unwrap()
            .slots[0] = Some(piece.clone());
        let moved = trial_move(&holds, &database, leveling, false, &from, &gust).unwrap();
        assert_eq!(moved.dropped.as_deref(), Some(label.as_str()));
        assert_eq!(
            slots(&moved.build, &gust),
            vec![Some(piece.name.clone()), None],
            "Gust keeps its own copy and takes the slot empty"
        );

        // A destination that can hold the piece never drops it.
        let kept = trial_move(&state, &database, leveling, false, &from, &gust).unwrap();
        assert_eq!(kept.dropped, None);
        assert_eq!(
            slots(&kept.build, &gust).last(),
            Some(&Some(piece.name.clone())),
            "the destination keeps the piece"
        );
    }

    #[test]
    fn level_up_mode_refuses_a_slot_with_no_level_at_or_after_its_new_power() {
        // Levelling up at 49: Tactics is taken at 49 and no slot grant is left from there up to
        // the character's level, so the slot has nowhere to land at or after the pick. Snow
        // Storm (taken at 41) still has a level to take it at.
        let database = homecoming();
        let leveling = Some(schedule(&database));
        let mut state = sisterachlys(&database);
        state.level = 49;
        let hailstones = find(&state, &database, "Hailstones");
        let state = emptied(&state, &hailstones, 1);
        let from = SlotRef {
            power: hailstones,
            index: 1,
        };
        let tactics = find(&state, &database, "Tactics");
        let refused = trial_move(&state, &database, leveling, true, &from, &tactics).unwrap_err();
        assert_eq!(
            refused,
            SlotMoveRefusal::BeforePick {
                level: None,
                power: "Tactics".into(),
                pick: 49
            }
        );
        let snow_storm = find(&state, &database, "Snow Storm");
        let placed = trial_move(&state, &database, leveling, true, &from, &snow_storm).unwrap();
        assert!(
            placed.level.is_some_and(|level| level >= 41),
            "{:?}",
            placed.level
        );
        // Outside Level Up mode a respec places it anyway, as adding a slot does.
        assert!(trial_move(&state, &database, leveling, false, &from, &tactics).is_ok());
    }
}
