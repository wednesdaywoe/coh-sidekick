//! The structured effect readout for an incarnate power: the beta's
//! `IncarnateEffectsTooltip` vocabulary as label/value rows, built from the
//! contract's effect tables. Pure data → rows; the surfaces (the picker's
//! detail strip) only draw what comes back.

use coh_data::normalize_incarnate_power_id;
use coh_data::{
    AlphaEffects, DestinyEffects, GenesisEffects, HybridEffects, InterfaceEffects,
    JudgementEffects, LoreEffects, PowerDatabase,
};

/// One label/value line.
pub struct EffectRow {
    pub label: String,
    pub value: String,
}

/// The whole readout: a header naming the block, its rows, and an optional
/// footer line (duration/recharge prose, pet lists).
pub struct IncarnateReadout {
    pub header: String,
    pub rows: Vec<EffectRow>,
    pub footer: Option<String>,
}

impl IncarnateReadout {
    pub fn is_empty(&self) -> bool {
        self.rows.is_empty() && self.footer.is_none()
    }
}

/// Percent as the beta's `formatEffectValue`: one decimal, explicit sign.
fn pct(value: f64) -> String {
    let sign = if value < 0.0 { "-" } else { "+" };
    format!("{sign}{:.1}%", value.abs() * 100.0)
}

/// Seconds with the fractional tail trimmed (45 → "45s", 7.5 → "7.5s").
pub(crate) fn secs(value: f64) -> String {
    if value.fract() == 0.0 {
        format!("{:.0}s", value)
    } else {
        format!("{value}s")
    }
}

/// An AT-table lookup bound to the build's archetype: `(table, level)` → modifier
/// value. The public entry binds it to the real tables; tests bind a miss.
type AtLookup<'a> = &'a dyn Fn(&str, u8) -> Option<f64>;

/// AT-table scale → damage/heal, the beta's `calculateIncarnateDamage`.
fn at_scaled(at: AtLookup<'_>, scale: f64, table: &str, level: u8) -> Option<f64> {
    Some((scale * at(table, level)?).abs())
}

fn row(label: impl Into<String>, value: impl Into<String>) -> EffectRow {
    EffectRow {
        label: label.into(),
        value: value.into(),
    }
}

fn alpha_label(key: &str) -> &str {
    match key {
        "damage" => "Damage",
        "accuracy" => "Accuracy",
        "recharge" => "Recharge",
        "enduranceReduction" => "End Reduction",
        "enduranceModification" => "End Modification",
        "range" => "Range",
        "heal" => "Heal",
        "defense" => "Defense",
        "resistance" => "Resistance",
        "hold" => "Hold",
        "immobilize" => "Immobilize",
        "stun" => "Stun",
        "sleep" => "Sleep",
        "fear" => "Fear",
        "confuse" => "Confuse",
        "slow" => "Slow",
        "toHitDebuff" => "ToHit Debuff",
        "defenseDebuff" => "Defense Debuff",
        "toHitBuff" => "ToHit Buff",
        "taunt" => "Taunt",
        "runSpeed" => "Run Speed",
        "jumpSpeed" => "Jump Speed",
        "flySpeed" => "Fly Speed",
        "absorb" => "Absorb",
        other => other,
    }
}

fn alpha_entries(fx: &AlphaEffects) -> Vec<(&'static str, f64)> {
    let fields: [(&str, Option<f64>); 24] = [
        ("damage", fx.damage),
        ("accuracy", fx.accuracy),
        ("recharge", fx.recharge),
        ("enduranceReduction", fx.endurance_reduction),
        ("enduranceModification", fx.endurance_modification),
        ("range", fx.range),
        ("heal", fx.heal),
        ("defense", fx.defense),
        ("resistance", fx.resistance),
        ("hold", fx.hold),
        ("immobilize", fx.immobilize),
        ("stun", fx.stun),
        ("sleep", fx.sleep),
        ("fear", fx.fear),
        ("confuse", fx.confuse),
        ("slow", fx.slow),
        ("toHitDebuff", fx.to_hit_debuff),
        ("defenseDebuff", fx.defense_debuff),
        ("toHitBuff", fx.to_hit_buff),
        ("taunt", fx.taunt),
        ("runSpeed", fx.run_speed),
        ("jumpSpeed", fx.jump_speed),
        ("flySpeed", fx.fly_speed),
        ("absorb", fx.absorb),
    ];
    fields
        .into_iter()
        .filter_map(|(key, value)| Some((alpha_label(key), value?)))
        .collect()
}

fn destiny_label(key: &str) -> &str {
    match key {
        "defenseAll" => "Defense (All)",
        "resistanceAll" => "Resistance (All)",
        "debuffResistance" => "Debuff Resistance",
        "statusResistance" => "Status Resistance",
        "repelResistance" => "Repel Resistance",
        "tauntPlacateResistance" => "Taunt/Placate Resistance",
        "healPercent" => "Heal",
        "healReceived" => "Healing Received",
        "recovery" => "Recovery",
        "regeneration" => "Regeneration",
        "endurance" => "Endurance",
        "maxHP" => "Max HP",
        "maxEndurance" => "Max End",
        "recharge" => "Recharge",
        "damage" => "Damage",
        "toHit" => "ToHit",
        "mezProtection" => "Mez Protection",
        "kbProtection" => "Knockback Protection",
        "runSpeed" => "Run/Jump/Fly Speed",
        other => other,
    }
}

fn hybrid_label(key: &str) -> &str {
    match key {
        "damage" => "Damage",
        "regeneration" => "Regeneration",
        "recovery" => "Recovery",
        "enduranceDiscount" => "End Discount",
        "statusResistance" => "Status Resistance",
        "resSmashing" => "Res (S)",
        "resLethal" => "Res (L)",
        "resFire" => "Res (F)",
        "resCold" => "Res (C)",
        "resEnergy" => "Res (E)",
        "resNegative" => "Res (N)",
        "resPsionic" => "Res (Psi)",
        "resToxic" => "Res (Tox)",
        "defMelee" => "Def (Melee)",
        "defRanged" => "Def (Ranged)",
        "defAoE" => "Def (AoE)",
        "defSmashing" => "Def (S)",
        "defLethal" => "Def (L)",
        "defFire" => "Def (F)",
        "defCold" => "Def (C)",
        "defEnergy" => "Def (E)",
        "defNegative" => "Def (N)",
        "defPsionic" => "Def (Psi)",
        "defToxic" => "Def (Tox)",
        "protHold" => "Prot Hold",
        "protStun" => "Prot Stun",
        "protImmobilize" => "Prot Immobilize",
        "protSleep" => "Prot Sleep",
        "protConfuse" => "Prot Confuse",
        "protFear" => "Prot Fear",
        "defenseAll" => "Defense (All)",
        "resistanceAll" => "Resistance (All)",
        other => other,
    }
}

fn magnitude_key(key: &str) -> bool {
    key.starts_with("prot")
}

/// The stat-block rows for one Hybrid layer, `suffix` tagging passive/toggle/
/// per-enemy the way the beta's structured entries do.
fn hybrid_layer(
    block: &std::collections::HashMap<String, f64>,
    suffix: &str,
    value_suffix: &str,
    rows: &mut Vec<EffectRow>,
) {
    let mut keys: Vec<&String> = block.keys().collect();
    keys.sort();
    for key in keys {
        let value = block[key];
        let shown = if magnitude_key(key) {
            format!("Mag {value}")
        } else {
            pct(value)
        };
        let label = format!("{}{suffix}", hybrid_label(key));
        rows.push(row(label, format!("{shown}{value_suffix}")));
    }
}

fn alpha_readout(fx: &AlphaEffects) -> Option<IncarnateReadout> {
    let mut rows: Vec<EffectRow> = alpha_entries(fx)
        .into_iter()
        .map(|(label, v)| row(label, pct(v)))
        .collect();
    if fx.level_shift.is_some_and(|s| s > 0.0) {
        rows.push(row(
            "Level Shift",
            format!("+{}", fx.level_shift.unwrap_or(0.0)),
        ));
    }
    (!rows.is_empty()).then(|| IncarnateReadout {
        header: "Enhancement Bonuses".into(),
        rows,
        footer: None,
    })
}

fn destiny_readout(fx: &DestinyEffects, at: AtLookup<'_>, level: u8) -> Option<IncarnateReadout> {
    // Ageless's debuff resistance is a raw scale through an AT table (0.85 at 50): show the
    // value the game gives, and the raw one only when no archetype is chosen to look it up.
    let debuff_resistance =
        fx.debuff_resistance
            .map(|scale| match fx.debuff_resistance_table.as_deref() {
                Some(table) if !table.to_ascii_lowercase().ends_with("_ones") => {
                    at(table, level).map_or(scale, |factor| scale * factor)
                }
                _ => scale,
            });
    let fields: [(&str, Option<f64>); 21] = [
        ("defenseAll", fx.defense_all),
        ("resistanceAll", fx.resistance_all),
        ("debuffResistance", debuff_resistance),
        ("statusResistance", fx.status_resistance),
        ("repelResistance", fx.repel_resistance),
        ("tauntPlacateResistance", fx.taunt_placate_resistance),
        ("healReceived", fx.heal_received),
        ("healPercent", fx.heal_percent),
        ("kbProtection", fx.kb_protection),
        ("runSpeed", fx.run_speed),
        ("recovery", fx.recovery),
        ("regeneration", fx.regeneration),
        ("maxHP", fx.max_hp),
        ("maxEndurance", fx.max_endurance),
        ("endurance", fx.endurance),
        ("recharge", fx.recharge),
        ("damage", fx.damage),
        ("toHit", fx.to_hit),
        ("mezProtection", fx.mez_protection),
        ("healScale", None),
        ("healTable", None),
    ];
    let mut rows: Vec<EffectRow> = fields
        .into_iter()
        .filter_map(|(key, value)| {
            let value = value?;
            let shown = match key {
                "mezProtection" | "kbProtection" => format!("Mag {value}"),
                _ => pct(value),
            };
            Some(row(destiny_label(key), shown))
        })
        .collect();
    if fx.heal_scale.is_some() {
        let heal = at_scaled(at, fx.heal_scale.unwrap_or(0.0), "Ranged_Tempdamage", level)
            .map(|hp| format!("~{hp:.0} HP"))
            .unwrap_or_else(|| "on cast".into());
        rows.push(row("Heal", heal));
    }
    if fx.level_shift.is_some_and(|s| s > 0.0) {
        rows.push(row(
            "Level Shift",
            format!("+{}", fx.level_shift.unwrap_or(0.0)),
        ));
    }
    let footer = fx.total_duration.map(|total| {
        format!(
            "Duration: {} (peak {})",
            secs(total),
            secs(fx.initial_duration.unwrap_or(total))
        )
    });
    (!rows.is_empty() || footer.is_some()).then(|| IncarnateReadout {
        header: "Stat Bonuses".into(),
        rows,
        footer,
    })
}

fn hybrid_readout(fx: &HybridEffects) -> Option<IncarnateReadout> {
    let mut rows = Vec::new();
    hybrid_layer(&fx.passive, " (passive)", "", &mut rows);
    hybrid_layer(&fx.front_loaded, "", "", &mut rows);
    hybrid_layer(
        &fx.per_target,
        " /enemy",
        &format!(" (max {})", fx.max_targets),
        &mut rows,
    );
    let footer = format!("{} / {} recharge", secs(fx.duration), secs(fx.recharge));
    let tree = match fx.tree.split_once('_') {
        Some((first, _)) => first,
        None => &fx.tree,
    };
    let header = format!("{} Hybrid", capitalize(tree));
    Some(IncarnateReadout {
        header,
        rows,
        footer: Some(footer),
    })
}

fn capitalize(word: &str) -> String {
    let mut chars = word.chars();
    match chars.next() {
        Some(first) => first.to_uppercase().collect::<String>() + chars.as_str(),
        None => String::new(),
    }
}

fn interface_readout(
    fx: &InterfaceEffects,
    at: AtLookup<'_>,
    level: u8,
) -> Option<IncarnateReadout> {
    let mut rows = Vec::new();
    for proc in &fx.procs {
        let (label, shown) = match proc.kind.as_str() {
            "dot" => {
                let shown = match (&proc.table_name, proc.damage_scale) {
                    (Some(table), Some(scale)) => at_scaled(at, scale, table, level)
                        .map(|d| format!("{d:.1}"))
                        .unwrap_or_else(|| format!("{:.0}% scale", scale * 100.0)),
                    (_, Some(scale)) => format!("{:.0}% scale", scale * 100.0),
                    _ => "proc".into(),
                };
                (format!("DoT ({})", proc.label), shown)
            }
            "mez" => (
                proc.label.clone(),
                format!("Mag {}", proc.magnitude.unwrap_or(0.0)),
            ),
            _ => (proc.label.clone(), pct(-(proc.magnitude.unwrap_or(0.0)))),
        };
        // Each proc carries its own chance: the variants trade the numbers
        // between the same procs, so one per-power figure says nothing.
        let value = match proc.chance {
            Some(chance) => format!("{shown} ({:.0}% chance)", chance * 100.0),
            None => shown,
        };
        rows.push(row(label, value));
    }
    (!rows.is_empty()).then(|| IncarnateReadout {
        header: "Proc Effects".into(),
        rows,
        footer: None,
    })
}

fn judgement_readout(fx: &JudgementEffects, at: AtLookup<'_>, level: u8) -> IncarnateReadout {
    let damage = at_scaled(at, fx.damage_scale, &fx.table_name, level)
        .map(|d| format!("{d:.1}"))
        .unwrap_or_else(|| format!("{} scale", fx.damage_scale));
    let mut rows = vec![
        row(format!("Damage ({})", fx.damage_type), damage),
        row("Area", fx.effect_area.clone()),
    ];
    if fx.range > 0.0 {
        rows.push(row("Range", format!("{}ft", fx.range)));
    }
    if fx.radius > 0.0 {
        rows.push(row("Radius", format!("{}ft", fx.radius)));
    }
    if fx.arc > 0.0 {
        rows.push(row("Arc", format!("{}\u{b0}", fx.arc)));
    }
    if fx.max_targets > 0.0 {
        rows.push(row("Max Targets", format!("{}", fx.max_targets)));
    }
    rows.push(row("Recharge", secs(fx.recharge_time)));
    let footer = (!fx.secondary_effects.is_empty()).then(|| fx.secondary_effects.join(", "));
    IncarnateReadout {
        header: "Attack".into(),
        rows,
        footer,
    }
}

fn lore_readout(fx: &LoreEffects) -> IncarnateReadout {
    IncarnateReadout {
        header: "Summon Pets".into(),
        rows: vec![
            row("Faction", fx.faction.clone()),
            row(
                "Duration",
                format!("{:.0}min", (fx.duration / 60.0).round()),
            ),
            row(
                "Recharge",
                format!("{:.0}min", (fx.recharge_time / 60.0).round()),
            ),
        ],
        footer: (!fx.pets.is_empty()).then(|| fx.pets.join(", ")),
    }
}

fn genesis_readout(fx: &GenesisEffects) -> Option<IncarnateReadout> {
    let percent = format!("+{:.1}%", fx.tier_percent * 100.0);
    let mut rows = match fx.tree.as_str() {
        "data" => {
            let mut rows = vec![row("Lore Pet Damage", percent.clone())];
            if let Some(hp) = fx.lore_max_hp {
                rows.push(row("Lore Pet Max HP", format!("+{hp}")));
            }
            rows
        }
        "fate" => vec![row("Destiny Effects", percent.clone())],
        "socket" => vec![
            row("Interface Proc Chance", percent.clone()),
            row("Your Max HP", percent.clone()),
            row("Your Max Endurance", percent.clone()),
        ],
        "verdict" => vec![row("Judgement Damage", percent.clone())],
        _ => Vec::new(),
    };
    if let Some(ex) = &fx.exemplar_effect {
        if ex.kind == "buff" {
            for key in ["recovery", "recharge", "endurance"] {
                if let Some(v) = ex.stats.get(key) {
                    rows.push(row(capitalize(key), format!("{} (exemplared)", pct(*v))));
                }
            }
        }
    }
    let header = format!("Enhances {}", capitalize(&fx.enhances_slot));
    if rows.is_empty() {
        return None;
    }
    Some(IncarnateReadout {
        header,
        rows,
        footer: None,
    })
}

/// The effect readout for `(slot_id, power_name)`, or `None` when the tables
/// carry nothing for it (the strip then shows just name/tier/help). `archetype`
/// and `level` enable the AT-table rows (click heal, DoT, Judgement damage);
/// without them those rows fall back to their scale form, the beta's no-
/// archetype path.
pub fn incarnate_readout(
    slot_id: &str,
    power_name: &str,
    db: &PowerDatabase,
    archetype: Option<&str>,
    level: u8,
) -> Option<IncarnateReadout> {
    let fx = &db.incarnate_effects;
    let id = normalize_incarnate_power_id(power_name);
    let lookup = |table: &str, level: u8| -> Option<f64> {
        archetype.and_then(|a| db.at_tables.get_table_value(a, table, level as i32))
    };
    let at = &lookup as &dyn Fn(&str, u8) -> Option<f64>;
    match slot_id {
        "alpha" => fx.alpha_effects.get(&id).and_then(alpha_readout),
        "destiny" => fx
            .destiny_effects
            .get(&id)
            .and_then(|d| destiny_readout(d, at, level)),
        "hybrid" => fx.hybrid_effects.get(&id).and_then(hybrid_readout),
        "interface" => fx
            .interface_effects
            .get(&id)
            .and_then(|i| interface_readout(i, at, level)),
        "judgement" => fx
            .judgement_effects
            .get(&id)
            .map(|j| judgement_readout(j, at, level)),
        "lore" => fx.lore_effects.get(&id).map(lore_readout),
        "genesis" => fx.genesis_effects.get(&id).and_then(genesis_readout),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use coh_data::{
        DestinyEffects, GenesisEffects, HybridEffects, InterfaceProc, JudgementEffects,
    };
    use std::collections::HashMap;

    fn value_rows(readout: &IncarnateReadout) -> Vec<(&str, &str)> {
        readout
            .rows
            .iter()
            .map(|r| (r.label.as_str(), r.value.as_str()))
            .collect()
    }

    #[test]
    fn percent_format_carries_sign_and_one_decimal() {
        assert_eq!(pct(0.325), "+32.5%");
        assert_eq!(pct(0.5), "+50.0%");
        assert_eq!(pct(-0.1), "-10.0%");
    }

    #[test]
    fn secs_trims_whole_numbers() {
        assert_eq!(secs(45.0), "45s");
        assert_eq!(secs(7.5), "7.5s");
    }

    #[test]
    fn alpha_lists_values_and_appends_level_shift() {
        let fx = AlphaEffects {
            damage: Some(0.05),
            run_speed: Some(0.1),
            level_shift: Some(1.0),
            ..Default::default()
        };
        let readout = alpha_readout(&fx).unwrap();
        assert_eq!(readout.header, "Enhancement Bonuses");
        assert_eq!(
            value_rows(&readout),
            vec![
                ("Damage", "+5.0%"),
                ("Run Speed", "+10.0%"),
                ("Level Shift", "+1")
            ]
        );
    }

    #[test]
    fn alpha_with_nothing_to_show_has_no_readout() {
        assert!(alpha_readout(&AlphaEffects::default()).is_none());
    }

    #[test]
    fn destiny_renders_mez_as_magnitude_and_states_duration() {
        let fx = DestinyEffects {
            defense_all: Some(0.4),
            mez_protection: Some(10.0),
            total_duration: Some(45.0),
            initial_duration: Some(6.0),
            ..Default::default()
        };
        let readout = destiny_readout(&fx, &|_, _| None, 50).unwrap();
        assert_eq!(
            value_rows(&readout),
            vec![("Defense (All)", "+40.0%"), ("Mez Protection", "Mag 10")]
        );
        assert_eq!(readout.footer.as_deref(), Some("Duration: 45s (peak 6s)"));
    }

    /// Ageless's debuff resistance reads through its table (unfiled-169): 0.5 × 0.85 = 42.5%.
    #[test]
    fn destiny_debuff_resistance_reads_through_its_table() {
        let fx = DestinyEffects {
            debuff_resistance: Some(0.5),
            debuff_resistance_table: Some("Ranged_ArchVillain_Res".into()),
            ..Default::default()
        };
        let readout = destiny_readout(&fx, &|_, _| Some(0.85), 50).unwrap();
        assert_eq!(value_rows(&readout), vec![("Debuff Resistance", "+42.5%")]);
    }

    #[test]
    fn destiny_click_heal_falls_back_without_an_archetype() {
        let fx = DestinyEffects {
            heal_scale: Some(0.9),
            ..Default::default()
        };
        let readout = destiny_readout(&fx, &|_, _| None, 50).unwrap();
        assert_eq!(value_rows(&readout), vec![("Heal", "on cast")]);
    }

    #[test]
    fn hybrid_layers_tag_passive_and_per_enemy_with_the_cap() {
        let fx = HybridEffects {
            tree: "melee_core".into(),
            passive: HashMap::from([("damage".to_string(), 0.02)]),
            front_loaded: HashMap::from([("protStun".to_string(), 10.0)]),
            per_target: HashMap::from([("resSmashing".to_string(), 0.01)]),
            max_targets: 4.0,
            duration: 20.0,
            recharge: 70.0,
        };
        let readout = hybrid_readout(&fx).unwrap();
        assert_eq!(readout.header, "Melee Hybrid");
        assert_eq!(
            value_rows(&readout),
            vec![
                ("Damage (passive)", "+2.0%"),
                ("Prot Stun", "Mag 10"),
                ("Res (S) /enemy", "+1.0% (max 4)"),
            ]
        );
        assert_eq!(readout.footer.as_deref(), Some("20s / 70s recharge"));
    }

    #[test]
    fn judgement_falls_back_to_scale_without_a_table_hit() {
        let fx = JudgementEffects {
            damage_type: "Lethal".into(),
            effect_area: "Cone".into(),
            range: 30.0,
            recharge_time: 90.0,
            damage_scale: 3.5,
            table_name: "Ranged_TempDamage".into(),
            ..Default::default()
        };
        let readout = judgement_readout(&fx, &|_, _| None, 50);
        assert_eq!(value_rows(&readout)[0], ("Damage (Lethal)", "3.5 scale"));
        assert_eq!(readout.footer, None);
    }

    #[test]
    fn genesis_fate_names_the_partner_slot() {
        let fx = GenesisEffects {
            tree: "fate".into(),
            enhances_slot: "destiny".into(),
            tier_percent: 0.35,
            ..Default::default()
        };
        let readout = genesis_readout(&fx).unwrap();
        assert_eq!(readout.header, "Enhances Destiny");
        assert_eq!(value_rows(&readout), vec![("Destiny Effects", "+35.0%")]);
    }

    /// The report: "Core and Radial should proc differently … the stats just
    /// show 75%". Both variants must state which proc fires how often.
    #[test]
    fn interface_states_each_procs_own_chance() {
        let fx = InterfaceEffects {
            procs: vec![
                InterfaceProc {
                    kind: "debuff".into(),
                    label: "-Damage".into(),
                    magnitude: Some(0.025),
                    chance: Some(0.25),
                    duration: Some(8.3),
                    ..Default::default()
                },
                InterfaceProc {
                    kind: "dot".into(),
                    label: "Fire".into(),
                    damage_scale: Some(0.125),
                    table_name: Some("Melee_Tempdamage".into()),
                    chance: Some(0.75),
                    duration: Some(4.3),
                    ..Default::default()
                },
            ],
        };
        let readout = interface_readout(&fx, &|_, _| None, 50).unwrap();
        assert_eq!(readout.header, "Proc Effects");
        assert_eq!(
            value_rows(&readout),
            vec![
                ("-Damage", "-2.5% (25% chance)"),
                ("DoT (Fire)", "12% scale (75% chance)"),
            ]
        );
    }

    #[test]
    fn interface_mez_shows_magnitude_not_a_percent() {
        let fx = InterfaceEffects {
            procs: vec![InterfaceProc {
                kind: "mez".into(),
                label: "Confuse".into(),
                magnitude: Some(2.0),
                chance: Some(0.08),
                ..Default::default()
            }],
        };
        let readout = interface_readout(&fx, &|_, _| None, 50).unwrap();
        assert_eq!(value_rows(&readout), vec![("Confuse", "Mag 2 (8% chance)")]);
    }
}
