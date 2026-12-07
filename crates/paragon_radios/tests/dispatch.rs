//! Sent heroes go Available, Traveling, On a mission, Recovering, Available, all from the play
//! clock; a busy hero can't be sent again, and a call with a team on it stops counting down.

use paragon_radios::Character;
use paragon_radios::{
    availability_at, event_state_at, success_chance, Availability, Board, CityMap, DispatchError,
    EventBook, EventState, Outcome, Stat, StatLine, TravelStyle, MISSION_MS, RECOVER_FAILED_MS,
    RECOVER_MS,
};
use std::collections::BTreeSet;

const START: u64 = 1_800_000_000_000;

fn hero(name: &str, travel: TravelStyle, each: u32) -> Character {
    let mut stats = StatLine::default();
    for stat in Stat::ALL {
        stats.add(stat, each);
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

fn data() -> (EventBook, CityMap) {
    (
        EventBook::bundled().expect("events"),
        CityMap::bundled().expect("map"),
    )
}

/// A board with its first call live, and that call's id.
fn board(seed: u64) -> (Board, u64) {
    let (book, map) = data();
    let mut board = Board::new(seed, START);
    board.advance(START, &book, &map);
    let id = board.live(START)[0].0.id;
    (board, id)
}

#[test]
fn availability_at_walks_the_whole_cycle() {
    let (book, map) = data();
    let (mut board, call) = board(1);
    let flier = hero("Flier", TravelStyle::Flight, 30);
    let runner = hero("Runner", TravelStyle::Running, 30);
    let sent = board
        .dispatch(call, &[&flier, &runner], START + 1000, &book, &map)
        .expect("sent")
        .clone();
    let trip = |name: &str| {
        sent.heroes
            .iter()
            .find(|(n, _)| n == name)
            .expect("in team")
            .1
    };
    let (flier_in, runner_in) = (trip("Flier").arrives_at(), trip("Runner").arrives_at());
    assert!(flier_in < runner_in);
    assert_eq!(
        sent.engaged_at, runner_in,
        "the mission waits for the slowest"
    );
    assert_eq!(sent.ends_at, runner_in + MISSION_MS);
    let rest = match sent.outcome {
        Some(Outcome::Resolved) => RECOVER_MS,
        Some(Outcome::Failed) => RECOVER_FAILED_MS,
        None => panic!("sent in time"),
    };

    let at = |name: &str, play: u64| availability_at(board.dispatches(), name, play);
    assert_eq!(at("Flier", 999), Availability::Available, "before leaving");
    assert_eq!(at("Flier", 1000), Availability::Traveling);
    assert_eq!(at("Flier", flier_in - 1), Availability::Traveling);
    assert_eq!(
        at("Flier", flier_in),
        Availability::OnMission,
        "waiting on the scene"
    );
    assert_eq!(at("Runner", flier_in), Availability::Traveling);
    assert_eq!(at("Runner", runner_in), Availability::OnMission);
    assert_eq!(at("Runner", sent.ends_at - 1), Availability::OnMission);
    assert_eq!(at("Runner", sent.ends_at), Availability::Recovering);
    assert_eq!(
        at("Runner", sent.ends_at + rest - 1),
        Availability::Recovering
    );
    assert_eq!(at("Runner", sent.ends_at + rest), Availability::Available);
    assert_eq!(at("Someone else", flier_in), Availability::Available);
}

#[test]
fn a_busy_hero_cannot_join_a_team() {
    let (book, map) = data();
    let (mut board, call) = board(2);
    let ace = hero("Ace", TravelStyle::Teleport, 30);
    let pal = hero("Pal", TravelStyle::Teleport, 30);
    assert_eq!(
        board.dispatch(call, &[], START, &book, &map).err(),
        Some(DispatchError::NoTeam)
    );
    assert_eq!(
        board
            .dispatch(call, &[&ace, &ace], START, &book, &map)
            .err(),
        Some(DispatchError::Busy("Ace".into())),
        "one hero twice"
    );
    let sent = board
        .dispatch(call, &[&ace], START, &book, &map)
        .expect("sent")
        .clone();
    assert_eq!(
        board.dispatch(call, &[&pal], START + 10, &book, &map).err(),
        Some(DispatchError::AlreadySent)
    );

    // Wait for a second call while Ace is still away.
    let mut now = START;
    let other = loop {
        now += 1000;
        board.advance(now, &book, &map);
        if let Some((event, _)) = board.live(now).into_iter().find(|(e, _)| e.id != call) {
            break event.id;
        }
    };
    let ace_trip = sent.heroes.iter().find(|(n, _)| n == "Ace").expect("Ace").1;
    let free = START + sent.free_at(&ace_trip);
    assert!(now < free, "the second call came while Ace was busy");
    assert_eq!(
        board.dispatch(other, &[&pal, &ace], now, &book, &map).err(),
        Some(DispatchError::Busy("Ace".into()))
    );
    assert_eq!(
        board.availability("Pal", now),
        Availability::Available,
        "a refused team stays home"
    );
    assert!(board.dispatch(other, &[&pal], now, &book, &map).is_ok());
}

#[test]
fn a_call_with_a_team_on_it_stops_counting_down() {
    let (book, map) = data();
    let (mut board, call) = board(3);
    let duration = board.live(START)[0].0.duration_ms;
    let sent = board
        .dispatch(
            call,
            &[&hero("Quick", TravelStyle::Teleport, 30)],
            START,
            &book,
            &map,
        )
        .expect("sent")
        .clone();
    let event = board
        .events()
        .iter()
        .find(|e| e.id == call)
        .expect("call")
        .clone();
    let left = event.remaining_ms(sent.engaged_at);
    assert_eq!(
        event.remaining_ms(sent.ends_at - 1),
        left,
        "frozen on arrival"
    );
    assert!(event_state_at(&event, sent.ends_at - 1).is_live());
    let settled = match sent.outcome {
        Some(Outcome::Resolved) => EventState::Resolved,
        Some(Outcome::Failed) => EventState::Failed,
        None => panic!("sent in time"),
    };
    assert_eq!(event_state_at(&event, sent.ends_at), settled);
    assert_eq!(
        event_state_at(&event, duration * 10),
        settled,
        "never expires"
    );
}

#[test]
fn a_team_too_late_turns_back_when_the_call_runs_out() {
    let (book, map) = data();
    for seed in 0..40 {
        let (mut board, call) = board(seed);
        let event = board.live(START)[0].0.clone();
        let runs_out = event.spawned_at + event.duration_ms;
        let fast = hero("Fast", TravelStyle::Teleport, 30);
        let slow = hero("Slow", TravelStyle::Running, 30);
        // Late enough that the runner can't make it, early enough that the teleporter can.
        let sent_at = runs_out - 3_000;
        let plan = board
            .plan(call, &[&fast, &slow], START + sent_at, &book, &map)
            .expect("a late team can still go");
        let fast_trip = plan.heroes[0].1;
        let slow_trip = plan.heroes[1].1;
        if fast_trip.arrives_at() >= runs_out || slow_trip.arrives_at() <= runs_out {
            continue;
        }
        assert!(!plan.in_time, "seed {seed}");
        let sent = board
            .dispatch(call, &[&fast, &slow], START + sent_at, &book, &map)
            .expect("sent")
            .clone();
        assert!(sent.turned_back());
        assert_eq!(sent.ends_at, runs_out);

        let at = |name: &str, play: u64| availability_at(board.dispatches(), name, play);
        assert_eq!(at("Slow", runs_out - 1), Availability::Traveling);
        assert_eq!(
            at("Fast", runs_out - 1),
            Availability::OnMission,
            "waiting there"
        );
        assert_eq!(at("Slow", runs_out), Availability::Returning);
        assert_eq!(at("Fast", runs_out), Availability::Returning);
        assert_eq!(
            event_state_at(&board.events()[0], runs_out),
            EventState::Expired,
            "the call runs out with the team still on the road"
        );

        for (name, trip) in [("Fast", fast_trip), ("Slow", slow_trip)] {
            let home = sent.way_home(&trip).expect("heading home");
            assert_eq!(home.from, trip.position(runs_out), "turns back where it is");
            assert_eq!(home.to, map.base.at);
            assert_eq!(sent.free_at(&trip), home.arrives_at(), "no recovery");
            assert_eq!(at(name, home.arrives_at() - 1), Availability::Returning);
            assert_eq!(at(name, home.arrives_at()), Availability::Available);
            assert_eq!(sent.leg(&trip, home.arrives_at() - 1), Some(home));
            assert_eq!(sent.leg(&trip, home.arrives_at()), None, "off the map");
        }
        return;
    }
    panic!("no seed gave a call where one hero makes it and one doesn't");
}

#[test]
fn a_stalled_screen_sees_the_same_missions() {
    let (book, map) = data();
    let team = [
        hero("A", TravelStyle::Running, 6),
        hero("B", TravelStyle::SuperSpeed, 6),
    ];
    let refs: Vec<&Character> = team.iter().collect();
    let sent_at = START + 2000;
    let end = START + 30 * 60_000;

    let (mut every_second, call) = board(7);
    let mut now = START;
    while now <= end {
        if now == sent_at {
            every_second
                .dispatch(call, &refs, now, &book, &map)
                .expect("sent");
        }
        every_second.advance(now, &book, &map);
        now += 1000;
    }
    let (mut rarely, _) = board(7);
    rarely
        .dispatch(call, &refs, sent_at, &book, &map)
        .expect("sent");
    rarely.advance(end, &book, &map);
    assert_eq!(every_second, rarely);
}

#[test]
fn a_pause_holds_heroes_where_they_are() {
    let (book, map) = data();
    let (mut board, call) = board(8);
    let runner = hero("Runner", TravelStyle::Running, 30);
    board
        .dispatch(call, &[&runner], START, &book, &map)
        .expect("sent");
    board.hold(START + 2000);
    let later = START + 60 * 60_000;
    board.advance(later, &book, &map);
    assert_eq!(board.availability("Runner", later), Availability::Traveling);
}

/// The roll is fair: across many calls, a team wins about as often as its odds say.
#[test]
fn teams_win_about_as_often_as_their_odds() {
    let (book, map) = data();
    let team = [
        hero("Mid", TravelStyle::Teleport, 4),
        hero("Mate", TravelStyle::Teleport, 4),
    ];
    let refs: Vec<&Character> = team.iter().collect();
    let (mut expected, mut won, mut sent) = (0.0, 0, 0);
    for seed in 0..4000 {
        let (mut board, call) = board(seed);
        let event = board.live(START)[0].0.clone();
        let template = book
            .events
            .iter()
            .find(|t| t.id == event.template)
            .expect("known");
        let Ok(dispatch) = board.dispatch(call, &refs, START, &book, &map) else {
            continue;
        };
        let escalated = event.share_left(dispatch.engaged_at) <= paragon_radios::ESCALATES_AT;
        expected += success_chance(&refs, template, escalated).chance;
        won += u32::from(dispatch.outcome == Some(Outcome::Resolved));
        sent += 1;
    }
    let rate = f64::from(won) / f64::from(sent);
    let mean = expected / f64::from(sent);
    assert!(sent > 3900);
    assert!(
        (rate - mean).abs() < 0.03,
        "won {rate:.3}, odds averaged {mean:.3}"
    );
}

#[test]
fn a_failed_call_takes_longer_to_recover_from() {
    let (book, map) = data();
    let team = [hero("Even", TravelStyle::Teleport, 4)];
    let refs: Vec<&Character> = team.iter().collect();
    let mut seen = BTreeSet::new();
    for seed in 0..200 {
        let (mut board, call) = board(seed);
        let sent = board
            .dispatch(call, &refs, START, &book, &map)
            .expect("sent")
            .clone();
        let rest = match sent.outcome {
            Some(Outcome::Resolved) => RECOVER_MS,
            Some(Outcome::Failed) => RECOVER_FAILED_MS,
            None => panic!("sent in time"),
        };
        let at = |play| availability_at(board.dispatches(), "Even", play);
        assert_eq!(
            at(sent.ends_at + rest - 1),
            Availability::Recovering,
            "seed {seed}"
        );
        assert_eq!(
            at(sent.ends_at + rest),
            Availability::Available,
            "seed {seed}"
        );
        seen.insert(format!("{:?}", sent.outcome));
    }
    assert_eq!(seen.len(), 2, "both outcomes came up");
}

#[test]
fn a_plan_is_what_sending_would_do() {
    let (book, map) = data();
    let (mut board, call) = board(5);
    let team = [
        hero("P", TravelStyle::Flight, 5),
        hero("Q", TravelStyle::Running, 5),
    ];
    let refs: Vec<&Character> = team.iter().collect();
    let before = board.clone();
    let plan = board
        .plan(call, &refs, START + 500, &book, &map)
        .expect("plan");
    assert_eq!(board, before, "planning changes nothing");
    let sent = board
        .dispatch(call, &refs, START + 500, &book, &map)
        .expect("sent")
        .clone();
    assert_eq!(plan.heroes, sent.heroes);
    assert_eq!(plan.engaged_at, sent.engaged_at);
}
