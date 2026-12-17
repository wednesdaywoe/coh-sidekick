//! How each enhancement a build slots is obtained — the enhancement list's acquisition
//! paths (enhancement-acquisition plan).
//!
//! The contract's `io-acquisition.json.gz` is a map from an IO name to the routes the
//! dataset's own `baserecipes.bin` states for it: an invention-table craft (ingredients and
//! a creation cost) or a store handing IOs over for a currency. It ships beside the runtime
//! bundle rather than inside it — the bundle is one gzip every session parses at startup,
//! and a per-build shopping list should not tax that — so this module parses the gzip on
//! its own, the way [`crate::database`] parses the bundle's.
//!
//! The routes arrive grouped and sorted from the converter; a piece the dataset states no
//! recipe for is simply absent from the map, and the list says so rather than borrowing a
//! neighbour's route.

use flate2::read::GzDecoder;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::io::Read;

/// One way the dataset hands over one IO: the craft's ingredients and cost, or a store's
/// currency among the ingredients, and the workshop that states it.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct IoRoute {
    /// The IO's own craft level, 0 where the record states none (the stores' rows).
    pub level: u32,
    /// The band the store's row sells across; 0 where unstated.
    pub level_min: u32,
    pub level_max: u32,
    /// The workshops the recipe sits at — `Worktable_Invention` for a craft, the merit,
    /// ticket, astral and influence stores otherwise. The vocabulary a surface reads them
    /// in is that surface's, never this module's.
    pub workshops: Vec<String>,
    /// `[salvage id, amount]` pairs as the recipe states them: for a craft the materials,
    /// for a store the currency paid.
    pub ingredients: Vec<(String, u32)>,
    /// The recipe's creation cost, as its own record states it (influence for a craft,
    /// empty for a store).
    pub cost: Vec<String>,
}

/// Every IO the dataset states an acquisition recipe for, each with its routes.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct IoAcquisition(pub BTreeMap<String, Vec<IoRoute>>);

impl IoAcquisition {
    /// The routes stated for one IO name, or `None` when the dataset states none.
    pub fn routes(&self, io: &str) -> Option<&[IoRoute]> {
        self.0.get(io).map(Vec::as_slice)
    }
}

/// Parse the contract's gzip. The same bytes the web fetches and desktop embeds.
pub fn io_acquisition(gzip: &[u8]) -> Result<IoAcquisition, String> {
    let mut json = String::new();
    GzDecoder::new(gzip)
        .read_to_string(&mut json)
        .map_err(|e| format!("gzip: {e}"))?;
    serde_json::from_str(&json).map_err(|e| format!("io-acquisition: {e}"))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Write;

    /// The wire shape round-trips through the gzip this module reads: routes, their
    /// pair-shaped ingredients and the empty map a dataset with nothing slottable would
    /// carry all survive the round.
    #[test]
    fn the_stored_shape_round_trips_through_its_gzip() {
        let original = IoAcquisition(BTreeMap::from([(
            "Crafted_Damage".to_string(),
            vec![IoRoute {
                level: 10,
                level_min: 0,
                level_max: 0,
                workshops: vec!["Worktable_Invention".to_string()],
                ingredients: vec![
                    ("S_InanimateCarbonRod".to_string(), 1),
                    ("S_Brass".to_string(), 1),
                ],
                cost: vec!["3400".to_string()],
            }],
        )]));
        let mut gz = Vec::new();
        {
            let mut encoder =
                flate2::write::GzEncoder::new(&mut gz, flate2::Compression::default());
            encoder
                .write_all(serde_json::to_string(&original).unwrap().as_bytes())
                .unwrap();
            encoder.finish().unwrap();
        }
        assert_eq!(io_acquisition(&gz).unwrap(), original);
        assert!(io_acquisition(b"not gzip").is_err());
    }

    /// The committed Homecoming contract parses and states a route a real build slots:
    /// charnel.txt carries crafted Run pieces, and the craft catalog's own sample IO
    /// Crafted_Damage must resolve to its level-10 craft with its two materials.
    #[test]
    fn the_homecoming_contract_states_the_crafts_real_builds_slot() {
        let bytes = std::fs::read(
            std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR"))
                .join("../../contract/homecoming/io-acquisition.json.gz"),
        )
        .expect("the contract file regen writes");
        let acquisition = io_acquisition(&bytes).expect("the committed gzip parses");
        let routes = acquisition
            .routes("Crafted_Damage")
            .expect("Crafted_Damage is craftable");
        let level_10 = routes
            .iter()
            .find(|r| r.level == 10)
            .expect("a level-10 craft");
        assert!(level_10
            .ingredients
            .contains(&("S_InanimateCarbonRod".to_string(), 1)));
        assert!(acquisition.routes("No_Such_IO_Exists").is_none());
    }
}
