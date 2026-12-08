//! Who speaks when: someone from the team as a mission ends, partner lines only for pairs who
//! keep going out together, someone idle between missions; and the log keeps the last fifty.

use paragon_radios::{
    after_mission, downtime_line, Character, ChatLog, ChatterBook, PersonalityTag, Recruit, Roster,
    Said, StatLine, TravelStyle, Trigger, Voice, BUBBLE_MS, DISTRICT, LOG_SIZE, PAIRED_AFTER,
    PARTNER,
};
use std::collections::BTreeSet;

const HUMOROUS: &[PersonalityTag] = &[PersonalityTag::Humorous];
const STOIC: &[PersonalityTag] = &[PersonalityTag::Stoic];

/// Every line this tag could say at this moment, blanks filled with any of `partners`.
fn could_say(
    book: &ChatterBook,
    tags: &[PersonalityTag],
    trigger: Trigger,
    partners: &[&str],
    district: &str,
) -> BTreeSet<String> {
    let mut lines = BTreeSet::new();
    for tag in tags {
        for line in book.bank(*tag, trigger) {
            for partner in partners {
                lines.insert(line.replace(PARTNER, partner).replace(DISTRICT, district));
            }
        }
    }
    lines
}

#[test]
fn someone_on_the_team_with_a_personality_speaks_as_a_mission_ends() {
    let book = ChatterBook::bundled().expect("chatter");
    let team = [
        Voice {
            name: "Ace",
            tags: HUMOROUS,
        },
        Voice {
            name: "Quiet",
            tags: &[],
        },
        Voice {
            name: "Rock",
            tags: STOIC,
        },
    ];
    let never = |_: &str, _: &str| 0;
    let won_ace = could_say(
        &book,
        HUMOROUS,
        Trigger::Won,
        &["Quiet", "Rock"],
        "Kings Row",
    );
    let won_rock = could_say(&book, STOIC, Trigger::Won, &["Ace", "Quiet"], "Kings Row");
    let lost_ace = could_say(
        &book,
        HUMOROUS,
        Trigger::Lost,
        &["Quiet", "Rock"],
        "Kings Row",
    );
    let mut speakers = BTreeSet::new();
    for seed in 0..300 {
        let (who, line) =
            after_mission(&book, &team, true, "Kings Row", never, seed).expect("someone speaks");
        match who.as_str() {
            "Ace" => assert!(won_ace.contains(&line), "{line}"),
            "Rock" => assert!(won_rock.contains(&line), "{line}"),
            _ => panic!("{who} has no personality"),
        }
        speakers.insert(who);
        let (who, line) =
            after_mission(&book, &team, false, "Kings Row", never, seed).expect("someone speaks");
        if who == "Ace" {
            assert!(lost_ace.contains(&line), "a lost line: {line}");
        }
    }
    assert_eq!(speakers.len(), 2, "both get a turn");
    let quiet = [Voice {
        name: "Quiet",
        tags: &[],
    }];
    assert_eq!(
        after_mission(&book, &quiet, true, "Kings Row", never, 1),
        None
    );
}

#[test]
fn partner_lines_start_after_three_missions_together_and_come_about_half_the_time() {
    let book = ChatterBook::bundled().expect("chatter");
    let team = [
        Voice {
            name: "Ace",
            tags: HUMOROUS,
        },
        Voice {
            name: "Pal",
            tags: &[],
        },
    ];
    let paired = could_say(&book, HUMOROUS, Trigger::Paired, &["Pal"], "Kings Row");
    for times in 0..=PAIRED_AFTER + 2 {
        let together = |_: &str, _: &str| times;
        let partner_lines = (0..400)
            .filter(|seed| {
                let (_, line) =
                    after_mission(&book, &team, true, "Kings Row", together, *seed).expect("line");
                paired.contains(&line)
            })
            .count();
        if times < PAIRED_AFTER {
            assert_eq!(partner_lines, 0, "{times} times together");
        } else {
            assert!(
                (120..=280).contains(&partner_lines),
                "{times} times together: {partner_lines} of 400"
            );
        }
    }
    let alone = [Voice {
        name: "Ace",
        tags: HUMOROUS,
    }];
    for seed in 0..200 {
        let (_, line) =
            after_mission(&book, &alone, true, "Kings Row", |_, _| 9, seed).expect("line");
        assert!(!paired.contains(&line) && !line.contains('{'), "{line}");
    }
}

#[test]
fn between_missions_an_idle_hero_talks_about_someone_else() {
    let book = ChatterBook::bundled().expect("chatter");
    let idle = [
        Voice {
            name: "Ace",
            tags: HUMOROUS,
        },
        Voice {
            name: "Quiet",
            tags: &[],
        },
    ];
    let roster = ["Ace", "Quiet", "Busy"];
    let downtime = could_say(&book, HUMOROUS, Trigger::Downtime, &["Quiet", "Busy"], "");
    for seed in 0..200 {
        let (who, line) = downtime_line(&book, &idle, &roster, seed).expect("someone talks");
        assert_eq!(who, "Ace");
        assert!(downtime.contains(&line), "{line}");
    }
    assert_eq!(downtime_line(&book, &[], &roster, 1), None, "nobody idle");
}

#[test]
fn the_log_keeps_the_last_fifty_and_shows_each_line_for_a_few_seconds() {
    let mut log = ChatLog::default();
    for i in 0..(LOG_SIZE as u64 + 7) {
        log.push(Said {
            speaker: "Ace".into(),
            line: format!("line {i}"),
            at: 1000 * i,
        });
    }
    assert_eq!(log.said.len(), LOG_SIZE);
    assert_eq!(log.said[0].line, "line 7", "oldest dropped first");
    let last = log.said.last().expect("some").at;
    assert_eq!(log.showing(last).len(), (BUBBLE_MS / 1000) as usize);
    assert!(log.showing(last + BUBBLE_MS).is_empty());
}

fn recruit(name: &str) -> Recruit {
    let stats = StatLine::default();
    Recruit::new(
        Character {
            name: name.into(),
            archetype: "blaster".into(),
            origin: None,
            points: stats,
            stats,
            themes: BTreeSet::new(),
            travel: TravelStyle::Flight,
            portrait_url: None,
            portrait_frame: None,
        },
        String::new(),
    )
}

#[test]
fn the_roster_counts_missions_together_whichever_way_round() {
    let mut roster = Roster::default();
    for name in ["Ace", "Pal", "Rock"] {
        roster.add(recruit(name)).expect("room");
    }
    roster.count_together(&["Ace".into(), "Pal".into(), "Rock".into()]);
    roster.count_together(&["pal".into(), "ace".into()]);
    assert_eq!(roster.together("Ace", "Pal"), 2);
    assert_eq!(roster.together("Pal", "Ace"), 2);
    assert_eq!(roster.together("Rock", "Ace"), 1);
    assert_eq!(roster.together("Ace", "Nobody"), 0);
    let loaded = Roster::decode(&roster.encode()).expect("loads");
    assert_eq!(loaded.together("ACE", "pal"), 2, "kept through a save");
}
