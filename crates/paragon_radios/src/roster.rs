//! The player's roster: up to eight characters, each with the build it came from, saved as one
//! versioned JSON value. A stored roster this code would not have written is refused whole.

use crate::board::Outcome;
use crate::character::{Character, StatLine};
use crate::chatter::{PersonalityTag, MAX_TAGS};
use crate::portrait::PortraitFrame;
use crate::stat_table::Stat;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::fmt;

pub const ROSTER_SIZE: usize = 8;
pub const MAX_LEVEL: u32 = 10;
/// Level n to n + 1 takes n times this much experience.
pub const LEVEL_STEP: u32 = 200;
/// A resolved call pays this for each level of its threat; a failed one a quarter.
pub const EXPERIENCE_PER_THREAT: u32 = 100;

/// Where the vault serves portraits. Ends in `/` so `host@elsewhere` can't pass.
pub const PORTRAIT_HOST: &str = "https://images-costumes.homecomingservers.com/";

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Recruit {
    pub character: Character,
    /// The build as `.skif` text, so a later stat table can score it again.
    pub build: String,
    /// Absent from rosters saved before heroes had levels; those start fresh.
    #[serde(default)]
    pub progress: Progress,
    /// Personality, chosen by the player; it decides what the character says.
    #[serde(default)]
    pub tags: Vec<PersonalityTag>,
}

impl Recruit {
    pub fn new(character: Character, build: String) -> Recruit {
        Recruit {
            character,
            build,
            progress: Progress::default(),
            tags: Vec::new(),
        }
    }

    /// The character as sent out: their own stats plus the points the player placed.
    pub fn hero(&self) -> Character {
        let mut hero = self.character.clone();
        for stat in Stat::ALL {
            hero.stats.add(stat, self.progress.spent.get(stat));
        }
        hero
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct Progress {
    pub level: u32,
    /// All of it, across levels.
    pub experience: u32,
    /// One point for each level past the first, placed by the player, who can move them back.
    #[serde(default)]
    pub spent: StatLine,
}

impl Default for Progress {
    fn default() -> Progress {
        Progress {
            level: 1,
            experience: 0,
            spent: StatLine::default(),
        }
    }
}

impl Progress {
    /// The experience it takes, from nothing, to reach `level`.
    pub fn needed_for(level: u32) -> u32 {
        LEVEL_STEP * level * level.saturating_sub(1) / 2
    }

    pub fn unspent(&self) -> u32 {
        self.level
            .saturating_sub(1)
            .saturating_sub(self.spent.total())
    }

    fn possible(&self) -> bool {
        (1..=MAX_LEVEL).contains(&self.level) && self.spent.total() < self.level
    }
}

pub fn experience_for(threat: u8, outcome: Outcome) -> u32 {
    let full = EXPERIENCE_PER_THREAT * u32::from(threat);
    match outcome {
        Outcome::Resolved => full,
        Outcome::Failed => full / 4,
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Availability {
    Available,
    Traveling,
    OnMission,
    Recovering,
    /// Heading back to base from a call that ran out first.
    Returning,
}

impl Availability {
    pub fn label(self) -> &'static str {
        match self {
            Availability::Available => "Available",
            Availability::Traveling => "Traveling",
            Availability::OnMission => "On a mission",
            Availability::Recovering => "Recovering",
            Availability::Returning => "Returning",
        }
    }
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Roster {
    recruits: Vec<Recruit>,
    /// Missions each pair has been on together, by `pair_key`.
    pairs: BTreeMap<String, u32>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum RosterError {
    Full,
    NoName,
    AlreadyOnRoster { name: String },
}

impl fmt::Display for RosterError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            RosterError::Full => write!(
                f,
                "The roster holds {ROSTER_SIZE} characters. Remove one to add another."
            ),
            RosterError::NoName => write!(f, "This build has no character name."),
            RosterError::AlreadyOnRoster { name } => write!(f, "{name} is already on the roster."),
        }
    }
}

impl std::error::Error for RosterError {}

#[derive(Serialize, Deserialize)]
enum Stored {
    V1 {
        recruits: Vec<Recruit>,
        #[serde(default)]
        pairs: BTreeMap<String, u32>,
    },
}

impl Roster {
    pub fn recruits(&self) -> &[Recruit] {
        &self.recruits
    }

    pub fn is_full(&self) -> bool {
        self.recruits.len() >= ROSTER_SIZE
    }

    pub fn add(&mut self, recruit: Recruit) -> Result<(), RosterError> {
        if self.is_full() {
            return Err(RosterError::Full);
        }
        if recruit.character.name.trim().is_empty() {
            return Err(RosterError::NoName);
        }
        if self.holds(&recruit.character.name) {
            return Err(RosterError::AlreadyOnRoster {
                name: recruit.character.name,
            });
        }
        self.recruits.push(recruit);
        Ok(())
    }

    pub fn remove(&mut self, name: &str) {
        self.recruits
            .retain(|recruit| !same_name(&recruit.character.name, name));
    }

    /// Attach or clear a portrait. False, changing nothing, for an address off the vault.
    pub fn set_portrait(&mut self, name: &str, url: Option<String>) -> bool {
        if url.as_deref().is_some_and(|url| !is_vault_portrait(url)) {
            return false;
        }
        for recruit in &mut self.recruits {
            if same_name(&recruit.character.name, name) {
                recruit.character.portrait_url = url.clone();
                recruit.character.portrait_frame = None;
            }
        }
        true
    }

    pub fn set_portrait_frame(&mut self, name: &str, frame: PortraitFrame) {
        for recruit in &mut self.recruits {
            if same_name(&recruit.character.name, name) {
                recruit.character.portrait_frame = Some(frame);
            }
        }
    }

    /// Adds experience and every level it reaches; returns how many levels that was.
    pub fn gain_experience(&mut self, name: &str, amount: u32) -> u32 {
        let Some(progress) = self.progress_of(name) else {
            return 0;
        };
        progress.experience = progress.experience.saturating_add(amount);
        let before = progress.level;
        while progress.level < MAX_LEVEL
            && progress.experience >= Progress::needed_for(progress.level + 1)
        {
            progress.level += 1;
        }
        progress.level - before
    }

    /// Places one of the hero's unspent points; false when they have none.
    pub fn spend_stat_point(&mut self, name: &str, stat: Stat) -> bool {
        match self.progress_of(name) {
            Some(progress) if progress.unspent() > 0 => {
                progress.spent.add(stat, 1);
                true
            }
            _ => false,
        }
    }

    /// Takes back a point the player placed; false when that stat has none.
    pub fn return_stat_point(&mut self, name: &str, stat: Stat) -> bool {
        self.progress_of(name)
            .is_some_and(|progress| progress.spent.take(stat, 1))
    }

    /// Gives or takes a personality tag; false when giving would pass the limit.
    pub fn set_tag(&mut self, name: &str, tag: PersonalityTag, on: bool) -> bool {
        let Some(recruit) = self
            .recruits
            .iter_mut()
            .find(|recruit| same_name(&recruit.character.name, name))
        else {
            return false;
        };
        let tags = &mut recruit.tags;
        match (on, tags.contains(&tag)) {
            (true, true) | (false, false) => true,
            (true, false) if tags.len() < MAX_TAGS => {
                tags.push(tag);
                true
            }
            (true, false) => false,
            (false, true) => {
                tags.retain(|t| *t != tag);
                true
            }
        }
    }

    /// Counts one more mission together for every pair in this team.
    pub fn count_together(&mut self, team: &[String]) {
        for (i, a) in team.iter().enumerate() {
            for b in &team[i + 1..] {
                *self.pairs.entry(pair_key(a, b)).or_default() += 1;
            }
        }
    }

    pub fn together(&self, a: &str, b: &str) -> u32 {
        self.pairs.get(&pair_key(a, b)).copied().unwrap_or(0)
    }

    fn progress_of(&mut self, name: &str) -> Option<&mut Progress> {
        self.recruits
            .iter_mut()
            .find(|recruit| same_name(&recruit.character.name, name))
            .map(|recruit| &mut recruit.progress)
    }

    pub fn encode(&self) -> String {
        serde_json::to_string(&Stored::V1 {
            recruits: self.recruits.clone(),
            pairs: self.pairs.clone(),
        })
        .expect("a roster always serialises")
    }

    pub fn decode(text: &str) -> Option<Roster> {
        let Stored::V1 { recruits, pairs } = serde_json::from_str(text).ok()?;
        let mut roster = Roster {
            pairs,
            ..Roster::default()
        };
        for recruit in recruits {
            let portrait = recruit.character.portrait_url.as_deref();
            if portrait.is_some_and(|url| !is_vault_portrait(url))
                || !recruit.progress.possible()
                || !tags_possible(&recruit.tags)
            {
                return None;
            }
            roster.add(recruit).ok()?;
        }
        Some(roster)
    }

    fn holds(&self, name: &str) -> bool {
        self.recruits
            .iter()
            .any(|recruit| same_name(&recruit.character.name, name))
    }
}

fn tags_possible(tags: &[PersonalityTag]) -> bool {
    tags.len() <= MAX_TAGS
        && tags
            .iter()
            .enumerate()
            .all(|(i, tag)| !tags[..i].contains(tag))
}

pub fn is_vault_portrait(url: &str) -> bool {
    url.starts_with(PORTRAIT_HOST)
}

/// The same key whichever way round, in any case.
fn pair_key(a: &str, b: &str) -> String {
    let (a, b) = (a.trim().to_lowercase(), b.trim().to_lowercase());
    if a <= b {
        format!("{a}\n{b}")
    } else {
        format!("{b}\n{a}")
    }
}

fn same_name(a: &str, b: &str) -> bool {
    a.trim().eq_ignore_ascii_case(b.trim())
}
