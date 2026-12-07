//! The hero events a player can be called to, authored in `hand-data/paragon-radios-events.json`.
//! These are templates: when, where and how an event runs is the event clock's business.

use crate::character::StatLine;
use crate::stat_table::{Stat, Theme};
use serde::Deserialize;
use std::collections::BTreeMap;

const BUNDLED: &str = include_str!("../../../hand-data/paragon-radios-events.json");

#[derive(Debug, Clone, PartialEq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct EventBook {
    pub about: String,
    pub events: Vec<EventTemplate>,
}

impl EventBook {
    pub fn bundled() -> Result<EventBook, serde_json::Error> {
        serde_json::from_str(BUNDLED)
    }
}

#[derive(Debug, Clone, PartialEq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct EventTemplate {
    pub id: String,
    pub name: String,
    /// 1 to 5.
    pub threat: u8,
    pub duration_seconds: u32,
    /// District ids from the city map where this event can appear.
    pub districts: Vec<String>,
    pub requirements: BTreeMap<Stat, u32>,
    pub story: String,
    pub escalation: Escalation,
    pub conditions: Vec<Condition>,
}

impl EventTemplate {
    pub fn requirements(&self) -> StatLine {
        line(&self.requirements)
    }

    pub fn escalated_requirements(&self) -> StatLine {
        let mut harder = self.requirements();
        for stat in Stat::ALL {
            harder.add(stat, line(&self.escalation.add).get(stat));
        }
        harder
    }
}

#[derive(Debug, Clone, PartialEq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Escalation {
    pub story: String,
    /// Added to the requirements once the event escalates.
    pub add: BTreeMap<Stat, u32>,
}

#[derive(Debug, Clone, PartialEq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Condition {
    pub theme: Theme,
    pub effect: Effect,
    pub reason: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Effect {
    Bonus,
    Penalty,
}

fn line(values: &BTreeMap<Stat, u32>) -> StatLine {
    let mut line = StatLine::default();
    for (stat, value) in values {
        line.add(*stat, *value);
    }
    line
}
