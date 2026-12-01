//! The naming rules against a small hand-built index; `examples/part_report.rs` measures them
//! against every part of a real install.

use coh_costume::{
    resolve_part, AssetIndex, BodyPart, ChestLink, Naming, Part, ResolvedMesh, ResolvedTexture,
    SlotTexture, Trick, TrickSlots, Unresolved,
};

fn body_part(
    name: &str,
    model_base: &str,
    texture_stem: &str,
    file_stem: &str,
    bones: u32,
) -> BodyPart {
    BodyPart {
        name: name.into(),
        model_base: model_base.into(),
        texture_stem: texture_stem.into(),
        file_stem: file_stem.into(),
        bones,
    }
}

fn naming() -> Naming {
    Naming::new(
        vec![
            body_part("Gloves", "LARM", "GLOVE", "GLOVE", 2),
            body_part("Collar", "Collar", "Collar", "Collar", 1),
            body_part("Cape", "Cape", "Cape", "Cape", 1),
            body_part("Back", "Back", "Back", "Back", 1),
            body_part("Chest", "Chest", "Chest", "SHIRT", 1),
            body_part("Head", "Head", "FACE", "Head", 1),
        ],
        vec![
            ChestLink {
                category: "Tight".into(),
                words: vec!["Tight".into()],
            },
            ChestLink {
                category: "Armored".into(),
                words: vec!["Armored".into(), "armor".into()],
            },
        ],
    )
}

fn assets() -> AssetIndex {
    let mut index = AssetIndex::default();
    // The newer layer first: its copy of a name wins.
    index.add_geo(
        "player_library/fem_GLOVE.geo",
        vec!["GEO_LArmL_Smooth".into()],
    );
    index.add_geo(
        "player_library/FEM_GLOVE.geo",
        vec!["GEO_LArmL_Smooth".into(), "GEO_LArmR_Smooth".into()],
    );
    index.add_geo(
        "player_library/MALE_GLOVE.geo",
        vec![
            "GEO_LArmL_Smooth".into(),
            "GEO_LArmR_Smooth".into(),
            "GEO_LArmL_Armored_Lft".into(),
        ],
    );
    index.add_geo(
        "player_library/V_MALE_GLOVE.GEO",
        vec![
            "GEO_LArmL_Monstrous_01".into(),
            "GEO_LArmR_Monstrous_01".into(),
        ],
    );
    index.add_geo(
        "player_library/male_Collar.geo",
        vec!["GEO_Collar_armor_Full__Collar2x".into()],
    );
    index.add_geo(
        "player_library/male_Cape.geo",
        vec!["GEO_CapeHarness_Tight_Shoulder".into()],
    );
    index.add_geo(
        "player_library/N_Male_BackPack_01.geo",
        vec!["GEO_Back_Pack_01_Tight__SpineFix".into()],
    );
    index.add_geo(
        "player_library/N_Fem_Fish_Monster_01.geo",
        vec!["GEO_Vampire_Broach".into()],
    );
    index.add_geo(
        "player_library/V_MALE_HEAD.geo",
        vec!["GEO_Head_V_Ninja_Oni".into()],
    );
    for path in [
        "texture_library/live/Glove_Smooth_01a.texture",
        "texture_library/old/Glove_Smooth_01a.texture",
        "texture_library/PLAYERS/AVATAR/Male/Chest/Chest_Plant_02a.texture",
        "texture_library/PLAYERS/AVATAR/Female/Chest/sf_Chest_Plant_02a.texture",
        "texture_library/V_PLAYERS/Head/Face_V_Ninja_Oni.texture",
        "texture_library/shaders/shader_white_tintable.texture",
        "texture_library/eyes/eyes_sweetheart_01_dc.texture",
        "texture_library/widow/Widow_Emblem_01.texture",
    ] {
        index.add_texture(path);
    }
    index.add_tricks(vec![
        Trick {
            name: "X_Eyes_Sweetheart_01".into(),
            source_file: String::new(),
            slots: TrickSlots {
                base: Some("Shader_White_Tintable.tga".into()),
                dual_color: Some("Eyes_Sweetheart_01_DC".into()),
                mask: Some("Swappable".into()),
                base_2: Some("texture_name".into()),
                last_slot: Some("%DYNAMIC%".into()),
                ..TrickSlots::default()
            },
        },
        Trick {
            name: "Widow_Shader_Emblem".into(),
            source_file: String::new(),
            slots: TrickSlots {
                base: Some("!Widow_Emblem_01".into()),
                ..TrickSlots::default()
            },
        },
        Trick {
            name: "X_Broken".into(),
            source_file: String::new(),
            slots: TrickSlots {
                base: Some("No_Such_Texture".into()),
                ..TrickSlots::default()
            },
        },
    ]);
    index
}

fn part(model: &str, texture_1: &str, texture_2: &str) -> Part {
    Part {
        display_name: String::new(),
        model_display_name: String::new(),
        model: model.into(),
        texture_1: texture_1.into(),
        texture_2: texture_2.into(),
        fx: String::new(),
        keys: vec![],
        keys_second: vec![],
        tags: vec![],
        unnamed_flags: [false; 6],
        flags: vec![],
        requires: vec![],
    }
}

fn mesh(file: &str, mesh: &str) -> ResolvedMesh {
    ResolvedMesh {
        file: format!("player_library/{file}"),
        mesh: mesh.into(),
    }
}

fn resolve(
    model: &str,
    texture_1: &str,
    body: &str,
    body_part: &str,
    chest: &str,
) -> Result<coh_costume::ResolvedPart, Unresolved> {
    resolve_part(
        &part(model, texture_1, "none"),
        body,
        body_part,
        chest,
        &naming(),
        &assets(),
    )
}

#[test]
fn a_short_name_expands_to_both_sides_in_the_body_types_file() {
    let resolved = resolve("Smooth", "Smooth_01a", "Male", "Gloves", "Tight").expect("resolves");
    assert_eq!(
        resolved.meshes,
        [
            mesh("MALE_GLOVE.geo", "GEO_LArmL_Smooth"),
            mesh("MALE_GLOVE.geo", "GEO_LArmR_Smooth"),
        ]
    );
    // Both layers hold the texture; the one added first wins.
    assert_eq!(
        resolved.texture_1,
        ResolvedTexture::File("texture_library/live/Glove_Smooth_01a.texture".into())
    );
}

#[test]
fn the_newer_layers_file_wins_even_with_fewer_meshes() {
    let resolved = resolve("Smooth", "none", "Female", "Gloves", "Tight").expect("resolves");
    assert_eq!(resolved.meshes, [mesh("fem_GLOVE.geo", "GEO_LArmL_Smooth")]);
}

#[test]
fn a_one_sided_piece_resolves_to_the_side_that_exists() {
    let resolved = resolve("Armored_Lft", "none", "Male", "Gloves", "Tight").expect("resolves");
    assert_eq!(
        resolved.meshes,
        [mesh("MALE_GLOVE.geo", "GEO_LArmL_Armored_Lft")]
    );
}

#[test]
fn a_path_with_a_wildcard_names_both_sides() {
    let resolved = resolve(
        "V_MALE_GLOVE.GEO/GEO_LArm*_Monstrous_01",
        "none",
        "Male",
        "Gloves",
        "Tight",
    )
    .expect("resolves");
    assert_eq!(resolved.meshes.len(), 2);
    assert_eq!(resolved.meshes[1].mesh, "GEO_LArmR_Monstrous_01");
}

#[test]
fn a_collar_takes_its_chests_word_in_order_and_ignores_render_tags() {
    assert!(matches!(
        resolve("Full", "none", "Male", "Collar", "Tight"),
        Err(Unresolved::MeshMissing { .. })
    ));
    let resolved = resolve("Full", "none", "Male", "Collar", "Armored").expect("resolves");
    assert_eq!(
        resolved.meshes,
        [mesh("male_Collar.geo", "GEO_Collar_armor_Full__Collar2x")]
    );
}

#[test]
fn a_cape_name_is_its_harness_and_a_path_can_take_the_word_at_its_end() {
    let cape = resolve("Shoulder", "none", "Male", "Cape", "Tight").expect("resolves");
    assert_eq!(
        cape.meshes,
        [mesh("male_Cape.geo", "GEO_CapeHarness_Tight_Shoulder")]
    );
    let pack = resolve(
        "N_Male_BackPack_01.geo/GEO_Back_Pack_01",
        "none",
        "Male",
        "Back",
        "Tight",
    )
    .expect("resolves");
    assert_eq!(pack.meshes[0].mesh, "GEO_Back_Pack_01_Tight__SpineFix");
}

#[test]
fn female_textures_prefer_their_own_copy_over_the_male_one() {
    let female = resolve("none", "Plant_02a", "Female", "Chest", "Tight").expect("resolves");
    let male = resolve("none", "Plant_02a", "Male", "Chest", "Tight").expect("resolves");
    assert!(
        matches!(female.texture_1, ResolvedTexture::File(path) if path.ends_with("sf_Chest_Plant_02a.texture"))
    );
    assert!(matches!(male.texture_1, ResolvedTexture::File(path) if path.contains("/Male/")));
}

#[test]
fn literal_pattern_effect_and_missing_textures() {
    let oni = resolve_part(
        &part(
            "V_MALE_HEAD.GEO/GEO_Head_V_Ninja_Oni",
            "!Face_V_Ninja_Oni",
            "Mask",
        ),
        "Male",
        "Head",
        "Tight",
        &naming(),
        &assets(),
    )
    .expect("resolves");
    assert!(matches!(oni.texture_1, ResolvedTexture::File(_)));
    assert_eq!(oni.texture_2, ResolvedTexture::Pattern);
    // An `X_` name is never looked for as a file: this index has no trick by that name.
    assert_eq!(
        resolve("none", "!X_Head_FireIce_01", "Male", "Head", "Tight"),
        Err(Unresolved::EffectMissing("X_Head_FireIce_01".into()))
    );
    assert_eq!(
        resolve("none", "Masked", "Male", "Gloves", "Tight"),
        Err(Unresolved::TextureMissing("Masked".into()))
    );
}

#[test]
fn an_npc_body_type_and_an_unknown_file_are_reported() {
    assert_eq!(
        resolve("Smooth", "none", "Villain", "Gloves", "Tight"),
        Err(Unresolved::UnknownBodyType("Villain".into()))
    );
    assert_eq!(
        resolve(
            "N_Male_LordofWinter_01.GEO/GEO_Eyes",
            "none",
            "Male",
            "Head",
            "Tight"
        ),
        Err(Unresolved::FileMissing("N_Male_LordofWinter_01.GEO".into()))
    );
}

#[test]
fn a_tag_the_table_carries_and_the_file_does_not_still_matches() {
    let resolved = resolve(
        "N_Fem_Fish_Monster_01.geo/GEO_Vampire_Broach__Alpha",
        "none",
        "Female",
        "Collar",
        "Tight",
    )
    .expect("resolves");
    assert_eq!(resolved.meshes[0].mesh, "GEO_Vampire_Broach");
}

#[test]
fn an_effect_name_resolves_through_its_trick_slots() {
    let resolved = resolve(
        "none",
        "!X_Eyes_Sweetheart_01",
        "Female",
        "EyeDetail",
        "Tight",
    );
    let Ok(ResolvedTexture::Effect(effect)) = resolved.map(|part| part.texture_1) else {
        panic!("not an effect");
    };
    let slots = effect.slots;
    assert_eq!(
        slots.base,
        Some(SlotTexture::File(
            "texture_library/shaders/shader_white_tintable.texture".into()
        ))
    );
    assert_eq!(
        slots.dual_color,
        Some(SlotTexture::File(
            "texture_library/eyes/eyes_sweetheart_01_dc.texture".into()
        ))
    );
    assert_eq!(slots.mask, Some(SlotTexture::Swappable));
    assert_eq!(slots.base_2, Some(SlotTexture::Placeholder));
    assert_eq!(slots.last_slot, Some(SlotTexture::Dynamic));
    assert_eq!(slots.multiply, None);
}

#[test]
fn a_name_without_x_that_is_no_file_is_tried_as_a_trick() {
    let resolved =
        resolve("none", "!Widow_Shader_Emblem", "Female", "Chest", "Tight").expect("resolves");
    assert!(
        matches!(resolved.texture_1, ResolvedTexture::Effect(effect) if effect.slots.base.is_some())
    );
}

#[test]
fn a_missing_trick_and_a_trick_naming_no_file_are_reported() {
    assert_eq!(
        resolve(
            "none",
            "X_CustomWeapon_PulseRifle_Vanguard01",
            "Male",
            "Chest",
            "Tight"
        ),
        Err(Unresolved::EffectMissing(
            "X_CustomWeapon_PulseRifle_Vanguard01".into()
        ))
    );
    assert_eq!(
        resolve("none", "X_Broken", "Male", "Chest", "Tight"),
        Err(Unresolved::EffectTextureMissing {
            effect: "X_Broken".into(),
            texture: "No_Such_Texture".into()
        })
    );
}
