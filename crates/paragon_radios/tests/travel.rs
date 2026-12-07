//! Heroes cross the city by their travel style: speedsters and runners keep to right-angle
//! street legs, the rest go straight, and on any equal distance teleport beats super speed beats
//! flight and super jump, which beat running.

use paragon_radios::{travel_path, CityMap, TravelStyle, Trip, HOP};

const ALL: [TravelStyle; 5] = [
    TravelStyle::Running,
    TravelStyle::SuperJump,
    TravelStyle::Flight,
    TravelStyle::SuperSpeed,
    TravelStyle::Teleport,
];

/// SplitMix64, so a failure names a seed that reproduces it.
struct Dice(u64);

impl Dice {
    fn unit(&mut self) -> f64 {
        self.0 = self.0.wrapping_add(0x9E37_79B9_7F4A_7C15);
        let mut z = self.0;
        z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
        ((z ^ (z >> 31)) >> 11) as f64 / (1u64 << 53) as f64
    }

    fn point(&mut self) -> [f64; 2] {
        [self.unit() * 1524.0, self.unit() * 1314.0]
    }
}

fn trip(style: TravelStyle, from: [f64; 2], to: [f64; 2]) -> Trip {
    Trip {
        style,
        from,
        to,
        departed_at: 60_000,
    }
}

#[test]
fn super_speed_moves_only_in_right_angles() {
    let mut dice = Dice(5);
    for round in 0..5000 {
        let (from, to) = (dice.point(), dice.point());
        for style in [TravelStyle::SuperSpeed, TravelStyle::Running] {
            let path = travel_path(style, from, to);
            assert_eq!(path.first(), Some(&from), "round {round}");
            assert_eq!(path.last(), Some(&to), "round {round}");
            let mut previous_axis = None;
            for leg in path.windows(2) {
                let moved = [leg[0][0] != leg[1][0], leg[0][1] != leg[1][1]];
                assert!(moved[0] ^ moved[1], "round {round}: {style:?} leg {leg:?}");
                assert_ne!(previous_axis, Some(moved[0]), "round {round}: no turn");
                previous_axis = Some(moved[0]);
            }
            // Every point on the way, not just the corners, stays on those legs.
            let trip = trip(style, from, to);
            for tenth in 0..=10 {
                let at = trip.position(trip.departed_at + trip.duration_ms() * tenth / 10);
                assert!(
                    path.windows(2).any(|leg| on_leg(leg, at)),
                    "round {round}: {style:?} off the streets at {at:?}"
                );
            }
        }
        for style in [
            TravelStyle::Flight,
            TravelStyle::SuperJump,
            TravelStyle::Teleport,
        ] {
            assert_eq!(travel_path(style, from, to), vec![from, to]);
        }
    }
}

fn on_leg(leg: &[[f64; 2]], at: [f64; 2]) -> bool {
    let within = |a: f64, b: f64, v: f64| a.min(b) - 1e-6 <= v && v <= a.max(b) + 1e-6;
    let cross = (leg[1][0] - leg[0][0]) * (at[1] - leg[0][1])
        - (leg[1][1] - leg[0][1]) * (at[0] - leg[0][0]);
    cross.abs() < 1e-6 && within(leg[0][0], leg[1][0], at[0]) && within(leg[0][1], leg[1][1], at[1])
}

#[test]
fn faster_styles_arrive_first_over_equal_distances() {
    let mut dice = Dice(9);
    for round in 0..5000 {
        let from = dice.point();
        let distance = 1.0 + dice.unit() * 1500.0;
        let angle = dice.unit() * std::f64::consts::TAU;
        let to = [
            from[0] + distance * angle.cos(),
            from[1] + distance * angle.sin(),
        ];
        let ms = ALL.map(|style| trip(style, from, to).duration_ms());
        let [run, jump, fly, speedster, port] = ms;
        assert_eq!(jump, fly, "round {round}");
        assert!(
            run > fly && fly > speedster && speedster > port,
            "round {round}, {distance:.0} at {angle:.2}: {ms:?}"
        );
    }
}

#[test]
fn a_hero_is_where_the_clock_says() {
    let mut dice = Dice(13);
    for round in 0..2000 {
        let (from, to) = (dice.point(), dice.point());
        for style in ALL {
            let trip = trip(style, from, to);
            assert_eq!(trip.position(0), from, "round {round}: home before leaving");
            assert_eq!(trip.position(trip.departed_at), from, "round {round}");
            assert_eq!(trip.position(trip.arrives_at()), to, "round {round}");
            assert_eq!(trip.position(trip.arrives_at() + 999_999), to);

            let mut gone = 0.0;
            let mut previous = from;
            for tenth in 1..10 {
                let at = trip.position(trip.departed_at + trip.duration_ms() * tenth / 10);
                let step = (at[0] - previous[0]).hypot(at[1] - previous[1]);
                gone += step;
                previous = at;
                if style == TravelStyle::Teleport {
                    let out = (at[0] - from[0]).hypot(at[1] - from[1]);
                    let hops = out / HOP;
                    assert!((hops - hops.round()).abs() < 1e-6, "round {round}: mid-hop");
                }
            }
            let straight = (to[0] - from[0]).hypot(to[1] - from[1]);
            assert!(gone <= straight * 1.5, "round {round}: {style:?} wandered");
        }
    }
}

#[test]
fn the_base_is_in_its_district_and_every_call_is_a_trip_away() {
    let map = CityMap::bundled().expect("map");
    assert!(map.district(&map.base.district).is_some());
    for district in &map.districts {
        let trip = trip(TravelStyle::Teleport, map.base.at, district.pin);
        assert!(
            trip.duration_ms() > 0,
            "{} is no trip at all",
            district.name
        );
    }
}
