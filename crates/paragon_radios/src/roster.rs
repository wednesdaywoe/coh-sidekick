//! The player's roster: up to eight characters, each with the build it came from, saved as one
//! versioned JSON value. A stored roster this code would not have written is refused whole.

use crate::character::Character;
use crate::portrait::PortraitFrame;
use serde::{Deserialize, Serialize};
use std::fmt;

pub const ROSTER_SIZE: usize = 8;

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
}

impl Recruit {
    pub fn new(character: Character, build: String) -> Recruit {
        Recruit {
            character,
            build,
            progress: Progress::default(),
        }
    }

    /// Nothing can send a hero anywhere yet, so every hero is free.
    pub fn availability(&self) -> Availability {
        Availability::Available
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct Progress {
    pub level: u32,
    pub experience: u32,
}

impl Default for Progress {
    fn default() -> Progress {
        Progress {
            level: 1,
            experience: 0,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Availability {
    Available,
    Traveling,
    OnMission,
    Recovering,
}

impl Availability {
    pub fn label(self) -> &'static str {
        match self {
            Availability::Available => "Available",
            Availability::Traveling => "Traveling",
            Availability::OnMission => "On a mission",
            Availability::Recovering => "Recovering",
        }
    }
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Roster {
    recruits: Vec<Recruit>,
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
    V1 { recruits: Vec<Recruit> },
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

    pub fn encode(&self) -> String {
        serde_json::to_string(&Stored::V1 {
            recruits: self.recruits.clone(),
        })
        .expect("a roster always serialises")
    }

    pub fn decode(text: &str) -> Option<Roster> {
        let Stored::V1 { recruits } = serde_json::from_str(text).ok()?;
        let mut roster = Roster::default();
        for recruit in recruits {
            let portrait = recruit.character.portrait_url.as_deref();
            if portrait.is_some_and(|url| !is_vault_portrait(url)) {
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

pub fn is_vault_portrait(url: &str) -> bool {
    url.starts_with(PORTRAIT_HOST)
}

fn same_name(a: &str, b: &str) -> bool {
    a.trim().eq_ignore_ascii_case(b.trim())
}
