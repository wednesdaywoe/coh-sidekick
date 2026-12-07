//! The roster's limits hold through a save and a reload: eight at most, one of each name, and
//! portraits only from the vault.

use paragon_radios::{Character, Recruit, Roster, RosterError, StatLine, TravelStyle, ROSTER_SIZE};
use std::collections::BTreeSet;

const PORTRAIT: &str = "https://images-costumes.homecomingservers.com/costumes/abc.png";

fn recruit(name: &str) -> Recruit {
    Recruit::new(
        Character {
            name: name.to_owned(),
            archetype: "tanker".to_owned(),
            origin: Some("magic".to_owned()),
            points: StatLine::default(),
            stats: StatLine::default(),
            themes: BTreeSet::new(),
            travel: TravelStyle::Running,
            portrait_url: None,
            portrait_frame: None,
        },
        "{}".to_owned(),
    )
}

fn full() -> Roster {
    let mut roster = Roster::default();
    for n in 0..ROSTER_SIZE {
        roster.add(recruit(&format!("Hero {n}"))).expect("room");
    }
    roster
}

#[test]
fn a_ninth_character_is_refused() {
    let mut roster = full();
    assert_eq!(roster.recruits().len(), ROSTER_SIZE);
    assert_eq!(roster.add(recruit("Ninth")), Err(RosterError::Full));
    roster.remove("hero 3");
    assert_eq!(roster.add(recruit("Ninth")), Ok(()));
}

#[test]
fn a_name_already_on_the_roster_is_refused() {
    let mut roster = Roster::default();
    roster.add(recruit("Charnel")).expect("room");
    assert_eq!(
        roster.add(recruit(" charnel ")),
        Err(RosterError::AlreadyOnRoster {
            name: " charnel ".into()
        })
    );
}

#[test]
fn a_build_with_no_name_is_refused() {
    let mut roster = Roster::default();
    assert_eq!(roster.add(recruit("  ")), Err(RosterError::NoName));
}

#[test]
fn only_a_vault_portrait_is_attached() {
    let mut roster = Roster::default();
    roster.add(recruit("Charnel")).expect("room");
    for foreign in [
        "https://images-costumes.homecomingservers.com@evil.example/a.png",
        "http://images-costumes.homecomingservers.com/a.png",
        "https://evil.example/a.png",
    ] {
        assert!(
            !roster.set_portrait("Charnel", Some(foreign.into())),
            "{foreign}"
        );
    }
    assert_eq!(roster.recruits()[0].character.portrait_url, None);
    assert!(roster.set_portrait("Charnel", Some(PORTRAIT.into())));
    assert_eq!(
        roster.recruits()[0].character.portrait_url.as_deref(),
        Some(PORTRAIT)
    );
}

#[test]
fn a_roster_survives_a_reload() {
    let mut roster = full();
    roster.set_portrait("Hero 2", Some(PORTRAIT.into()));
    assert_eq!(Roster::decode(&roster.encode()), Some(roster));
}

#[test]
fn a_stored_roster_this_code_would_not_write_is_refused() {
    let stored =
        |recruits: Vec<Recruit>| serde_json::json!({ "V1": { "recruits": recruits } }).to_string();
    let mut nine: Vec<Recruit> = full().recruits().to_vec();
    nine.push(recruit("Ninth"));
    let mut foreign = recruit("Charnel");
    foreign.character.portrait_url = Some("https://evil.example/a.png".into());

    assert!(Roster::decode(&stored(vec![recruit("A")])).is_some());
    assert_eq!(Roster::decode(&stored(nine)), None);
    assert_eq!(
        Roster::decode(&stored(vec![recruit("A"), recruit("a")])),
        None
    );
    assert_eq!(Roster::decode(&stored(vec![foreign])), None);
    assert_eq!(Roster::decode("not json"), None);
}

#[test]
fn a_roster_saved_before_levels_loads_with_every_hero_at_level_one() {
    let mut roster = Roster::default();
    roster.add(recruit("Charnel")).expect("room");
    let mut stored: serde_json::Value = serde_json::from_str(&roster.encode()).expect("json");
    let recruits = stored["V1"]["recruits"].as_array_mut().expect("recruits");
    for recruit in recruits {
        recruit.as_object_mut().expect("object").remove("progress");
    }
    let reloaded = Roster::decode(&stored.to_string()).expect("an older roster still loads");
    let progress = reloaded.recruits()[0].progress;
    assert_eq!((progress.level, progress.experience), (1, 0));
}
