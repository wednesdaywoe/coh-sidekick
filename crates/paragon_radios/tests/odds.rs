//! A team's odds: every hero helps or does nothing, except one a penalty condition names, who
//! always hurts. Checked over many random teams on every bundled call.

use paragon_radios::{
    best_additions, success_chance, Character, Effect, EventBook, Stat, StatLine, Theme,
    TravelStyle, CAP, FLOOR,
};
use std::collections::BTreeSet;

const THEMES: [Theme; 11] = [
    Theme::Fire,
    Theme::Ice,
    Theme::Electric,
    Theme::Dark,
    Theme::Energy,
    Theme::Psionic,
    Theme::Nature,
    Theme::Earth,
    Theme::Martial,
    Theme::Weapons,
    Theme::Tech,
];

/// SplitMix64, so a failure names a seed that reproduces it.
struct Dice(u64);

impl Dice {
    fn roll(&mut self, below: u64) -> u64 {
        self.0 = self.0.wrapping_add(0x9E37_79B9_7F4A_7C15);
        let mut z = self.0;
        z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
        (z ^ (z >> 31)) % below
    }
}

fn hero(name: &str, stats: [u32; 5], themes: &[Theme]) -> Character {
    let mut line = StatLine::default();
    for stat in Stat::ALL {
        line.add(stat, stats[stat.index()]);
    }
    Character {
        name: name.into(),
        archetype: "blaster".into(),
        origin: None,
        points: line,
        stats: line,
        themes: themes.iter().copied().collect::<BTreeSet<_>>(),
        travel: TravelStyle::Running,
        portrait_url: None,
        portrait_frame: None,
    }
}

/// Real level 50 characters score about 25 points; these run 0 to 40.
fn random_hero(dice: &mut Dice, n: u64) -> Character {
    let stats = [0; 5].map(|_: u32| dice.roll(9) as u32);
    let mut themes = vec![THEMES[dice.roll(11) as usize]];
    if dice.roll(2) == 0 {
        themes.push(THEMES[dice.roll(11) as usize]);
    }
    hero(&format!("hero {n}"), stats, &themes)
}

#[test]
fn adding_a_hero_lowers_odds_only_through_a_penalty() {
    let book = EventBook::bundled().expect("events");
    let mut dice = Dice(1);
    let (mut hurt, mut helped) = (0, 0);
    for round in 0..20_000 {
        let event = &book.events[dice.roll(book.events.len() as u64) as usize];
        let escalated = dice.roll(2) == 0;
        let size = 1 + dice.roll(3);
        let team: Vec<Character> = (0..size).map(|n| random_hero(&mut dice, n)).collect();
        let newcomer = random_hero(&mut dice, 9);

        let before: Vec<&Character> = team.iter().collect();
        let mut after = before.clone();
        after.push(&newcomer);
        let was = success_chance(&before, event, escalated).chance;
        let now = success_chance(&after, event, escalated).chance;
        assert!((0.0..=CAP).contains(&now), "round {round}: {now}");

        let penalised = event
            .conditions
            .iter()
            .any(|c| c.effect == Effect::Penalty && newcomer.themes.contains(&c.theme));
        if penalised {
            assert!(now < was, "round {round}, {}: {was} -> {now}", event.id);
            hurt += 1;
        } else {
            assert!(now >= was, "round {round}, {}: {was} -> {now}", event.id);
            helped += u32::from(now > was);
        }
    }
    assert!(
        hurt > 1000 && helped > 10_000,
        "{hurt} hurt, {helped} helped"
    );
}

#[test]
fn success_chance_runs_from_floor_to_cap_on_stats_alone() {
    let book = EventBook::bundled().expect("events");
    for event in &book.events {
        let asked = event.requirements();
        let exact = hero("exact", Stat::ALL.map(|s| asked.get(s)), &[]);
        let nobody = hero("nobody", [0; 5], &[]);
        let odds = success_chance(&[&exact], event, false);
        assert_eq!(odds.chance, CAP, "{}", event.id);
        assert_eq!(success_chance(&[&nobody], event, false).chance, FLOOR);
        assert_eq!(success_chance(&[], event, false).chance, 0.0, "nobody sent");
        assert!(
            success_chance(&[&exact], event, true).chance < odds.chance,
            "{}: escalating did not make it harder",
            event.id
        );
    }
}

#[test]
fn a_named_theme_moves_the_odds_and_is_reported() {
    let book = EventBook::bundled().expect("events");
    let tanker = book
        .events
        .iter()
        .find(|e| e.id == "tanker-hostages")
        .expect("tanker-hostages");
    let half = hero(
        "half",
        Stat::ALL.map(|s| tanker.requirements().get(s) / 2),
        &[],
    );
    let psychic = hero("psychic", [0; 5], &[Theme::Psionic]);
    // Fire and electric both named: counted once.
    let sparky = hero("sparky", [30; 5], &[Theme::Fire, Theme::Electric]);
    let plain = success_chance(&[&half], tanker, false);
    let helped = success_chance(&[&half, &psychic], tanker, false);
    let hurt = success_chance(&[&half, &psychic, &sparky], tanker, false);
    assert!(helped.chance > plain.chance);
    assert_eq!(helped.favoured, vec![1]);
    assert_eq!(hurt.hindered, vec![2]);
    assert_eq!(
        hurt.team, helped.team,
        "a hindered hero's stats count for nothing"
    );
    assert!((hurt.chance - helped.chance * 0.75).abs() < 1e-12);
}

#[test]
fn suggestions_rank_by_the_odds_they_give() {
    let book = EventBook::bundled().expect("events");
    let mut dice = Dice(3);
    for round in 0..2000 {
        let event = &book.events[dice.roll(book.events.len() as u64) as usize];
        let team: Vec<Character> = (0..dice.roll(3))
            .map(|n| random_hero(&mut dice, n))
            .collect();
        let pool: Vec<Character> = (0..6).map(|n| random_hero(&mut dice, 10 + n)).collect();
        let team: Vec<&Character> = team.iter().collect();
        let pool: Vec<&Character> = pool.iter().collect();
        let ranked = best_additions(&team, &pool, event, false);
        assert_eq!(ranked.len(), pool.len());
        assert!(ranked.windows(2).all(|w| w[0].1 >= w[1].1), "round {round}");
        let hurts = |i: usize| {
            event
                .conditions
                .iter()
                .any(|c| c.effect == Effect::Penalty && pool[i].themes.contains(&c.theme))
        };
        let first_hurt = ranked.iter().position(|(i, _)| hurts(*i));
        if let Some(at) = first_hurt {
            assert!(ranked[at..].iter().all(|(i, _)| hurts(*i)), "round {round}");
        }
    }
}
