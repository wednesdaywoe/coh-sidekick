//! What characters say over the map: hand-written lines in `hand-data/paragon-radios-chatter.json`,
//! banked by personality tag and by moment. When a line is said is the map's business.

use crate::board::mix;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

const BUNDLED: &str = include_str!("../../../hand-data/paragon-radios-chatter.json");

/// How many tags one character can carry.
pub const MAX_TAGS: usize = 2;
pub const PARTNER: &str = "{partner}";
pub const DISTRICT: &str = "{district}";
/// Missions together before a pair starts using partner lines.
pub const PAIRED_AFTER: u32 = 3;
/// How often, in play time, someone idle says something.
pub const DOWNTIME_EVERY_MS: u64 = 120_000;
pub const LOG_SIZE: usize = 50;
/// How long a line shows over the map, in wall time.
pub const BUBBLE_MS: u64 = 6_000;

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum PersonalityTag {
    Brave,
    Cautious,
    Social,
    Introverted,
    Idealistic,
    Pragmatic,
    Confident,
    Insecure,
    Stoic,
    Passionate,
    Wise,
    Naive,
    Ambitious,
    Humble,
    Humorous,
    Arrogant,
}

impl PersonalityTag {
    pub const ALL: [PersonalityTag; 16] = [
        PersonalityTag::Brave,
        PersonalityTag::Cautious,
        PersonalityTag::Social,
        PersonalityTag::Introverted,
        PersonalityTag::Idealistic,
        PersonalityTag::Pragmatic,
        PersonalityTag::Confident,
        PersonalityTag::Insecure,
        PersonalityTag::Stoic,
        PersonalityTag::Passionate,
        PersonalityTag::Wise,
        PersonalityTag::Naive,
        PersonalityTag::Ambitious,
        PersonalityTag::Humble,
        PersonalityTag::Humorous,
        PersonalityTag::Arrogant,
    ];

    pub fn label(self) -> &'static str {
        match self {
            PersonalityTag::Brave => "Brave",
            PersonalityTag::Cautious => "Cautious",
            PersonalityTag::Social => "Social",
            PersonalityTag::Introverted => "Introverted",
            PersonalityTag::Idealistic => "Idealistic",
            PersonalityTag::Pragmatic => "Pragmatic",
            PersonalityTag::Confident => "Confident",
            PersonalityTag::Insecure => "Insecure",
            PersonalityTag::Stoic => "Stoic",
            PersonalityTag::Passionate => "Passionate",
            PersonalityTag::Wise => "Wise",
            PersonalityTag::Naive => "Naive",
            PersonalityTag::Ambitious => "Ambitious",
            PersonalityTag::Humble => "Humble",
            PersonalityTag::Humorous => "Humorous",
            PersonalityTag::Arrogant => "Arrogant",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Trigger {
    Won,
    Lost,
    Downtime,
    /// After a mission with someone this hero keeps being sent with.
    Paired,
}

impl Trigger {
    pub const ALL: [Trigger; 4] = [
        Trigger::Won,
        Trigger::Lost,
        Trigger::Downtime,
        Trigger::Paired,
    ];
}

#[derive(Debug, Clone, PartialEq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ChatterBook {
    pub about: String,
    pub lines: BTreeMap<PersonalityTag, BTreeMap<Trigger, Vec<String>>>,
}

impl ChatterBook {
    pub fn bundled() -> Result<ChatterBook, serde_json::Error> {
        serde_json::from_str(BUNDLED)
    }

    pub fn bank(&self, tag: PersonalityTag, trigger: Trigger) -> &[String] {
        self.lines
            .get(&tag)
            .and_then(|banks| banks.get(&trigger))
            .map_or(&[], Vec::as_slice)
    }
}

/// What the blanks are filled with; a line needing a blank that is absent is never picked.
#[derive(Debug, Clone, Copy, Default)]
pub struct Blanks<'a> {
    pub partner: Option<&'a str>,
    pub district: Option<&'a str>,
}

/// One line from the banks of the speaker's tags for this moment, blanks filled. `roll` picks
/// it, so the same roll always says the same thing. None for a hero with no tags.
pub fn pick_chatter_line(
    book: &ChatterBook,
    tags: &[PersonalityTag],
    trigger: Trigger,
    blanks: Blanks,
    roll: u64,
) -> Option<String> {
    let fits = |line: &&String| {
        (blanks.partner.is_some() || !line.contains(PARTNER))
            && (blanks.district.is_some() || !line.contains(DISTRICT))
    };
    let lines: Vec<&String> = tags
        .iter()
        .flat_map(|tag| book.bank(*tag, trigger))
        .filter(fits)
        .collect();
    if lines.is_empty() {
        return None;
    }
    let line = lines[(roll % lines.len() as u64) as usize];
    Some(
        line.replace(PARTNER, blanks.partner.unwrap_or_default())
            .replace(DISTRICT, blanks.district.unwrap_or_default()),
    )
}

/// Someone who might speak.
#[derive(Debug, Clone, Copy)]
pub struct Voice<'a> {
    pub name: &'a str,
    pub tags: &'a [PersonalityTag],
}

/// As a mission ends, one of the team with a personality speaks. With someone they have been
/// out with `PAIRED_AFTER` times or more, about half the time it is a partner line. Returns the
/// speaker and the line.
pub fn after_mission(
    book: &ChatterBook,
    team: &[Voice],
    won: bool,
    district: &str,
    together: impl Fn(&str, &str) -> u32,
    seed: u64,
) -> Option<(String, String)> {
    let speakers: Vec<&Voice> = team.iter().filter(|v| !v.tags.is_empty()).collect();
    if speakers.is_empty() {
        return None;
    }
    let roll = mix(seed);
    let speaker = speakers[(roll % speakers.len() as u64) as usize];
    let others: Vec<&str> = team
        .iter()
        .map(|v| v.name)
        .filter(|name| *name != speaker.name)
        .collect();
    let closest = others
        .iter()
        .copied()
        .max_by_key(|other| together(speaker.name, other));
    let pick = |trigger, partner| {
        let blanks = Blanks {
            partner,
            district: Some(district),
        };
        pick_chatter_line(book, speaker.tags, trigger, blanks, mix(roll ^ 0xC4A7))
    };
    if let Some(partner) = closest {
        if together(speaker.name, partner) >= PAIRED_AFTER && (roll >> 32).is_multiple_of(2) {
            if let Some(line) = pick(Trigger::Paired, Some(partner)) {
                return Some((speaker.name.to_string(), line));
            }
        }
    }
    let partner =
        (!others.is_empty()).then(|| others[((roll >> 40) % others.len() as u64) as usize]);
    let trigger = if won { Trigger::Won } else { Trigger::Lost };
    pick(trigger, partner).map(|line| (speaker.name.to_string(), line))
}

/// Between missions, one idle hero with a personality says something, maybe about someone else
/// on the roster.
pub fn downtime_line(
    book: &ChatterBook,
    idle: &[Voice],
    roster: &[&str],
    seed: u64,
) -> Option<(String, String)> {
    let speakers: Vec<&Voice> = idle.iter().filter(|v| !v.tags.is_empty()).collect();
    if speakers.is_empty() {
        return None;
    }
    let roll = mix(seed);
    let speaker = speakers[(roll % speakers.len() as u64) as usize];
    let others: Vec<&str> = roster
        .iter()
        .copied()
        .filter(|name| *name != speaker.name)
        .collect();
    let partner =
        (!others.is_empty()).then(|| others[((roll >> 40) % others.len() as u64) as usize]);
    let blanks = Blanks {
        partner,
        district: None,
    };
    pick_chatter_line(
        book,
        speaker.tags,
        Trigger::Downtime,
        blanks,
        mix(roll ^ 0xC4A7),
    )
    .map(|line| (speaker.name.to_string(), line))
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Said {
    pub speaker: String,
    pub line: String,
    /// Wall time.
    pub at: u64,
}

/// Everything said lately, oldest first, and the last downtime slot that has had its line.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct ChatLog {
    pub said: Vec<Said>,
    pub downtime_slot: u64,
}

impl ChatLog {
    pub fn push(&mut self, said: Said) {
        self.said.push(said);
        let over = self.said.len().saturating_sub(LOG_SIZE);
        self.said.drain(..over);
    }

    /// Lines still showing over the map at wall time `now`, oldest first.
    pub fn showing(&self, now: u64) -> &[Said] {
        let from = self
            .said
            .iter()
            .position(|said| said.at + BUBBLE_MS > now && said.at <= now)
            .unwrap_or(self.said.len());
        &self.said[from..]
    }
}
