//! Every event template is whole: named, timed, placed on the map, asking for all five stats,
//! harder once escalated, and its conditions name themes some powerset actually has.

use paragon_radios::{CityMap, EventBook, Stat, StatTable};
use std::collections::BTreeSet;

#[test]
fn every_event_template_is_complete() {
    let book = EventBook::bundled().expect("events parse");
    let map = CityMap::bundled().expect("districts parse");
    let table = StatTable::bundled().expect("table parses");
    let themes_in_play: BTreeSet<_> = table.powersets.values().map(|set| set.theme).collect();
    assert!(!book.events.is_empty());

    let mut ids = BTreeSet::new();
    for event in &book.events {
        let name = &event.name;
        assert!(
            ids.insert(event.id.as_str()),
            "{} is listed twice",
            event.id
        );
        assert!(
            !event.id.trim().is_empty() && !name.trim().is_empty(),
            "{event:?}"
        );
        assert!(
            (1..=5).contains(&event.threat),
            "{name}: threat {}",
            event.threat
        );
        assert!(event.duration_seconds > 0, "{name} has no time limit");
        assert!(!event.story.trim().is_empty(), "{name} has no story");
        assert!(
            !event.escalation.story.trim().is_empty(),
            "{name}'s escalation has no story"
        );

        assert!(!event.districts.is_empty(), "{name} appears nowhere");
        for district in &event.districts {
            assert!(
                map.district(district).is_some(),
                "{name}: no district {district}"
            );
        }

        for stat in Stat::ALL {
            assert!(
                event.requirements.contains_key(&stat),
                "{name} leaves out {stat:?}"
            );
        }
        assert!(
            event.escalated_requirements().total() > event.requirements().total(),
            "{name} is no harder once escalated"
        );

        for condition in &event.conditions {
            assert!(
                !condition.reason.trim().is_empty(),
                "{name}: a condition with no reason"
            );
            assert!(
                themes_in_play.contains(&condition.theme),
                "{name}: no powerset is {:?}",
                condition.theme
            );
        }
    }
}

#[test]
fn a_higher_threat_asks_more_of_the_team() {
    let book = EventBook::bundled().expect("events parse");
    let mean = |threat: u8| {
        let totals: Vec<u32> = book
            .events
            .iter()
            .filter(|event| event.threat == threat)
            .map(|event| event.requirements().total())
            .collect();
        (!totals.is_empty()).then(|| f64::from(totals.iter().sum::<u32>()) / totals.len() as f64)
    };
    let means: Vec<f64> = (1..=5).filter_map(mean).collect();
    assert_eq!(means.len(), 5, "every threat level has an event");
    assert!(means.windows(2).all(|pair| pair[0] < pair[1]), "{means:?}");
}
