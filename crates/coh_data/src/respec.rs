//! The respec helper: a loaded build as a reconstruction order.
//!
//! Mids' Respec Helper (Brief and Detailed) lists, level by level, the powers to take and
//! every slot grant with its target power — the sequence a respec replays. This module
//! computes the same sequence from the build itself: takes from each pick's grant level,
//! grants from [`crate::slot_levels::slot_levels`]. Read-only: nothing here mutates the
//! build.

use crate::character::{CharacterState, Enhancement, SelectedPower};
use crate::leveling_schedule::LevelingSchedule;
use crate::slot_levels::{levels_of, slot_levels};

/// One step of a respec: a power to take, or a slot grant landing on a power already taken.
#[derive(Clone, Debug, PartialEq)]
pub enum RespecStep {
    /// A power to take at this level. `piece` is the enhancement in its free base slot
    /// (slot 0), for the detailed rendering; `None` when the base slot is empty.
    Take {
        level: u8,
        powerset: String,
        internal_name: String,
        piece: Option<Enhancement>,
    },
    /// A slot grant landing on a power already taken. `slot` is the slot index the grant
    /// fills; `piece` is the enhancement slotted there, or `None` when the slot is empty.
    Grant {
        level: u8,
        powerset: String,
        internal_name: String,
        slot: usize,
        piece: Option<Enhancement>,
    },
}

/// The respec order for a build, up to `target`: every pick taken at or below the target in
/// level order, and every slot grant at or below it with the power it lands on. Within a
/// level, takes come first in pick order, then grants in pick order by slot index.
pub fn respec_steps(
    schedule: &LevelingSchedule,
    state: &CharacterState,
    target: u8,
) -> Vec<RespecStep> {
    let levels = slot_levels(schedule, state);
    let mut takes: Vec<&SelectedPower> = state
        .all_selected()
        .filter(|pick| pick_level(pick) <= target)
        .collect();
    takes.sort_by_key(|pick| pick_level(pick)); // stable: all_selected order within a level

    let mut steps: Vec<RespecStep> = Vec::new();
    for pick in &takes {
        steps.push(RespecStep::Take {
            level: pick_level(pick),
            powerset: pick.powerset.clone(),
            internal_name: pick.internal_name.clone(),
            piece: pick.slots.first().cloned().flatten(),
        });
    }
    for pick in state.all_selected() {
        let Some(levels) = levels_of(&levels, state, pick) else {
            continue;
        };
        // The free base slot rides with the take; the trailing inherent auto-slots are
        // granted by the game, not slotted by the player. Grants live between them.
        let band_end = pick
            .slots
            .len()
            .saturating_sub(usize::from(pick.inherent_slot_count));
        for (index, grant) in levels
            .iter()
            .enumerate()
            .skip(1)
            .take(band_end.saturating_sub(1))
        {
            let Some(grant) = grant else {
                continue;
            };
            if *grant > target {
                continue;
            }
            steps.push(RespecStep::Grant {
                level: *grant,
                powerset: pick.powerset.clone(),
                internal_name: pick.internal_name.clone(),
                slot: index,
                piece: pick.slots.get(index).cloned().flatten(),
            });
        }
    }
    // Stable: keeps the take order and the grant order inside each level.
    steps.sort_by_key(|step| match step {
        RespecStep::Take { level, .. } => (*level, 0),
        RespecStep::Grant { level, .. } => (*level, 1),
    });
    steps
}

/// The level a pick is taken at. Auto-granted inherents carry `0` ("unset"), which the game
/// treats as present from level 1.
fn pick_level(power: &SelectedPower) -> u8 {
    power.level.max(1)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::character::PowersetSelection;
    use crate::DatasetId;
    use std::collections::BTreeMap;

    fn schedule(grants: &[(u8, u32)]) -> LevelingSchedule {
        LevelingSchedule {
            dataset: "test".into(),
            slot_grants: grants.iter().copied().collect(),
            total_slots: grants.iter().map(|(_, n)| n).sum(),
            power_picks: [(1, 2)].into_iter().collect(),
            max_power_picks: 2,
            pool_unlock_level: 4,
            max_power_pools: 4,
            epic_pool_level: 35,
            auto_granted_slot_levels: BTreeMap::new(),
        }
    }

    fn power(name: &str, level: u8, slots: usize) -> SelectedPower {
        let mut power = SelectedPower::picked(name, "Primary.Set", level);
        power.slots = vec![None; slots];
        power
    }

    fn build(powers: Vec<SelectedPower>) -> CharacterState {
        let mut state = CharacterState::empty(DatasetId::Homecoming);
        state.level = 50;
        state.primary = PowersetSelection {
            id: Some("Primary.Set".into()),
            name: "Set".into(),
            powers,
        };
        state
    }

    fn kinds(steps: &[RespecStep]) -> Vec<String> {
        steps
            .iter()
            .map(|step| match step {
                RespecStep::Take {
                    level,
                    internal_name,
                    ..
                } => format!("take {level} {internal_name}"),
                RespecStep::Grant {
                    level,
                    internal_name,
                    slot,
                    ..
                } => format!("grant {level} {internal_name}#{slot}"),
            })
            .collect()
    }

    #[test]
    fn takes_and_grants_run_in_level_order() {
        let schedule = schedule(&[(3, 1), (4, 1), (5, 1)]);
        let state = build(vec![power("Slash", 1, 3), power("Punch", 4, 1)]);
        let steps = respec_steps(&schedule, &state, 50);
        assert_eq!(
            kinds(&steps),
            [
                "take 1 Slash",
                "grant 3 Slash#1",
                "take 4 Punch",
                "grant 4 Slash#2",
            ]
        );
    }

    #[test]
    fn the_target_cuts_off_past_steps() {
        let schedule = schedule(&[(3, 1), (4, 1), (5, 1)]);
        let state = build(vec![power("Slash", 1, 3), power("Punch", 4, 1)]);
        let steps = respec_steps(&schedule, &state, 3);
        assert_eq!(kinds(&steps), ["take 1 Slash", "grant 3 Slash#1"]);
    }

    #[test]
    fn pieces_rides_with_their_take_and_grant() {
        let schedule = schedule(&[(3, 1)]);
        let mut slash = power("Slash", 1, 2);
        slash.slots[1] = Some(Enhancement::generic_io("Damage", None, 0));
        let state = build(vec![slash]);
        let steps = respec_steps(&schedule, &state, 50);
        match &steps[0] {
            RespecStep::Take { piece, .. } => assert_eq!(piece, &None),
            other => panic!("expected a take, got {other:?}"),
        }
        match &steps[1] {
            RespecStep::Grant { piece, .. } => {
                assert_eq!(
                    piece.as_ref().map(|p| p.id.as_str()),
                    Some("generic-io-Damage")
                );
            }
            other => panic!("expected a grant, got {other:?}"),
        }
    }

    #[test]
    fn an_unset_inherent_is_taken_at_level_one() {
        let schedule = schedule(&[]);
        let mut state = build(vec![]);
        let mut brawl = SelectedPower::picked("Brawl", "Inherents", 0);
        brawl.is_locked = true;
        state.inherents.push(brawl);
        let steps = respec_steps(&schedule, &state, 50);
        assert_eq!(kinds(&steps), ["take 1 Brawl"]);
    }
}
