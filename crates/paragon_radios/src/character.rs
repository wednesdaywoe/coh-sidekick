//! A game character made from a level 50 build: one point per power taken, toward the stat the
//! stat table gives that power, plus the build's themes and its fastest travel power.

use crate::portrait::PortraitFrame;
use crate::stat_table::{PoolEntry, PowersetEntry, Stat, StatTable, Theme, TravelStyle};
use crate::weights::{archetype_weights, Weights};
use coh_data::character::{CharacterState, SelectedPower};
use coh_data::PowerDatabase;
use serde::{Deserialize, Serialize};
use std::collections::BTreeSet;
use std::fmt;

pub const REQUIRED_LEVEL: u8 = 50;

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct StatLine([u32; 5]);

impl StatLine {
    pub fn get(&self, stat: Stat) -> u32 {
        self.0[stat.index()]
    }

    pub fn add(&mut self, stat: Stat, points: u32) {
        self.0[stat.index()] += points;
    }

    pub fn total(&self) -> u32 {
        self.0.iter().sum()
    }

    /// Takes points off a stat; false, and nothing taken, when it has fewer.
    pub fn take(&mut self, stat: Stat, points: u32) -> bool {
        let value = &mut self.0[stat.index()];
        match value.checked_sub(points) {
            Some(left) => {
                *value = left;
                true
            }
            None => false,
        }
    }
}

/// Points times the archetype's weights, rounded so the game plays with whole numbers.
fn weighted(points: &StatLine, weights: &Weights) -> StatLine {
    let mut stats = StatLine::default();
    for stat in Stat::ALL {
        let value = (f64::from(points.get(stat)) * weights.get(stat)).round();
        stats.add(stat, value as u32);
    }
    stats
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Character {
    pub name: String,
    pub archetype: String,
    pub origin: Option<String>,
    /// One per pick, before the archetype's weights.
    pub points: StatLine,
    pub stats: StatLine,
    pub themes: BTreeSet<Theme>,
    pub travel: TravelStyle,
    /// Set by the roster when the player links a vault character page; a placeholder otherwise.
    pub portrait_url: Option<String>,
    /// Where the head and shoulders are in that portrait, once the app has measured it.
    #[serde(default)]
    pub portrait_frame: Option<PortraitFrame>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum CharacterError {
    NotLevelFifty { level: u8 },
    NoArchetype,
    UnknownPowerset { powerset_id: String },
    UnknownPool { pool_id: String },
    UnknownEpicPool { epic_pool_id: String },
    UnknownPower { powerset_id: String, power: String },
    NoWeightsFor { stat: Stat },
    NoModifierTable { archetype: String, table: String },
}

impl fmt::Display for CharacterError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            CharacterError::NotLevelFifty { level } => write!(
                f,
                "Paragon Radios needs a level {REQUIRED_LEVEL} build. This one is level {level}."
            ),
            CharacterError::NoArchetype => write!(f, "This build has no archetype."),
            CharacterError::UnknownPowerset { powerset_id } => {
                write!(
                    f,
                    "Paragon Radios has no stats for the powerset {powerset_id}."
                )
            }
            CharacterError::UnknownPool { pool_id } => {
                write!(f, "Paragon Radios has no stats for the pool {pool_id}.")
            }
            CharacterError::UnknownEpicPool { epic_pool_id } => {
                write!(
                    f,
                    "Paragon Radios has no stats for the epic pool {epic_pool_id}."
                )
            }
            CharacterError::UnknownPower { powerset_id, power } => {
                write!(f, "This server has no power {power} in {powerset_id}.")
            }
            CharacterError::NoWeightsFor { stat } => {
                write!(f, "Paragon Radios has no archetype weights for {stat:?}.")
            }
            CharacterError::NoModifierTable { archetype, table } => {
                write!(
                    f,
                    "This server has no {table} table for the {archetype} archetype."
                )
            }
        }
    }
}

impl std::error::Error for CharacterError {}

/// Which part of the stat table answers for a power.
enum Rules<'a> {
    Powerset(&'a PowersetEntry),
    Pool(&'a PoolEntry),
}

impl Rules<'_> {
    fn stat_of(&self, ident: &str) -> Stat {
        match self {
            Rules::Powerset(entry) => entry.stat_of(ident),
            Rules::Pool(entry) => entry.stat_of(ident),
        }
    }

    fn travel_of(&self, ident: &str) -> Option<TravelStyle> {
        match self {
            Rules::Powerset(entry) => entry.travel_of(ident),
            Rules::Pool(entry) => entry.travel_of(ident),
        }
    }
}

/// The character a build plays as. A set the stat table does not know is an error rather than a
/// power quietly worth nothing, so a new server set shows up as a refusal, not a weaker hero.
pub fn character_from_build(
    build: &CharacterState,
    database: &PowerDatabase,
    table: &StatTable,
) -> Result<Character, CharacterError> {
    if build.level != REQUIRED_LEVEL {
        return Err(CharacterError::NotLevelFifty { level: build.level });
    }
    let archetype = build
        .archetype
        .id
        .clone()
        .ok_or(CharacterError::NoArchetype)?;

    // A VEAT branch power names its branch set, not the selection's base set, so primary and
    // secondary powers are read by their own set.
    let mut held: Vec<(&SelectedPower, Rules)> = Vec::new();
    for power in build.primary.powers.iter().chain(&build.secondary.powers) {
        held.push((
            power,
            Rules::Powerset(powerset_entry(table, &power.powerset)?),
        ));
    }
    for pool in &build.pools {
        let entry = table
            .pool(&pool.id)
            .ok_or_else(|| CharacterError::UnknownPool {
                pool_id: pool.id.clone(),
            })?;
        held.extend(pool.powers.iter().map(|power| (power, Rules::Pool(entry))));
    }
    if let Some(epic) = &build.epic_pool {
        let entry = table
            .epic_pool(&epic.id)
            .ok_or_else(|| CharacterError::UnknownEpicPool {
                epic_pool_id: epic.id.clone(),
            })?;
        held.extend(epic.powers.iter().map(|power| (power, Rules::Pool(entry))));
    }

    let mut points = StatLine::default();
    for (power, rules) in &held {
        if picked(power, database)? {
            points.add(rules.stat_of(&power.internal_name), 1);
        }
    }
    let weights = archetype_weights(table, &database.at_tables, &archetype)?;
    let stats = weighted(&points, &weights);
    // Travel reads every power held, picked or granted: a free Energy Flight still flies.
    let travel = held
        .iter()
        .filter_map(|(power, rules)| rules.travel_of(&power.internal_name))
        .max()
        .unwrap_or(TravelStyle::Running);

    let mut themes = BTreeSet::new();
    let selection_ids = [&build.primary.id, &build.secondary.id]
        .into_iter()
        .flatten();
    for powerset_id in selection_ids.chain(held.iter().filter_map(|(power, rules)| {
        matches!(rules, Rules::Powerset(_)).then_some(&power.powerset)
    })) {
        themes.insert(powerset_entry(table, powerset_id)?.theme);
    }

    Ok(Character {
        name: build.name.clone(),
        archetype,
        // The vault importer writes "Magic" where the planner writes "magic".
        origin: build.origin.as_deref().map(str::to_ascii_lowercase),
        points,
        stats,
        themes,
        travel,
        portrait_url: None,
        portrait_frame: None,
    })
}

fn powerset_entry<'a>(
    table: &'a StatTable,
    powerset_id: &str,
) -> Result<&'a PowersetEntry, CharacterError> {
    table
        .powerset(powerset_id)
        .ok_or_else(|| CharacterError::UnknownPowerset {
            powerset_id: powerset_id.to_owned(),
        })
}

/// Whether the player spent a pick on this power, rather than the game handing it over: a
/// locked selection, or one the data marks auto-issued (a Kheldian form's attacks, which older
/// files list as ordinary picks).
fn picked(power: &SelectedPower, database: &PowerDatabase) -> Result<bool, CharacterError> {
    if power.is_locked {
        return Ok(false);
    }
    let definition = database
        .resolve_power(&power.powerset, &power.internal_name)
        .ok_or_else(|| CharacterError::UnknownPower {
            powerset_id: power.powerset.clone(),
            power: power.internal_name.clone(),
        })?;
    Ok(!definition.is_auto_issued())
}
