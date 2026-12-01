//! From a costume part's names to the files that draw it: which meshes in which `.geo` file,
//! and which `.texture` files.
//!
//! A part's model is `none`, a path (`V_MALE_HEAD.GEO/GEO_Head_V_Ninja_Oni`, where `*` stands
//! for both sides), or a short name the body part expands (`Smooth` on gloves is
//! `GEO_LArmL_Smooth` and `GEO_LArmR_Smooth` in `male_glove.geo`). Collars, brooches and cape
//! harnesses also take a word from the chest worn (`bin/chestgeolink.bin`). Textures expand the
//! same way, and `X_` names through the recipes of `bin/tricks.bin`. These rules were recovered from Homecoming's own files, not from the game's code;
//! `examples/part_report.rs` measures them against every part.

use std::collections::HashMap;

use crate::costume::Part;
use crate::parse7::{Parse7, Parse7Error};
use crate::tricks::{Trick, TrickSlots};

/// One row of `bin/bodyparts.bin`.
#[derive(Debug, Clone, PartialEq)]
pub struct BodyPart {
    /// What menus name it by: `Gloves`, `Chest`, `Cape` ...
    pub name: String,
    /// The middle of its mesh names: `LARM` gives `GEO_LArmL_…`.
    pub model_base: String,
    /// The start of its texture names: `GLOVE` gives `GLOVE_Smooth_01a`.
    pub texture_stem: String,
    /// The end of its model file's name: `GLOVE` gives `male_glove.geo`.
    pub file_stem: String,
    /// Two for gloves, boots: a left and a right mesh.
    pub bones: u32,
}

pub fn parse_body_parts(bytes: &[u8]) -> Result<Vec<BodyPart>, Parse7Error> {
    let file = Parse7::open(bytes)?;
    let mut root = file.root("bodyparts.bin");
    let parts = root.structs("body part", |r| {
        let name = r.string()?;
        r.int()?; // 7 in every row
        let bones = r.int()?;
        r.empty()?;
        let model_base = r.string()?;
        let texture_stem = r.string()?;
        let file_stem = r.string()?;
        // A second bone count, two flags, and bone ids: not needed to find files.
        for _ in 0..6 {
            r.int()?;
        }
        Ok(BodyPart {
            name,
            model_base,
            texture_stem,
            file_stem,
            bones,
        })
    })?;
    root.finish()?;
    Ok(parts)
}

/// One row of `bin/chestgeolink.bin`: the words a chest category lends to collar, brooch and
/// cape-harness meshes, in the order they are tried.
#[derive(Debug, Clone, PartialEq)]
pub struct ChestLink {
    /// An upper-body category: `Tight`, `Jacket`, `Armored` ...
    pub category: String,
    pub words: Vec<String>,
}

pub fn parse_chest_links(bytes: &[u8]) -> Result<Vec<ChestLink>, Parse7Error> {
    let file = Parse7::open(bytes)?;
    let mut root = file.root("chestgeolink.bin");
    let links = root.structs("chest link", |r| {
        let category = r.string()?;
        let words = r.strings()?;
        r.string()?; // source file
        Ok(ChestLink { category, words })
    })?;
    root.finish()?;
    Ok(links)
}

/// How the game names one body type's files. Not in any data file found: the client holds
/// these. Measured, not copied: every prefix here is what Homecoming's own explicit model paths
/// and texture folders use for that body type (`part_report` counts what each one resolves).
/// The NPC-only bodies (`BasicMale`, `BasicFemale`, `Villain`…) are left out: borrowing the
/// male and female prefixes resolved under a fifth of their parts.
struct BodyNaming {
    body: &'static str,
    file_prefix: &'static str,
    /// Female textures live as `sf_<stem>_<name>` beside the male `<stem>_<name>`.
    texture_prefix: Option<&'static str>,
}

const BODY_NAMING: [BodyNaming; 3] = [
    BodyNaming {
        body: "Male",
        file_prefix: "male",
        texture_prefix: None,
    },
    BodyNaming {
        body: "Female",
        file_prefix: "fem",
        texture_prefix: Some("sf"),
    },
    BodyNaming {
        body: "Huge",
        file_prefix: "huge",
        texture_prefix: None,
    },
];

/// Short cape names name the harness worn with the cape (`GEO_CapeHarness_Tight_Shoulder`);
/// the cape itself is cloth. The client holds this too; Homecoming's own cape entries spell
/// `GEO_CapeHarness_…` out where they give a full name.
const MODEL_BASE_ALIASES: [(&str, &str); 1] = [("Cape", "CapeHarness")];

/// What exists in the game's files: model files with their mesh names, and texture files. Add
/// the newer layer first (Homecoming's `live` before `issue24`): the first file of a name wins.
#[derive(Debug, Default)]
pub struct AssetIndex {
    geo: HashMap<String, GeoEntry>,
    textures: HashMap<String, String>,
    tricks: HashMap<String, Trick>,
}

#[derive(Debug)]
struct GeoEntry {
    path: String,
    meshes: Vec<String>,
}

impl AssetIndex {
    /// A `.geo` file at `path` (e.g. `player_library/MALE_GLOVE.geo`) and its mesh names.
    pub fn add_geo(&mut self, path: &str, meshes: Vec<String>) {
        self.geo.entry(key(file_name(path))).or_insert(GeoEntry {
            path: path.to_owned(),
            meshes,
        });
    }

    pub fn add_texture(&mut self, path: &str) {
        let name = file_name(path);
        let stem = name.strip_suffix(".texture").unwrap_or(name);
        self.textures
            .entry(key(stem))
            .or_insert_with(|| path.to_owned());
    }

    fn mesh(&self, file: &str, mesh: &str) -> Option<ResolvedMesh> {
        let entry = self.geo.get(&key(file))?;
        let wanted = key(mesh);
        // What follows `__` in a mesh name is a render tag (`__dblsided`, `__Collar2x`,
        // `__Alpha`), not part of the name: the table and the file each may or may not carry
        // one, so an exact match is preferred and the names before `__` decide otherwise.
        let found = entry
            .meshes
            .iter()
            .find(|name| key(name) == wanted)
            .or_else(|| {
                let wanted_name = untagged(&wanted);
                entry
                    .meshes
                    .iter()
                    .find(|name| untagged(&key(name)) == wanted_name)
            })?;
        Some(ResolvedMesh {
            file: entry.path.clone(),
            mesh: found.clone(),
        })
    }

    fn has_file(&self, file: &str) -> bool {
        self.geo.contains_key(&key(file))
    }

    /// The recipes of one `bin/tricks.bin`; as with files, the first of a name wins.
    pub fn add_tricks(&mut self, tricks: Vec<Trick>) {
        for trick in tricks {
            self.tricks.entry(key(&trick.name)).or_insert(trick);
        }
    }

    fn texture(&self, name: &str) -> Option<&str> {
        self.textures.get(&key(name)).map(String::as_str)
    }

    /// `None` if no trick has this name; a slot whose texture is not a file is an error.
    fn effect(&self, name: &str) -> Option<Result<EffectTextures, Unresolved>> {
        let trick = self.tricks.get(&key(name))?;
        let slots = trick.slots.try_map(|texture| {
            let bare = texture.strip_prefix('!').unwrap_or(texture);
            let bare = bare
                .strip_suffix(".tga")
                .or_else(|| bare.strip_suffix(".TGA"))
                .unwrap_or(bare);
            match key(bare).as_str() {
                "swappable" => return Ok(SlotTexture::Swappable),
                "%dynamic%" => return Ok(SlotTexture::Dynamic),
                "texture_name" => return Ok(SlotTexture::Placeholder),
                _ => {}
            }
            self.texture(bare)
                .map(|path| SlotTexture::File(path.to_owned()))
                .ok_or_else(|| Unresolved::EffectTextureMissing {
                    effect: trick.name.clone(),
                    texture: texture.clone(),
                })
        });
        Some(slots.map(|slots| EffectTextures {
            name: trick.name.clone(),
            slots,
        }))
    }
}

/// The game's own tables, needed to expand short names.
#[derive(Debug)]
pub struct Naming {
    body_parts: Vec<BodyPart>,
    chest_links: Vec<ChestLink>,
}

impl Naming {
    pub fn new(body_parts: Vec<BodyPart>, chest_links: Vec<ChestLink>) -> Self {
        Self {
            body_parts,
            chest_links,
        }
    }

    pub fn chest_categories(&self) -> impl Iterator<Item = &str> {
        self.chest_links.iter().map(|link| link.category.as_str())
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ResolvedMesh {
    /// The `.geo` file's path in its bundle.
    pub file: String,
    /// The mesh's name as stored, suffix and all.
    pub mesh: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ResolvedTexture {
    None,
    /// `Mask`: the pattern the player picks from the menu decides it.
    Pattern,
    /// A `.texture` file's path in its bundle.
    File(String),
    /// A texture recipe from `bin/tricks.bin`, its slots found as files.
    Effect(Box<EffectTextures>),
}

/// A trick with each of its slots found.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct EffectTextures {
    pub name: String,
    pub slots: TrickSlots<SlotTexture>,
}

/// What a trick's slot holds. Besides texture names, tricks use three words of their own,
/// counted over Homecoming's 16,506 tricks.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SlotTexture {
    /// A `.texture` path in its bundle.
    File(String),
    /// `Swappable`: filled at runtime; 455 of its 472 uses are the two-colour slots, so likely
    /// the part's own pattern.
    Swappable,
    /// `%DYNAMIC%`: generated at runtime; only ever in the last slot.
    Dynamic,
    /// `texture_name`: the authoring tool's unfilled default, in every kind of slot.
    Placeholder,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ResolvedPart {
    /// Empty for a part with no model (`none`): a texture-only or "None" choice.
    pub meshes: Vec<ResolvedMesh>,
    pub texture_1: ResolvedTexture,
    pub texture_2: ResolvedTexture,
}

/// Why a part's files were not found. Each is a different kind of gap, so the report can
/// count them apart.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Unresolved {
    UnknownBodyPart(String),
    /// The body type has no file naming here (the NPC-only `Villain` bodies).
    UnknownBodyType(String),
    FileMissing(String),
    MeshMissing {
        file: String,
        meshes: Vec<String>,
    },
    /// No texture file and no trick by any form of this name.
    TextureMissing(String),
    /// An `X_` name with no trick in `bin/tricks.bin`.
    EffectMissing(String),
    /// A trick names a texture no file holds.
    EffectTextureMissing {
        effect: String,
        texture: String,
    },
}

/// Finds the files for `part`, worn on `body_part` by `body`, with a chest of category
/// `chest` (which only collars, brooches and cape harnesses depend on).
pub fn resolve_part(
    part: &Part,
    body: &str,
    body_part: &str,
    chest: &str,
    naming: &Naming,
    assets: &AssetIndex,
) -> Result<ResolvedPart, Unresolved> {
    let meshes = resolve_model(&part.model, body, body_part, chest, naming, assets)?;
    Ok(ResolvedPart {
        meshes,
        texture_1: resolve_texture(&part.texture_1, body, body_part, naming, assets)?,
        texture_2: resolve_texture(&part.texture_2, body, body_part, naming, assets)?,
    })
}

fn resolve_model(
    model: &str,
    body: &str,
    body_part: &str,
    chest: &str,
    naming: &Naming,
    assets: &AssetIndex,
) -> Result<Vec<ResolvedMesh>, Unresolved> {
    if model.is_empty() || model.eq_ignore_ascii_case("none") {
        return Ok(Vec::new());
    }
    let words = naming
        .chest_links
        .iter()
        .find(|link| link.category.eq_ignore_ascii_case(chest))
        .map(|link| link.words.as_slice())
        .unwrap_or_default();
    let appended = |plain: &[String], word: &str| -> Vec<String> {
        plain.iter().map(|mesh| format!("{mesh}_{word}")).collect()
    };
    if let Some((file, mesh)) = model.split_once('/') {
        let plain: Vec<String> = if mesh.contains('*') {
            ["L", "R"].map(|side| mesh.replace('*', side)).to_vec()
        } else {
            vec![mesh.to_owned()]
        };
        let linked = words.iter().map(|word| appended(&plain, word));
        return first_found(assets, file, &plain, linked);
    }
    let part = body_part_named(naming, body_part)?;
    let file = format!("{}_{}.geo", body_naming(body)?.file_prefix, part.file_stem);
    if model.len() > 4 && model[..4].eq_ignore_ascii_case("GEO_") {
        let plain = vec![model.to_owned()];
        let linked = words.iter().map(|word| appended(&plain, word));
        return first_found(assets, &file, &plain, linked);
    }
    let sides: &[&str] = if part.bones == 2 { &["L", "R"] } else { &[""] };
    let plain: Vec<String> = sides
        .iter()
        .map(|side| format!("GEO_{}{side}_{model}", part.model_base))
        .collect();
    let base = MODEL_BASE_ALIASES
        .iter()
        .find(|(name, _)| name.eq_ignore_ascii_case(&part.name))
        .map_or(part.model_base.as_str(), |(_, alias)| alias);
    // The chest's word goes in the middle (`GEO_Collar_Tight_Full`) or at the end
    // (`GEO_Back_Cyberpunk_01_Tight`); each word is tried in the order the table gives.
    let linked = words.iter().flat_map(|word| {
        [
            vec![format!("GEO_{base}_{word}_{model}")],
            appended(&plain, word),
        ]
    });
    first_found(assets, &file, &plain, linked)
}

/// The plain names first, then each alternative in turn; if none exists, the plain names'
/// failure is the one reported.
fn first_found(
    assets: &AssetIndex,
    file: &str,
    plain: &[String],
    alternatives: impl Iterator<Item = Vec<String>>,
) -> Result<Vec<ResolvedMesh>, Unresolved> {
    let failure = match found_any(assets, file, plain.to_vec()) {
        Ok(found) => return Ok(found),
        Err(failure) => failure,
    };
    alternatives
        .filter_map(|wanted| found_any(assets, file, wanted).ok())
        .next()
        .ok_or(failure)
}

/// Every wanted mesh that exists; at least one must. One-sided pieces (`Armored_Lft`) exist
/// on one side only.
fn found_any(
    assets: &AssetIndex,
    file: &str,
    wanted: Vec<String>,
) -> Result<Vec<ResolvedMesh>, Unresolved> {
    let found: Vec<ResolvedMesh> = wanted
        .iter()
        .filter_map(|mesh| assets.mesh(file, mesh))
        .collect();
    match (found.is_empty(), assets.has_file(file)) {
        (false, _) => Ok(found),
        (true, false) => Err(Unresolved::FileMissing(file.to_owned())),
        (true, true) => Err(Unresolved::MeshMissing {
            file: file.to_owned(),
            meshes: wanted,
        }),
    }
}

fn resolve_texture(
    name: &str,
    body: &str,
    body_part: &str,
    naming: &Naming,
    assets: &AssetIndex,
) -> Result<ResolvedTexture, Unresolved> {
    if name.is_empty() || name.eq_ignore_ascii_case("none") {
        return Ok(ResolvedTexture::None);
    }
    if name.eq_ignore_ascii_case("mask") {
        return Ok(ResolvedTexture::Pattern);
    }
    let literal = name.strip_prefix('!');
    let bare = literal.unwrap_or(name);
    if bare.len() > 2 && bare[..2].eq_ignore_ascii_case("x_") {
        return match assets.effect(bare) {
            Some(effect) => effect.map(|found| ResolvedTexture::Effect(Box::new(found))),
            None => Err(Unresolved::EffectMissing(bare.to_owned())),
        };
    }
    let mut candidates = Vec::new();
    if literal.is_none() {
        let part = body_part_named(naming, body_part)?;
        let stem = &part.texture_stem;
        if let Some(prefix) = body_naming(body)?.texture_prefix {
            candidates.push(format!("{prefix}_{stem}_{bare}"));
        }
        candidates.push(format!("{stem}_{bare}"));
    }
    candidates.push(bare.to_owned());
    if let Some(path) = candidates.iter().find_map(|c| assets.texture(c)) {
        return Ok(ResolvedTexture::File(path.to_owned()));
    }
    // A few recipes lack the `X_` (`Widow_Shader_Emblem`); a file of the name comes first.
    match assets.effect(bare) {
        Some(effect) => effect.map(|found| ResolvedTexture::Effect(Box::new(found))),
        None => Err(Unresolved::TextureMissing(name.to_owned())),
    }
}

fn body_part_named<'a>(naming: &'a Naming, name: &str) -> Result<&'a BodyPart, Unresolved> {
    naming
        .body_parts
        .iter()
        .find(|part| part.name.eq_ignore_ascii_case(name))
        .ok_or_else(|| Unresolved::UnknownBodyPart(name.to_owned()))
}

fn body_naming(body: &str) -> Result<&'static BodyNaming, Unresolved> {
    BODY_NAMING
        .iter()
        .find(|naming| naming.body.eq_ignore_ascii_case(body))
        .ok_or_else(|| Unresolved::UnknownBodyType(body.to_owned()))
}

fn file_name(path: &str) -> &str {
    path.rsplit('/').next().unwrap_or(path)
}

fn key(name: &str) -> String {
    name.to_ascii_lowercase()
}

fn untagged(name: &str) -> &str {
    name.split("__").next().unwrap_or(name)
}
