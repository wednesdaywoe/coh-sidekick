//! The live calls on the map. Every state is worked out from the wall clock and the pauses, never
//! from frames counted, so a stalled screen (the owner plays through RustDesk) catches up instead
//! of drifting. Times are milliseconds: wall time since 1970, play time since the board began.

use crate::character::Character;
use crate::events::{EventBook, EventTemplate};
use crate::map::CityMap;
use crate::odds::{success_chance, Odds};
use crate::roster::{experience_for, Availability};
use crate::travel::Trip;
use serde::{Deserialize, Serialize};
use std::fmt;

/// How often the radio may bring in a new call, in play time.
pub const SPAWN_EVERY_MS: u64 = 30_000;
pub const LIVE_LIMIT: usize = 3;
/// How long a new call counts as just in.
pub const NEW_FOR_MS: u64 = 5_000;
/// A call escalates once this share of its time is left.
pub const ESCALATES_AT: f64 = 0.3;
/// Finished calls are kept this long for the record, then dropped.
const KEEP_FINISHED_MS: u64 = 10 * 60_000;
pub const TEAM_LIMIT: usize = 4;
/// From the whole team on the scene to the call settled.
pub const MISSION_MS: u64 = 30_000;
pub const RECOVER_MS: u64 = 60_000;
pub const RECOVER_FAILED_MS: u64 = 90_000;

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
    /// Play time a team was all on the scene; its countdown stops there.
    #[serde(default)]
    pub engaged_at: Option<u64>,
}

impl LiveEvent {
    fn clock(&self, play: u64) -> u64 {
        self.engaged_at.map_or(play, |at| play.min(at))
    }

    pub fn remaining_ms(&self, play: u64) -> u64 {
        (self.spawned_at + self.duration_ms).saturating_sub(self.clock(play))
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
    let elapsed = event.clock(play).saturating_sub(event.spawned_at);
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

/// A team sent to a call. Everything about it, the outcome included, is settled when it is sent,
/// so the board stays a function of the clock.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Dispatch {
    pub call: u64,
    /// Each hero by roster name, with their trip from the base.
    pub heroes: Vec<(String, Trip)>,
    /// The whole team on the scene; for a team too late, the call running out.
    pub engaged_at: u64,
    /// The mission over; for a team too late, the moment they turn back.
    pub ends_at: u64,
    /// None for a team too late: the call ran out before they were all there.
    pub outcome: Option<Outcome>,
    #[serde(default)]
    pub threat: u8,
    #[serde(default)]
    pub district: String,
    /// Whether the heroes have had their experience for it.
    #[serde(default)]
    pub credited: bool,
}

impl Dispatch {
    pub fn turned_back(&self) -> bool {
        self.outcome.is_none()
    }

    /// A team too late heads home from wherever each hero is when the call runs out.
    pub fn way_home(&self, trip: &Trip) -> Option<Trip> {
        self.turned_back().then(|| Trip {
            style: trip.style,
            from: trip.position(self.ends_at),
            to: trip.from,
            departed_at: self.ends_at,
        })
    }

    /// When this hero can be sent again. A team that turned back never fought, so it doesn't recover.
    pub fn free_at(&self, trip: &Trip) -> u64 {
        match self.outcome {
            Some(Outcome::Resolved) => self.ends_at + RECOVER_MS,
            Some(Outcome::Failed) => self.ends_at + RECOVER_FAILED_MS,
            None => self
                .way_home(trip)
                .map_or(self.ends_at, |home| home.arrives_at()),
        }
    }

    fn all_free_at(&self) -> u64 {
        self.heroes
            .iter()
            .map(|(_, trip)| self.free_at(trip))
            .max()
            .unwrap_or(self.ends_at)
    }

    /// The trip this hero is on at `play`, out or home; None once they are off the map.
    pub fn leg(&self, trip: &Trip, play: u64) -> Option<Trip> {
        if play < self.ends_at {
            return Some(*trip);
        }
        self.way_home(trip).filter(|home| play < home.arrives_at())
    }
}

/// Where a hero is in the cycle at play time `play`.
pub fn availability_at(dispatches: &[Dispatch], hero: &str, play: u64) -> Availability {
    for dispatch in dispatches {
        let Some((_, trip)) = dispatch.heroes.iter().find(|(name, _)| name == hero) else {
            continue;
        };
        if play < trip.departed_at || play >= dispatch.free_at(trip) {
            continue;
        }
        return if dispatch.turned_back() && play >= dispatch.ends_at {
            Availability::Returning
        } else if play < trip.arrives_at() {
            Availability::Traveling
        } else if play < dispatch.ends_at {
            Availability::OnMission
        } else {
            Availability::Recovering
        };
    }
    Availability::Available
}

/// A mission over: who went, how it ended, and what it paid each of them.
#[derive(Debug, Clone, PartialEq)]
pub struct Payout {
    pub call: u64,
    pub ended_at: u64,
    pub district: String,
    pub heroes: Vec<String>,
    pub outcome: Option<Outcome>,
    pub experience: u32,
}

/// A team not yet sent: when it would all be on the scene, and its odds then.
#[derive(Debug, Clone, PartialEq)]
pub struct Plan {
    pub heroes: Vec<(String, Trip)>,
    pub engaged_at: u64,
    pub runs_out_at: u64,
    /// False when the call runs out first; the team can still go, and turns back then.
    pub in_time: bool,
    pub threat: u8,
    pub district: String,
    pub escalated: bool,
    pub odds: Odds,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum DispatchError {
    NoTeam,
    TooMany,
    NoSuchCall,
    AlreadySent,
    Busy(String),
}

impl fmt::Display for DispatchError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            DispatchError::NoTeam => write!(f, "Pick at least one hero to send."),
            DispatchError::TooMany => write!(f, "A team is at most {TEAM_LIMIT} heroes."),
            DispatchError::NoSuchCall => write!(f, "That call is over."),
            DispatchError::AlreadySent => write!(f, "A team is already on that call."),
            DispatchError::Busy(name) => write!(f, "{name} is busy."),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Board {
    seed: u64,
    clock: PlayClock,
    /// A pause the player chose, which leaving and coming back must not undo.
    held: bool,
    next_tick: u64,
    next_id: u64,
    events: Vec<LiveEvent>,
    #[serde(default)]
    dispatches: Vec<Dispatch>,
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
            dispatches: Vec::new(),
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
        let before = (self.events.len(), self.dispatches.len());
        self.events
            .retain(|event| event.finished_at() + KEEP_FINISHED_MS > play);
        self.dispatches.retain(|dispatch| {
            !dispatch.credited || dispatch.all_free_at() + KEEP_FINISHED_MS > play
        });
        changed || (self.events.len(), self.dispatches.len()) != before
    }

    pub fn dispatches(&self) -> &[Dispatch] {
        &self.dispatches
    }

    pub fn availability(&self, hero: &str, now: u64) -> Availability {
        availability_at(&self.dispatches, hero, self.play_ms(now))
    }

    /// What sending this team now would mean, without sending it: the same checks and odds
    /// `dispatch` uses.
    pub fn plan(
        &self,
        call: u64,
        team: &[&Character],
        now: u64,
        book: &EventBook,
        map: &CityMap,
    ) -> Result<Plan, DispatchError> {
        if team.is_empty() {
            return Err(DispatchError::NoTeam);
        }
        if team.len() > TEAM_LIMIT {
            return Err(DispatchError::TooMany);
        }
        let play = self.play_ms(now);
        let Some(event) = self
            .events
            .iter()
            .find(|event| event.id == call && event_state_at(event, play).is_live())
        else {
            return Err(DispatchError::NoSuchCall);
        };
        if self.dispatches.iter().any(|dispatch| dispatch.call == call) {
            return Err(DispatchError::AlreadySent);
        }
        for (i, hero) in team.iter().enumerate() {
            if team[..i].iter().any(|other| other.name == hero.name) {
                return Err(DispatchError::Busy(hero.name.clone()));
            }
        }
        if let Some(hero) = team.iter().find(|hero| {
            availability_at(&self.dispatches, &hero.name, play) != Availability::Available
        }) {
            return Err(DispatchError::Busy(hero.name.clone()));
        }
        let (Some(template), Some(district)) = (
            book.events.iter().find(|t| t.id == event.template),
            map.district(&event.district),
        ) else {
            return Err(DispatchError::NoSuchCall);
        };
        let heroes: Vec<(String, Trip)> = team
            .iter()
            .map(|hero| {
                let trip = Trip {
                    style: hero.travel,
                    from: map.base.at,
                    to: district.pin,
                    departed_at: play,
                };
                (hero.name.clone(), trip)
            })
            .collect();
        let engaged_at = heroes
            .iter()
            .map(|(_, trip)| trip.arrives_at())
            .max()
            .unwrap_or(play);
        let runs_out_at = event.spawned_at + event.duration_ms;
        let in_time = engaged_at < runs_out_at;
        let escalated = event.share_left(engaged_at) <= ESCALATES_AT;
        Ok(Plan {
            heroes,
            engaged_at,
            runs_out_at,
            in_time,
            threat: template.threat,
            district: event.district.clone(),
            escalated,
            odds: success_chance(team, template, escalated),
        })
    }

    /// Sends a team from the base. The odds are taken for the state the call will be in when
    /// the last hero arrives, and rolled now. A team too late still goes, and turns back.
    pub fn dispatch(
        &mut self,
        call: u64,
        team: &[&Character],
        now: u64,
        book: &EventBook,
        map: &CityMap,
    ) -> Result<&Dispatch, DispatchError> {
        self.advance(now, book, map);
        let plan = self.plan(call, team, now, book, map)?;
        if !plan.in_time {
            self.dispatches.push(Dispatch {
                call,
                heroes: plan.heroes,
                engaged_at: plan.runs_out_at,
                ends_at: plan.runs_out_at,
                outcome: None,
                threat: plan.threat,
                district: plan.district,
                credited: false,
            });
            return Ok(&self.dispatches[self.dispatches.len() - 1]);
        }
        let roll =
            (mix(self.seed ^ call.rotate_left(32) ^ 0x5EED) >> 11) as f64 / (1u64 << 53) as f64;
        let outcome = if roll < plan.odds.chance {
            Outcome::Resolved
        } else {
            Outcome::Failed
        };
        let ends_at = plan.engaged_at + MISSION_MS;
        if let Some(event) = self.events.iter_mut().find(|event| event.id == call) {
            event.engaged_at = Some(plan.engaged_at);
            event.settled = Some((outcome, ends_at));
        }
        self.dispatches.push(Dispatch {
            call,
            heroes: plan.heroes,
            engaged_at: plan.engaged_at,
            ends_at,
            outcome: Some(outcome),
            threat: plan.threat,
            district: plan.district,
            credited: false,
        });
        Ok(&self.dispatches[self.dispatches.len() - 1])
    }

    /// Every mission over and not yet paid, each paid once, with each hero's experience. A team
    /// that turned back earns nothing.
    pub fn collect_experience(&mut self, now: u64) -> Vec<Payout> {
        let play = self.play_ms(now);
        let mut paid = Vec::new();
        for dispatch in self.dispatches.iter_mut() {
            if dispatch.credited || play < dispatch.ends_at {
                continue;
            }
            dispatch.credited = true;
            paid.push(Payout {
                call: dispatch.call,
                ended_at: dispatch.ends_at,
                district: dispatch.district.clone(),
                heroes: dispatch
                    .heroes
                    .iter()
                    .map(|(name, _)| name.clone())
                    .collect(),
                outcome: dispatch.outcome,
                experience: dispatch
                    .outcome
                    .map_or(0, |outcome| experience_for(dispatch.threat, outcome)),
            });
        }
        paid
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
            engaged_at: None,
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
pub(crate) fn mix(value: u64) -> u64 {
    let mut z = value.wrapping_add(0x9E37_79B9_7F4A_7C15);
    z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
    z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
    z ^ (z >> 31)
}
