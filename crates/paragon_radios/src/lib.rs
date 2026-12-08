//! Paragon Radios, a dispatch game played with the player's own builds: pure rules, no UI.
//! Its plan is `paragon-radios` in `worklog.jsonl`.

pub mod board;
pub mod character;
pub mod chatter;
pub mod events;
pub mod map;
pub mod odds;
pub mod portrait;
pub mod roster;
pub mod stat_table;
pub mod travel;
pub mod weights;

pub use board::{
    availability_at, event_state_at, Board, Dispatch, DispatchError, EventState, LiveEvent,
    Outcome, Payout, Plan, PlayClock, ESCALATES_AT, LIVE_LIMIT, MISSION_MS, NEW_FOR_MS,
    RECOVER_FAILED_MS, RECOVER_MS, SPAWN_EVERY_MS, TEAM_LIMIT,
};
pub use character::{character_from_build, Character, CharacterError, StatLine};
pub use chatter::{
    after_mission, downtime_line, pick_chatter_line, Blanks, ChatLog, ChatterBook, PersonalityTag,
    Said, Trigger, Voice, BUBBLE_MS, DISTRICT, DOWNTIME_EVERY_MS, LOG_SIZE, MAX_TAGS, PAIRED_AFTER,
    PARTNER,
};
pub use events::{Condition, Effect, Escalation, EventBook, EventTemplate};
pub use map::{Base, CityMap, District};
pub use odds::{best_additions, success_chance, Odds, BONUS_CLOSES, CAP, FLOOR, PENALTY_KEEPS};
pub use portrait::{portrait_frame, PortraitFrame, FRAME_ASPECT};
pub use roster::{
    experience_for, is_vault_portrait, Availability, Progress, Recruit, Roster, RosterError,
    EXPERIENCE_PER_THREAT, LEVEL_STEP, MAX_LEVEL, PORTRAIT_HOST, ROSTER_SIZE,
};
pub use stat_table::{PoolEntry, PowersetEntry, Stat, StatTable, Theme, TravelStyle};
pub use travel::{speed, travel_path, Trip, BLOCK, HOP, RUN_SPEED};
pub use weights::{archetype_weights, Weights};
