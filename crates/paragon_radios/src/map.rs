//! Paragon City's districts: the owner's names and a pin on the map art for each, authored in
//! `hand-data/paragon-radios-districts.json`. Pins are in the map's own units.

use serde::Deserialize;

const BUNDLED: &str = include_str!("../../../hand-data/paragon-radios-districts.json");

#[derive(Debug, Clone, PartialEq, Deserialize)]
pub struct District {
    pub id: String,
    pub name: String,
    /// The name the game shows, where it differs: Baumtown is "Boomtown" in game.
    #[serde(default)]
    pub in_game: Option<String>,
    pub pin: [f64; 2],
}

#[derive(Debug, Clone, PartialEq, Deserialize)]
pub struct CityMap {
    pub width: f64,
    pub height: f64,
    pub districts: Vec<District>,
}

impl CityMap {
    pub fn bundled() -> Result<CityMap, serde_json::Error> {
        serde_json::from_str(BUNDLED)
    }

    pub fn label(district: &District) -> String {
        match &district.in_game {
            Some(in_game) => format!("{} (in game: {in_game})", district.name),
            None => district.name.clone(),
        }
    }

    pub fn district(&self, id: &str) -> Option<&District> {
        self.districts.iter().find(|district| district.id == id)
    }

    /// A pin as a share of the map's width and height, for placing it over the art at any size.
    pub fn place(&self, district: &District) -> (f64, f64) {
        (district.pin[0] / self.width, district.pin[1] / self.height)
    }
}
