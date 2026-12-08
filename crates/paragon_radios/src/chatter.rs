//! What characters say over the map: hand-written lines in `hand-data/paragon-radios-chatter.json`,
//! banked by personality tag and by moment. When a line is said is the map's business.

use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

const BUNDLED: &str = include_str!("../../../hand-data/paragon-radios-chatter.json");

/// How many tags one character can carry.
pub const MAX_TAGS: usize = 2;
pub const PARTNER: &str = "{partner}";
pub const DISTRICT: &str = "{district}";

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
