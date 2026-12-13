use coh_data::{CharacterState, DatasetId, PowerDatabase, SelectedPower};

#[test]
fn quantum_and_twilight_shield_protect_outside_nova() {
    let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../contract/thunderspy/bundle.json.gz");
    let db = PowerDatabase::from_gz_bytes(&std::fs::read(path).unwrap()).unwrap();
    for (archetype, blast, nova, aura, shield) in [
        (
            "peacebringer",
            "luminous-blast",
            "Bright_Nova",
            "luminous-aura",
            "Quantum_Shield",
        ),
        (
            "warshade",
            "umbral-blast",
            "Dark_Nova",
            "umbral-aura",
            "Twilight_Shield",
        ),
    ] {
        let mut state = CharacterState::empty(DatasetId::Thunderspy);
        state.archetype.id = Some(archetype.into());
        state.level = 50;
        let primary = format!("{archetype}/{blast}");
        let secondary = format!("{archetype}/{aura}");
        state
            .primary
            .powers
            .push(SelectedPower::picked(nova, &primary, 6));
        state.primary.id = Some(primary);
        let mut toggle = SelectedPower::picked(shield, &secondary, 1);
        toggle.is_active = true;
        state.secondary.powers.push(toggle);
        state.secondary.id = Some(secondary);

        for nova_active in [false, true] {
            state.primary.powers[0].is_active = nova_active;
            let totals = coh_math::recalculate(&state, &db);
            let rows = &totals
                .power_projection
                .iter()
                .find(|p| p.power_internal_name == shield)
                .unwrap()
                .granted_magnitudes;
            for key in ["hold", "stun", "immobilize", "sleep"] {
                let row = rows.iter().find(|r| r.row_key == key);
                assert_eq!(
                    row.map(|r| r.value.base),
                    (!nova_active).then_some(3.0),
                    "{shield} {key}, Nova={nova_active}"
                );
                if let Some(row) = row {
                    assert!(row.label.ends_with(" Prot"), "{}", row.label);
                }
            }
            let bonuses = &totals.bonuses;
            assert_eq!(bonuses.protection_hold, if nova_active { 0.0 } else { 3.0 });
            assert_eq!(
                bonuses.protection_knockback,
                if nova_active { 0.0 } else { 10.0 }
            );
            assert_eq!(
                bonuses.mez_resist_hold, 0.0,
                "{shield}: PvP-only duration resistance reached PvE"
            );
            assert_eq!(
                rows.iter().any(|r| r.row_key == "resistance_energy"),
                !nova_active
            );
            // Nova has its own 15% resistance. The running shield still costs endurance in either form.
            assert!(
                (bonuses.resistance_energy - if nova_active { 15.0 } else { 22.5 }).abs() < 0.001
            );
            assert!((bonuses.toggle_end_cost - 0.26).abs() < 0.001);
        }
    }
}
