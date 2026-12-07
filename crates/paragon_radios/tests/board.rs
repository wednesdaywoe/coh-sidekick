//! Calls run on the wall clock: they escalate with 30% of their time left and expire at zero,
//! a pause stops the count, and a stalled screen that checks in rarely sees the same city as
//! one checking every second.

use paragon_radios::{
    event_state_at, Board, CityMap, EventBook, EventState, LiveEvent, Outcome, LIVE_LIMIT,
    NEW_FOR_MS, SPAWN_EVERY_MS,
};
use std::collections::BTreeSet;

const START: u64 = 1_800_000_000_000;

fn call(duration_ms: u64) -> LiveEvent {
    LiveEvent {
        id: 1,
        template: "hellion-arson".into(),
        district: "atlas-park".into(),
        spawned_at: 10_000,
        duration_ms,
        settled: None,
        engaged_at: None,
    }
}

#[test]
fn escalates_at_thirty_percent_left() {
    let event = call(100_000);
    let at = |elapsed: u64| event_state_at(&event, 10_000 + elapsed);
    assert_eq!(at(0), EventState::Spawned);
    assert_eq!(at(NEW_FOR_MS), EventState::Active);
    assert_eq!(at(69_999), EventState::Active);
    assert_eq!(at(70_000), EventState::Escalated);
    assert_eq!(at(99_999), EventState::Escalated);
    assert_eq!(at(100_000), EventState::Expired);
}

#[test]
fn a_settled_call_keeps_its_outcome() {
    let mut event = call(100_000);
    event.settled = Some((Outcome::Resolved, 50_000));
    assert_eq!(event_state_at(&event, 40_000), EventState::Active);
    assert_eq!(event_state_at(&event, 50_000), EventState::Resolved);
    assert_eq!(event_state_at(&event, 500_000), EventState::Resolved);
    event.settled = Some((Outcome::Failed, 50_000));
    assert_eq!(event_state_at(&event, 60_000), EventState::Failed);
}

fn data() -> (EventBook, CityMap) {
    (
        EventBook::bundled().expect("events"),
        CityMap::bundled().expect("map"),
    )
}

#[test]
fn a_stalled_screen_sees_the_same_city() {
    let (book, map) = data();
    let end = START + 40 * 60_000;
    let mut every_second = Board::new(7, START);
    let mut now = START;
    while now <= end {
        every_second.advance(now, &book, &map);
        now += 1000;
    }
    let mut rarely = Board::new(7, START);
    rarely.advance(START + 13 * 60_000 + 417, &book, &map);
    rarely.advance(end, &book, &map);
    assert_eq!(every_second, rarely);
    assert!(!every_second.events().is_empty());
}

#[test]
fn a_pause_stops_the_count() {
    let (book, map) = data();
    let mut board = Board::new(3, START);
    board.advance(START + 60_000, &book, &map);
    let before: Vec<(u64, u64)> = board
        .live(START + 60_000)
        .iter()
        .map(|(event, _)| (event.id, event.remaining_ms(board.play_ms(START + 60_000))))
        .collect();
    assert!(!before.is_empty());

    board.hold(START + 60_000);
    let later = START + 60_000 + 30 * 60_000;
    board.advance(later, &book, &map);
    let after: Vec<(u64, u64)> = board
        .live(later)
        .iter()
        .map(|(event, _)| (event.id, event.remaining_ms(board.play_ms(later))))
        .collect();
    assert_eq!(before, after, "nothing moved in half an hour of pause");

    board.step_away(later);
    board.come_back(later + 5000);
    assert!(
        board.is_paused(),
        "coming back does not undo the player's pause"
    );
    board.release(later + 5000);
    assert!(!board.is_paused());
}

#[test]
fn the_radio_never_overloads_the_city() {
    let (book, map) = data();
    for seed in 0..20 {
        let mut board = Board::new(seed, START);
        let mut now = START;
        while now < START + 3 * 60 * 60_000 {
            board.advance(now, &book, &map);
            let live = board.live(now);
            assert!(live.len() <= LIVE_LIMIT, "seed {seed}: {} live", live.len());
            let districts: BTreeSet<&str> = live
                .iter()
                .map(|(event, _)| event.district.as_str())
                .collect();
            let templates: BTreeSet<&str> = live
                .iter()
                .map(|(event, _)| event.template.as_str())
                .collect();
            assert_eq!(districts.len(), live.len(), "seed {seed}: a district twice");
            assert_eq!(templates.len(), live.len(), "seed {seed}: a call twice");
            for (event, _) in &live {
                let template = book
                    .events
                    .iter()
                    .find(|t| t.id == event.template)
                    .expect("known");
                assert!(template.districts.contains(&event.district));
            }
            now += SPAWN_EVERY_MS / 3;
        }
    }
}

#[test]
fn only_a_live_call_can_be_settled() {
    let (book, map) = data();
    let mut board = Board::new(11, START);
    board.advance(START, &book, &map);
    let id = board.live(START)[0].0.id;
    assert!(board.settle(id, Outcome::Resolved, START + 1000));
    assert!(
        !board.settle(id, Outcome::Failed, START + 2000),
        "already settled"
    );
    assert!(board
        .live(START + 2000)
        .iter()
        .all(|(event, _)| event.id != id));
}
