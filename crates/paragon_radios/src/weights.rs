//! Each archetype's multiplier per stat: its level 50 value in the server's own AT modifier
//! tables over the average archetype's, so a Tanker's Defense outweighs a Scrapper's. Which
//! tables feed which stat is design, in the stat table's `archetype_weights`.

use crate::character::{CharacterError, REQUIRED_LEVEL};
use crate::stat_table::{Stat, StatTable};
use coh_data::AtTables;

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Weights([f64; 5]);

impl Weights {
    pub fn get(&self, stat: Stat) -> f64 {
        self.0[stat.index()]
    }
}

pub fn archetype_weights(
    table: &StatTable,
    at_tables: &AtTables,
    archetype: &str,
) -> Result<Weights, CharacterError> {
    let mut weights = [1.0; 5];
    for stat in Stat::ALL {
        let names = table
            .archetype_weights
            .get(&stat)
            .ok_or(CharacterError::NoWeightsFor { stat })?;
        if names.is_empty() {
            continue;
        }
        let own = modifier(at_tables, archetype, names)?;
        let all = at_tables
            .archetype_names()
            .map(|other| modifier(at_tables, other, names))
            .collect::<Result<Vec<f64>, _>>()?;
        let mean = all.iter().sum::<f64>() / all.len() as f64;
        weights[stat.index()] = own / mean;
    }
    Ok(Weights(weights))
}

/// The largest of the named tables at level 50, by size: damage tables are stored negative.
fn modifier(
    at_tables: &AtTables,
    archetype: &str,
    names: &[String],
) -> Result<f64, CharacterError> {
    names
        .iter()
        .map(|name| {
            at_tables
                .get_table_value(archetype, name, i32::from(REQUIRED_LEVEL))
                .map(f64::abs)
                .ok_or_else(|| CharacterError::NoModifierTable {
                    archetype: archetype.to_owned(),
                    table: name.clone(),
                })
        })
        .try_fold(0.0_f64, |best, value| Ok(best.max(value?)))
}
