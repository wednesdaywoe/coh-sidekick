//! Every tag has lines for every moment, each fits a bubble and uses only blanks the moment can
//! fill, and picking never leaves a blank showing.

use paragon_radios::{
    pick_chatter_line, Blanks, Character, ChatterBook, PersonalityTag, Recruit, Roster, Stat,
    StatLine, TravelStyle, Trigger, DISTRICT, MAX_TAGS, PARTNER,
};
use std::collections::BTreeSet;

const LONGEST: usize = 120;

#[test]
fn every_tag_has_lines_for_every_trigger() {
    let book = ChatterBook::bundled().expect("chatter loads");
    assert_eq!(
        book.lines.keys().copied().collect::<Vec<_>>(),
        PersonalityTag::ALL.to_vec(),
        "a bank for every tag, and no others"
    );
    let mut seen = BTreeSet::new();
    for tag in PersonalityTag::ALL {
        for trigger in Trigger::ALL {
            let bank = book.bank(tag, trigger);
            let at = format!("{tag:?} {trigger:?}");
            assert!(bank.len() >= 3, "{at}: {} lines", bank.len());
            if trigger == Trigger::Paired {
                assert!(
                    bank.iter().all(|line| line.contains(PARTNER)),
                    "{at}: a paired line names the partner"
                );
            } else {
                assert!(
                    bank.iter().any(|line| !line.contains(PARTNER)),
                    "{at}: needs a line for a hero who went alone"
                );
            }
            for line in bank {
                assert!(line.chars().count() <= LONGEST, "{at}: too long: {line}");
                assert!(seen.insert(line.clone()), "{at}: said twice: {line}");
                if trigger == Trigger::Downtime {
                    assert!(
                        !line.contains(DISTRICT),
                        "{at}: no district between missions"
                    );
                }
                let rest = line.replace(PARTNER, "").replace(DISTRICT, "");
                assert!(
                    !rest.contains('{') && !rest.contains('}'),
                    "{at}: unknown blank: {line}"
                );
            }
        }
    }
}

#[test]
fn a_picked_line_has_its_blanks_filled_and_the_same_roll_says_the_same() {
    let book = ChatterBook::bundled().expect("chatter loads");
    let tags = [PersonalityTag::Humorous, PersonalityTag::Brave];
    let full = Blanks {
        partner: Some("Charnel"),
        district: Some("Kings Row"),
    };
    let mut said = BTreeSet::new();
    for roll in 0..200 {
        for trigger in Trigger::ALL {
            let line = pick_chatter_line(&book, &tags, trigger, full, roll).expect("a line");
            assert!(!line.contains('{'), "{line}");
            assert_eq!(
                pick_chatter_line(&book, &tags, trigger, full, roll),
                Some(line.clone())
            );
            said.insert(line);
        }
    }
    let both = (book.bank(PersonalityTag::Humorous, Trigger::Won).len()
        + book.bank(PersonalityTag::Brave, Trigger::Won).len())
        * 4;
    assert_eq!(said.len(), both, "every line of both tags comes up");
}

#[test]
fn a_hero_alone_never_names_a_partner_and_an_untagged_one_stays_quiet() {
    let book = ChatterBook::bundled().expect("chatter loads");
    for tag in PersonalityTag::ALL {
        for roll in 0..50 {
            for trigger in [Trigger::Won, Trigger::Lost, Trigger::Downtime] {
                let line = pick_chatter_line(&book, &[tag], trigger, Blanks::default(), roll)
                    .expect("some line for a hero alone");
                assert!(!line.contains('{'), "{tag:?} {trigger:?}: {line}");
            }
            assert_eq!(
                pick_chatter_line(&book, &[tag], Trigger::Paired, Blanks::default(), roll),
                None,
                "no partner, no paired line"
            );
        }
    }
    let full = Blanks {
        partner: Some("A"),
        district: Some("B"),
    };
    assert_eq!(pick_chatter_line(&book, &[], Trigger::Won, full, 3), None);
}

fn recruit(name: &str) -> Recruit {
    let stats = StatLine::default();
    let character = Character {
        name: name.into(),
        archetype: "blaster".into(),
        origin: None,
        points: stats,
        stats,
        themes: BTreeSet::new(),
        travel: TravelStyle::Flight,
        portrait_url: None,
        portrait_frame: None,
    };
    assert_eq!(character.stats.get(Stat::Offense), 0);
    Recruit::new(character, String::new())
}

#[test]
fn a_character_carries_at_most_two_tags_and_keeps_them_through_a_save() {
    let mut roster = Roster::default();
    roster.add(recruit("Ace")).expect("room");
    assert!(roster.set_tag("Ace", PersonalityTag::Brave, true));
    assert!(roster.set_tag("ace", PersonalityTag::Humorous, true));
    assert!(
        roster.set_tag("Ace", PersonalityTag::Brave, true),
        "already has it"
    );
    assert!(
        !roster.set_tag("Ace", PersonalityTag::Stoic, true),
        "{MAX_TAGS} at most"
    );
    assert!(roster.set_tag("Ace", PersonalityTag::Brave, false));
    assert!(roster.set_tag("Ace", PersonalityTag::Stoic, true));
    assert!(!roster.set_tag("Nobody", PersonalityTag::Wise, true));
    assert_eq!(
        roster.recruits()[0].tags,
        vec![PersonalityTag::Humorous, PersonalityTag::Stoic]
    );

    let saved = roster.encode();
    assert_eq!(Roster::decode(&saved), Some(roster.clone()));
    let three = saved.replace(r#"["humorous","stoic"]"#, r#"["humorous","stoic","wise"]"#);
    assert_ne!(three, saved);
    assert_eq!(Roster::decode(&three), None, "more tags than allowed");
    let twice = saved.replace(r#"["humorous","stoic"]"#, r#"["stoic","stoic"]"#);
    assert_eq!(Roster::decode(&twice), None, "the same tag twice");
    let old = saved.replace(r#","tags":["humorous","stoic"]"#, "");
    assert!(
        Roster::decode(&old).is_some_and(|r| r.recruits()[0].tags.is_empty()),
        "rosters from before tags load"
    );
}
