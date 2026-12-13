use coh_data::{Enhancement, IoSlotting, Level, PowerDatabase};
use coh_math::enhancement::single_enhancement_values;

#[test]
fn triple_and_mixed_strength_pieces_use_their_own_scales() {
    let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../contract/thunderspy/bundle.json.gz");
    let db = PowerDatabase::from_gz_bytes(&std::fs::read(path).unwrap()).unwrap();
    let catalog = db.io_sets.as_ref().unwrap();
    let curves = db.enhancement_curves.as_ref().unwrap();
    let level = Level::constant(50);
    let rows: &[(&str, u8, &[(&str, f64)])] = &[
        (
            "superior_primalists_nature",
            3,
            &[
                ("Accuracy", 0.6162),
                ("Damage", 0.6162),
                ("Recharge", 0.6162),
            ],
        ),
        (
            "command_of_the_mastermind",
            2,
            &[("Damage", 0.625), ("Endurance", 0.5)],
        ),
    ];

    for &(id, number, scales) in rows {
        let set = catalog.get(id).unwrap();
        let piece = set.piece(number).unwrap();
        let slot = Enhancement::io_set(
            id,
            &set.name,
            usize::from(number - 1),
            piece,
            set.min_level,
            set.max_level,
            set.attuned_only,
            IoSlotting {
                attuned: true,
                io_level: level.get(),
                boost: 0,
            },
        );
        let values = single_enhancement_values(&slot, level, Some(catalog), curves).unwrap();
        assert_eq!(values.len(), scales.len());
        // Each boost template uses Melee_Boosts_33, which is 0.424 at level 50.
        for &(aspect, scale) in scales {
            let (_, actual) = values.iter().find(|(name, _)| name == aspect).unwrap();
            assert!(
                (actual - 0.424 * scale).abs() < 1e-8,
                "{id} #{number} {aspect}: {actual}"
            );
        }
    }
}
