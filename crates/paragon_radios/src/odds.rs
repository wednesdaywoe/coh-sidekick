//! A team's chance against a call. Each stat counts only up to what the call asks, so a team
//! has to cover every stat rather than pile into one; special conditions then move the odds.

use crate::character::{Character, StatLine};
use crate::events::{Effect, EventTemplate};
use crate::stat_table::Stat;

/// The odds never fall below this from stats alone, and never rise above the cap.
pub const FLOOR: f64 = 0.05;
pub const CAP: f64 = 0.95;
/// Each favoured hero closes this share of the gap to the cap.
pub const BONUS_CLOSES: f64 = 0.25;
/// Each hindered hero leaves this share of the odds.
pub const PENALTY_KEEPS: f64 = 0.75;

#[derive(Debug, Clone, PartialEq)]
pub struct Odds {
    /// 0 to 1; 0 for an empty team.
    pub chance: f64,
    /// Share of the requirements the team's stats meet, 0 to 1.
    pub coverage: f64,
    /// The stats that count, hindered heroes left out.
    pub team: StatLine,
    pub requirements: StatLine,
    /// Indexes into the team.
    pub favoured: Vec<usize>,
    pub hindered: Vec<usize>,
}

/// A hero a penalty condition names can't use their powers safely there: their stats count for
/// nothing and they cut the odds, so they always make a team worse. Bonuses go only to the rest.
pub fn success_chance(team: &[&Character], event: &EventTemplate, escalated: bool) -> Odds {
    let requirements = if escalated {
        event.escalated_requirements()
    } else {
        event.requirements()
    };
    let named = |hero: &Character, effect: Effect| {
        event
            .conditions
            .iter()
            .any(|c| c.effect == effect && hero.themes.contains(&c.theme))
    };
    let hindered: Vec<usize> = (0..team.len())
        .filter(|&i| named(team[i], Effect::Penalty))
        .collect();
    let favoured: Vec<usize> = (0..team.len())
        .filter(|&i| !hindered.contains(&i) && named(team[i], Effect::Bonus))
        .collect();

    let mut stats = StatLine::default();
    for (i, hero) in team.iter().enumerate() {
        if !hindered.contains(&i) {
            for stat in Stat::ALL {
                stats.add(stat, hero.stats.get(stat));
            }
        }
    }
    let met: u32 = Stat::ALL
        .iter()
        .map(|&stat| stats.get(stat).min(requirements.get(stat)))
        .sum();
    let coverage = match requirements.total() {
        0 => 1.0,
        asked => f64::from(met) / f64::from(asked),
    };

    let mut chance = 0.0;
    if !team.is_empty() {
        // Cubed, so the last few points of cover matter most.
        chance = FLOOR + (CAP - FLOOR) * coverage.powi(3);
        for _ in &favoured {
            chance += (CAP - chance) * BONUS_CLOSES;
        }
        chance *= PENALTY_KEEPS.powi(hindered.len() as i32);
    }
    Odds {
        chance,
        coverage,
        team: stats,
        requirements,
        favoured,
        hindered,
    }
}

/// The candidates in the order they would most raise the team's odds, each with the odds the
/// team would then have. A hero a penalty names always sorts below every hero who doesn't.
pub fn best_additions(
    team: &[&Character],
    candidates: &[&Character],
    event: &EventTemplate,
    escalated: bool,
) -> Vec<(usize, f64)> {
    let mut ranked: Vec<(usize, f64)> = candidates
        .iter()
        .enumerate()
        .map(|(i, hero)| {
            let mut with = team.to_vec();
            with.push(hero);
            (i, success_chance(&with, event, escalated).chance)
        })
        .collect();
    ranked.sort_by(|a, b| b.1.total_cmp(&a.1).then(a.0.cmp(&b.0)));
    ranked
}
