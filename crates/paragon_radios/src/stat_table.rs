//! Which stat each power counts toward, and each powerset's theme. Game design, not game data,
//! so it is authored in `hand-data/paragon-radios-stats.json`. Keyed by slug, because every
//! archetype's copy of a set (Tanker or Brute Dark Armor) plays the same role here.

use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

const BUNDLED: &str = include_str!("../../../hand-data/paragon-radios-stats.json");

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Stat {
    Offense,
    Defense,
    Mobility,
    Support,
    Control,
}

impl Stat {
    pub const ALL: [Stat; 5] = [
        Stat::Offense,
        Stat::Defense,
        Stat::Mobility,
        Stat::Support,
        Stat::Control,
    ];

    pub fn index(self) -> usize {
        match self {
            Stat::Offense => 0,
            Stat::Defense => 1,
            Stat::Mobility => 2,
            Stat::Support => 3,
            Stat::Control => 4,
        }
    }
}

/// What a set's powers are made of, which an event's special conditions reward or punish.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Theme {
    Fire,
    Ice,
    Electric,
    Dark,
    Energy,
    Psionic,
    Nature,
    Earth,
    Martial,
    Weapons,
    Tech,
}

/// Slowest to fastest. Flight and super jump move at the same speed; flight sorts above it only
/// so a character with both gets one stable answer.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum TravelStyle {
    Running,
    SuperJump,
    Flight,
    SuperSpeed,
    Teleport,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PowersetEntry {
    pub stat: Stat,
    pub theme: Theme,
    /// Powers that count toward a different stat than their set's, by [`coh_data::Power::ident`].
    #[serde(default)]
    pub overrides: BTreeMap<String, Stat>,
    #[serde(default)]
    pub travel: BTreeMap<String, TravelStyle>,
}

/// A power pool or epic pool. No theme: a character's themes come from their primary and secondary.
#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PoolEntry {
    pub stat: Stat,
    #[serde(default)]
    pub overrides: BTreeMap<String, Stat>,
    #[serde(default)]
    pub travel: BTreeMap<String, TravelStyle>,
}

impl PowersetEntry {
    pub fn stat_of(&self, power_ident: &str) -> Stat {
        self.overrides
            .get(power_ident)
            .copied()
            .unwrap_or(self.stat)
    }

    pub fn travel_of(&self, power_ident: &str) -> Option<TravelStyle> {
        self.travel.get(power_ident).copied()
    }
}

impl PoolEntry {
    pub fn stat_of(&self, power_ident: &str) -> Stat {
        self.overrides
            .get(power_ident)
            .copied()
            .unwrap_or(self.stat)
    }

    pub fn travel_of(&self, power_ident: &str) -> Option<TravelStyle> {
        self.travel.get(power_ident).copied()
    }
}

#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct StatTable {
    pub about: String,
    /// Per stat, the AT modifier tables that weight it; empty means unweighted.
    pub archetype_weights: BTreeMap<Stat, Vec<String>>,
    pub powersets: BTreeMap<String, PowersetEntry>,
    pub pools: BTreeMap<String, PoolEntry>,
    pub epic_pools: BTreeMap<String, PoolEntry>,
}

impl StatTable {
    pub fn bundled() -> Result<StatTable, serde_json::Error> {
        serde_json::from_str(BUNDLED)
    }

    /// The entry for a powerset id as builds store it (`"tanker/dark-armor"`).
    pub fn powerset(&self, powerset_id: &str) -> Option<&PowersetEntry> {
        self.powersets.get(powerset_slug(powerset_id))
    }

    pub fn pool(&self, pool_id: &str) -> Option<&PoolEntry> {
        self.pools.get(pool_id)
    }

    pub fn epic_pool(&self, epic_pool_id: &str) -> Option<&PoolEntry> {
        self.epic_pools.get(epic_pool_id)
    }
}

/// `"tanker/dark-armor"` → `"dark-armor"`. An id with no slash is already a slug.
pub fn powerset_slug(powerset_id: &str) -> &str {
    powerset_id
        .rsplit_once('/')
        .map_or(powerset_id, |(_, slug)| slug)
}
