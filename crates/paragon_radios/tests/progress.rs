//! Heroes level from mission experience, a point to place for each level, and every mission
//! pays its heroes exactly once.

use paragon_radios::{
    experience_for, success_chance, Board, Character, CityMap, EventBook, Outcome, Progress,
    Recruit, Roster, Stat, StatLine, TravelStyle, EXPERIENCE_PER_THREAT, MAX_LEVEL, MISSION_MS,
};
use std::collections::BTreeSet;

const START: u64 = 1_800_000_000_000;

fn character(name: &str, travel: TravelStyle) -> Character {
    let mut stats = StatLine::default();
    for stat in Stat::ALL {
        stats.add(stat, 3);
    }
    Character {
        name: name.into(),
        archetype: "blaster".into(),
        origin: None,
        points: stats,
        stats,
        themes: BTreeSet::new(),
        travel,
        portrait_url: None,
        portrait_frame: None,
    }
}

fn roster(names: &[&str]) -> Roster {
    let mut roster = Roster::default();
    for name in names {
        roster
            .add(Recruit::new(
                character(name, TravelStyle::Flight),
                String::new(),
            ))
            .expect("room");
    }
    roster
}

fn progress(roster: &Roster, name: &str) -> Progress {
    roster
        .recruits()
        .iter()
        .find(|r| r.character.name == name)
        .expect("on the roster")
        .progress
}

#[test]
fn experience_reaches_each_level_at_its_threshold_and_stops_at_the_top() {
    let mut roster = roster(&["Ace"]);
    assert_eq!(Progress::needed_for(1), 0);
    assert_eq!(roster.gain_experience("Ace", 199), 0);
    assert_eq!(progress(&roster, "Ace").level, 1);
    assert_eq!(roster.gain_experience("Ace", 1), 1, "200 reaches level 2");
    assert_eq!(roster.gain_experience("Ace", 399), 0);
    assert_eq!(roster.gain_experience("Ace", 1), 1, "600 reaches level 3");
    assert_eq!(
        roster.gain_experience("ace", Progress::needed_for(6) - 600),
        3,
        "one big payout can reach several levels, and names match in any case"
    );
    assert_eq!(progress(&roster, "Ace").level, 6);
    roster.gain_experience("Ace", 1_000_000);
    assert_eq!(progress(&roster, "Ace").level, MAX_LEVEL);
    assert_eq!(roster.gain_experience("Nobody", 500), 0);

    for level in 1..MAX_LEVEL {
        assert!(
            Progress::needed_for(level + 1) > Progress::needed_for(level),
            "each level takes more"
        );
    }
}

#[test]
fn a_hero_places_one_point_a_level_and_can_take_them_back() {
    let mut roster = roster(&["Ace"]);
    assert!(
        !roster.spend_stat_point("Ace", Stat::Offense),
        "level 1 has none"
    );
    roster.gain_experience("Ace", Progress::needed_for(3));
    assert_eq!(progress(&roster, "Ace").unspent(), 2);
    assert!(roster.spend_stat_point("Ace", Stat::Offense));
    assert!(roster.spend_stat_point("Ace", Stat::Offense));
    assert!(!roster.spend_stat_point("Ace", Stat::Control), "all placed");
    assert!(
        !roster.return_stat_point("Ace", Stat::Control),
        "nothing placed there"
    );
    assert!(roster.return_stat_point("Ace", Stat::Offense));
    assert!(roster.spend_stat_point("Ace", Stat::Control));

    let recruit = &roster.recruits()[0];
    let hero = recruit.hero();
    assert_eq!(hero.stats.get(Stat::Offense), 4);
    assert_eq!(hero.stats.get(Stat::Control), 4);
    assert_eq!(
        recruit.character.stats.get(Stat::Offense),
        3,
        "own stats untouched"
    );

    let book = EventBook::bundled().expect("events");
    let event = &book.events[0];
    assert!(
        success_chance(&[&hero], event, false).chance
            >= success_chance(&[&recruit.character], event, false).chance,
        "placed points count toward the odds"
    );
}

#[test]
fn a_roster_saved_with_progress_comes_back_and_an_impossible_one_is_refused() {
    let mut roster = roster(&["Ace"]);
    roster.gain_experience("Ace", Progress::needed_for(2));
    roster.spend_stat_point("Ace", Stat::Support);
    assert_eq!(Roster::decode(&roster.encode()), Some(roster.clone()));

    let old = roster.encode().replace(r#","spent":[0,0,0,1,0]"#, "");
    assert_ne!(old, roster.encode(), "the old shape has no placed points");
    let loaded = Roster::decode(&old).expect("rosters from before stat points load");
    assert_eq!(progress(&loaded, "Ace").unspent(), 1);

    let cheat = roster
        .encode()
        .replace(r#""spent":[0,0,0,1,0]"#, r#""spent":[0,0,0,9,0]"#);
    assert_eq!(Roster::decode(&cheat), None, "more points than levels");
}

#[test]
fn each_mission_pays_its_heroes_once_when_it_ends() {
    let book = EventBook::bundled().expect("events");
    let map = CityMap::bundled().expect("map");
    let mut seen = BTreeSet::new();
    for seed in 0..40 {
        let mut board = Board::new(seed, START);
        board.advance(START, &book, &map);
        let call = board.live(START)[0].0.id;
        let (a, b) = (
            character("A", TravelStyle::Teleport),
            character("B", TravelStyle::Flight),
        );
        let sent = board
            .dispatch(call, &[&a, &b], START, &book, &map)
            .expect("sent")
            .clone();
        let outcome = sent.outcome.expect("in time");
        assert!(board
            .collect_experience(START + sent.ends_at - 1)
            .is_empty());
        let payouts = board.collect_experience(START + sent.ends_at);
        assert_eq!(payouts.len(), 1);
        assert_eq!(payouts[0].call, call);
        assert_eq!(payouts[0].outcome, Some(outcome));
        let paid: Vec<(String, u32)> = payouts[0]
            .heroes
            .iter()
            .map(|hero| (hero.clone(), payouts[0].experience))
            .collect();
        let amount = experience_for(sent.threat, outcome);
        assert_eq!(
            paid,
            vec![("A".to_string(), amount), ("B".to_string(), amount)]
        );
        assert!(
            board
                .collect_experience(START + sent.ends_at + 1)
                .is_empty(),
            "paid once"
        );
        let full = EXPERIENCE_PER_THREAT * u32::from(sent.threat);
        assert_eq!(
            amount,
            match outcome {
                Outcome::Resolved => full,
                Outcome::Failed => full / 4,
            }
        );
        board.advance(START + sent.ends_at + 60 * 60_000, &book, &map);
        assert!(
            board
                .collect_experience(START + sent.ends_at + 60 * 60_000)
                .is_empty(),
            "dropped after paying, never paid again"
        );
        seen.insert(format!("{outcome:?}"));
    }
    assert_eq!(seen.len(), 2, "both outcomes came up");
}

#[test]
fn a_mission_not_yet_paid_is_kept_until_it_is() {
    let book = EventBook::bundled().expect("events");
    let map = CityMap::bundled().expect("map");
    let mut board = Board::new(3, START);
    board.advance(START, &book, &map);
    let call = board.live(START)[0].0.id;
    let a = character("A", TravelStyle::Teleport);
    let sent = board
        .dispatch(call, &[&a], START, &book, &map)
        .expect("sent")
        .clone();
    // Hours pass without anyone collecting, as when the roster has not loaded yet.
    let late = START + sent.ends_at + 5 * 60 * 60_000;
    board.advance(late, &book, &map);
    assert_eq!(board.collect_experience(late).len(), 1);
}

#[test]
fn a_team_that_turned_back_earns_nothing() {
    let book = EventBook::bundled().expect("events");
    let map = CityMap::bundled().expect("map");
    let mut board = Board::new(4, START);
    board.advance(START, &book, &map);
    let event = board.live(START)[0].0.clone();
    let runs_out = event.spawned_at + event.duration_ms;
    let slow = character("Slow", TravelStyle::Running);
    let sent = board
        .dispatch(event.id, &[&slow], START + runs_out - 1000, &book, &map)
        .expect("sent")
        .clone();
    assert!(sent.turned_back());
    let paid = board.collect_experience(START + runs_out + MISSION_MS);
    assert_eq!(paid.len(), 1, "reported, so the map knows they're done");
    assert_eq!((paid[0].outcome, paid[0].experience), (None, 0));
}
