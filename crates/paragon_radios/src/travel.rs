//! Heroes crossing the map. Fliers and jumpers go straight there, runners and speedsters follow
//! the streets in right-angle legs, teleporters hop. Where a hero is comes from when they left
//! and the play time now, never from frames counted (the RustDesk rule). Distances are in the
//! map's own units, times in play milliseconds.

use crate::stat_table::TravelStyle;
use serde::{Deserialize, Serialize};

/// A runner's speed, in map units a second; the city is about 1500 across.
pub const RUN_SPEED: f64 = 12.0;
/// The street grid's block, for the right-angle legs.
pub const BLOCK: f64 = 150.0;
/// How far one teleport goes.
pub const HOP: f64 = 160.0;

/// Super speed beats flight even on a diagonal, where its street route is up to 1.41 times as long.
pub fn speed(style: TravelStyle) -> f64 {
    RUN_SPEED
        * match style {
            TravelStyle::Running => 1.0,
            TravelStyle::SuperJump | TravelStyle::Flight => 2.0,
            TravelStyle::SuperSpeed => 3.0,
            TravelStyle::Teleport => 4.0,
        }
}

/// The corners of the route, first `from`, last `to`.
pub fn travel_path(style: TravelStyle, from: [f64; 2], to: [f64; 2]) -> Vec<[f64; 2]> {
    match style {
        TravelStyle::Running | TravelStyle::SuperSpeed => streets(from, to),
        _ => vec![from, to],
    }
}

/// Alternate east-west and north-south legs, a block or less each way.
fn streets(from: [f64; 2], to: [f64; 2]) -> Vec<[f64; 2]> {
    let (dx, dy) = (to[0] - from[0], to[1] - from[1]);
    let steps = (dx.abs().max(dy.abs()) / BLOCK).ceil().max(1.0);
    let mut path = vec![from];
    let mut here = from;
    for step in 1..=steps as usize {
        let last = step == steps as usize;
        let x = if last { to[0] } else { here[0] + dx / steps };
        let y = if last { to[1] } else { here[1] + dy / steps };
        if dx != 0.0 {
            here = [x, here[1]];
            path.push(here);
        }
        if dy != 0.0 {
            here = [here[0], y];
            path.push(here);
        }
    }
    path
}

fn length(path: &[[f64; 2]]) -> f64 {
    path.windows(2)
        .map(|leg| (leg[1][0] - leg[0][0]).hypot(leg[1][1] - leg[0][1]))
        .sum()
}

#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct Trip {
    pub style: TravelStyle,
    pub from: [f64; 2],
    pub to: [f64; 2],
    pub departed_at: u64,
}

impl Trip {
    pub fn path(&self) -> Vec<[f64; 2]> {
        travel_path(self.style, self.from, self.to)
    }

    pub fn duration_ms(&self) -> u64 {
        (length(&self.path()) / speed(self.style) * 1000.0).ceil() as u64
    }

    pub fn arrives_at(&self) -> u64 {
        self.departed_at + self.duration_ms()
    }

    /// Where the hero is at play time `play`: home before leaving, there once arrived.
    pub fn position(&self, play: u64) -> [f64; 2] {
        if play >= self.arrives_at() {
            return self.to;
        }
        let elapsed = play.saturating_sub(self.departed_at) as f64 / 1000.0;
        let mut covered = speed(self.style) * elapsed;
        if self.style == TravelStyle::Teleport {
            covered = (covered / HOP).floor() * HOP;
        }
        let path = self.path();
        for leg in path.windows(2) {
            let span = (leg[1][0] - leg[0][0]).hypot(leg[1][1] - leg[0][1]);
            if covered <= span {
                let share = if span == 0.0 { 0.0 } else { covered / span };
                return [
                    leg[0][0] + (leg[1][0] - leg[0][0]) * share,
                    leg[0][1] + (leg[1][1] - leg[0][1]) * share,
                ];
            }
            covered -= span;
        }
        self.to
    }
}
