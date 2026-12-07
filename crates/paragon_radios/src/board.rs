//! The live calls on the map. Every state is worked out from the wall clock and the pauses, never
//! from frames counted, so a stalled screen (the owner plays through RustDesk) catches up instead
//! of drifting. Times are milliseconds: wall time since 1970, play time since the board began.

use crate::events::{EventBook, EventTemplate};
use crate::map::CityMap;
use serde::{Deserialize, Serialize};

/// How often the radio may bring in a new call, in play time.
pub const SPAWN_EVERY_MS: u64 = 45_000;
pub const LIVE_LIMIT: usize = 3;
/// How long a new call counts as just in.
pub const NEW_FOR_MS: u64 = 5_000;
/// A call escalates once this share of its time is left.
pub const ESCALATES_AT: f64 = 0.3;
/// Finished calls are kept this long for the record, then dropped.
const KEEP_FINISHED_MS: u64 = 10 * 60_000;

/// Play time: wall time with the pauses taken out.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct PlayClock {
    started_at: u64,
    paused_for: u64,
    paused_at: Option<u64>,
}

impl PlayClock {
    pub fn start(now: u64) -> PlayClock {
        PlayClock {
            started_at: now,
            paused_for: 0,
            paused_at: None,
        }
    }

    pub fn play_ms(&self, now: u64) -> u64 {
        let until = self.paused_at.unwrap_or(now);
        until
            .saturating_sub(self.started_at)
            .saturating_sub(self.paused_for)
    }

    pub fn is_paused(&self) -> bool {
        self.paused_at.is_some()
    }

    pub fn pause(&mut self, now: u64) {
        if self.paused_at.is_none() {
            self.paused_at = Some(now);
        }
    }

    pub fn resume(&mut self, now: u64) {
        if let Some(at) = self.paused_at.take() {
            self.paused_for += now.saturating_sub(at);
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum Outcome {
    Resolved,
    Failed,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum EventState {
    Spawned,
    Active,
    Escalated,
    Resolved,
    Failed,
    Expired,
}

impl EventState {
    pub fn is_live(self) -> bool {
        matches!(
            self,
            EventState::Spawned | EventState::Active | EventState::Escalated
        )
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct LiveEvent {
    pub id: u64,
    pub template: String,
    pub district: String,
    /// Play time it came in.
    pub spawned_at: u64,
    pub duration_ms: u64,
    /// Play time it was settled, and how.
    pub settled: Option<(Outcome, u64)>,
}

impl LiveEvent {
    pub fn remaining_ms(&self, play: u64) -> u64 {
        (self.spawned_at + self.duration_ms).saturating_sub(play)
    }

    pub fn share_left(&self, play: u64) -> f64 {
        if self.duration_ms == 0 {
            return 0.0;
        }
        self.remaining_ms(play) as f64 / self.duration_ms as f64
    }

    fn finished_at(&self) -> u64 {
        match self.settled {
            Some((_, at)) => at,
            None => self.spawned_at + self.duration_ms,
        }
    }
}

pub fn event_state_at(event: &LiveEvent, play: u64) -> EventState {
    if let Some((outcome, at)) = event.settled {
        if at <= play {
            return match outcome {
                Outcome::Resolved => EventState::Resolved,
                Outcome::Failed => EventState::Failed,
            };
        }
    }
    let elapsed = play.saturating_sub(event.spawned_at);
    if elapsed >= event.duration_ms {
        EventState::Expired
    } else if event.share_left(play) <= ESCALATES_AT {
        EventState::Escalated
    } else if elapsed < NEW_FOR_MS {
        EventState::Spawned
    } else {
        EventState::Active
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Board {
    seed: u64,
    clock: PlayClock,
    /// A pause the player chose, which leaving and coming back must not undo.
    held: bool,
    next_tick: u64,
    next_id: u64,
    events: Vec<LiveEvent>,
}

impl Board {
    pub fn new(seed: u64, now: u64) -> Board {
        Board {
            seed,
            clock: PlayClock::start(now),
            held: false,
            next_tick: 0,
            next_id: 1,
            events: Vec::new(),
        }
    }

    pub fn play_ms(&self, now: u64) -> u64 {
        self.clock.play_ms(now)
    }

    pub fn is_paused(&self) -> bool {
        self.clock.is_paused()
    }

    pub fn is_held(&self) -> bool {
        self.held
    }

    /// The player's own pause.
    pub fn hold(&mut self, now: u64) {
        self.held = true;
        self.clock.pause(now);
    }

    pub fn release(&mut self, now: u64) {
        self.held = false;
        self.clock.resume(now);
    }

    /// The city waits while the player is away; it does not undo a pause they chose.
    pub fn step_away(&mut self, now: u64) {
        self.clock.pause(now);
    }

    pub fn come_back(&mut self, now: u64) {
        if !self.held {
            self.clock.resume(now);
        }
    }

    pub fn events(&self) -> &[LiveEvent] {
        &self.events
    }

    pub fn live(&self, now: u64) -> Vec<(&LiveEvent, EventState)> {
        let play = self.play_ms(now);
        self.events
            .iter()
            .map(|event| (event, event_state_at(event, play)))
            .filter(|(_, state)| state.is_live())
            .collect()
    }

    pub fn next_call_in(&self, now: u64) -> u64 {
        (self.next_tick * SPAWN_EVERY_MS).saturating_sub(self.play_ms(now))
    }

    /// Brings the board up to `now`: every spawn chance that has passed is taken in order, so
    /// one call after a long stall gives the same board as one call a second.
    pub fn advance(&mut self, now: u64, book: &EventBook, map: &CityMap) -> bool {
        let play = self.play_ms(now);
        let mut changed = false;
        while self.next_tick * SPAWN_EVERY_MS <= play {
            let at = self.next_tick * SPAWN_EVERY_MS;
            changed |= self.spawn_at(at, book, map);
            self.next_tick += 1;
        }
        let before = self.events.len();
        self.events
            .retain(|event| event.finished_at() + KEEP_FINISHED_MS > play);
        changed || self.events.len() != before
    }

    /// Records how a call ended; false when it is not live then.
    pub fn settle(&mut self, id: u64, outcome: Outcome, now: u64) -> bool {
        let play = self.play_ms(now);
        match self.events.iter_mut().find(|event| event.id == id) {
            Some(event) if event_state_at(event, play).is_live() => {
                event.settled = Some((outcome, play));
                true
            }
            _ => false,
        }
    }

    fn spawn_at(&mut self, at: u64, book: &EventBook, map: &CityMap) -> bool {
        let live: Vec<&LiveEvent> = self
            .events
            .iter()
            .filter(|event| event_state_at(event, at).is_live())
            .collect();
        if live.len() >= LIVE_LIMIT {
            return false;
        }
        let free = |district: &String| {
            map.district(district).is_some() && live.iter().all(|event| &event.district != district)
        };
        let candidates: Vec<&EventTemplate> = book
            .events
            .iter()
            .filter(|template| live.iter().all(|event| event.template != template.id))
            .filter(|template| template.districts.iter().any(free))
            .collect();
        let total: u64 = candidates.iter().map(|template| weight(template)).sum();
        if total == 0 {
            return false;
        }
        let mut roll = mix(self.seed ^ self.next_tick) % total;
        let Some(template) = candidates.iter().find(|template| {
            let w = weight(template);
            if roll < w {
                true
            } else {
                roll -= w;
                false
            }
        }) else {
            return false;
        };
        let districts: Vec<&String> = template.districts.iter().filter(|d| free(d)).collect();
        let district =
            districts[(mix(self.seed ^ !self.next_tick) % districts.len() as u64) as usize];
        self.events.push(LiveEvent {
            id: self.next_id,
            template: template.id.clone(),
            district: district.clone(),
            spawned_at: at,
            duration_ms: u64::from(template.duration_seconds) * 1000,
            settled: None,
        });
        self.next_id += 1;
        true
    }
}

/// Low threats come up more often than high ones.
fn weight(template: &EventTemplate) -> u64 {
    match template.threat {
        1 | 2 => 4,
        3 => 3,
        4 => 2,
        _ => 1,
    }
}

/// SplitMix64: the same seed and tick always give the same roll.
fn mix(value: u64) -> u64 {
    let mut z = value.wrapping_add(0x9E37_79B9_7F4A_7C15);
    z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
    z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
    z ^ (z >> 31)
}
