//! `bin/costume.bin`: the character editor's menus, down to each costume part.
//!
//! The tree is body type → origin → region → category → menu → part. The field sequence of
//! each level was recovered from Homecoming's file with no reference parser to copy: for each
//! level, the one sequence under which every record of that level closes exactly. Fields
//! whose meaning is not settled keep a neutral name and say what was seen in them.
//!
//! Names here are message keys (`P3446401668`), not English; resolving them is a separate step.

use crate::parse7::{Parse7, Parse7Error, Record};

/// A body type's whole menu tree: `Male`, `Female`, `Huge`, and the NPC-only ones.
#[derive(Debug, Clone, PartialEq)]
pub struct BodyType {
    pub name: String,
    pub origins: Vec<Origin>,
}

/// A set of regions offered to one origin: `All`, or an Arachnos soldier/widow branch.
#[derive(Debug, Clone, PartialEq)]
pub struct Origin {
    pub name: String,
    pub source_file: String,
    pub regions: Vec<Region>,
    /// From `OFFSETS_GLOVES.CTM`: how far to move a piece worn with a given glove or shield.
    pub model_offsets: Vec<ModelOffset>,
}

/// An adjustment keyed by a model name (`Armored_Lft`, `V_MALE_GLOVE.GEO/GEO_LarmL_Riot_01`).
#[derive(Debug, Clone, PartialEq)]
pub struct ModelOffset {
    pub model: String,
    pub source_file: String,
    /// Six numbers, most zero. The last three hold values like 0.0873 (5° in radians), so the
    /// likely reading is a shift then a turn; nothing uses them yet to confirm that.
    pub values: [f32; 6],
}

/// A top-level editor tab: Head, Upper Body, Weapons, Auras ...
#[derive(Debug, Clone, PartialEq)]
pub struct Region {
    pub name: String,
    pub source_file: String,
    pub display_name: String,
    /// Seen: `CustomShields`.
    pub keys: Vec<String>,
    pub categories: Vec<Category>,
    /// Seen: `050-030-000_COSTUME_HEAD`.
    pub store_product: String,
}

/// A choice within a region (Standard, Robes, Armored ...), which decides which menus show.
#[derive(Debug, Clone, PartialEq)]
pub struct Category {
    pub name: String,
    pub source_file: String,
    pub display_name: String,
    /// Seen: `PointyEars`, `ZOMBIE!`, `CrabBackpack`.
    pub keys: Vec<String>,
    /// Seen: `cloth`.
    pub tags: Vec<String>,
    pub menus: Vec<Menu>,
    /// Three flags of unsettled meaning; set on 10, 6 and 5 of Homecoming's 853 categories.
    pub unnamed_flags: [bool; 3],
}

/// One dropdown of parts for one body part, e.g. Head's "Face" or Weapons' assault rifle.
#[derive(Debug, Clone, PartialEq)]
pub struct Menu {
    pub display_name: String,
    /// The body part the chosen piece goes on: `Head`, `WepR`, `Aura_2` ...
    pub body_part: String,
    /// Seen: `Collar`, `Cape`, `Top`.
    pub linked_part: String,
    /// Seen: `CrabBackpack`, `CustomWeapon_ArachnosAssaultRifle`.
    pub keys: Vec<String>,
    /// Seen: `AnimalHead`, `cloth`.
    pub tags: Vec<String>,
    pub unnamed_flag: bool,
    /// Animation bits the menu sets on the preview figure, e.g. `PROFILE`, `WEAPON`, `COMBAT`.
    pub anim_bits: Vec<String>,
    pub anim_bits_second: Vec<String>,
    /// Six numbers set on 1,043 menus, e.g. `0.70 2.6 13.5 0 4.8 4.2`; likely the editor's
    /// camera for this menu.
    pub view: [f32; 6],
    /// Seen: 0, 1, 2, 4.
    pub kind: u32,
    pub unnamed_flag_second: bool,
    pub parts: Vec<Part>,
    pub patterns: Vec<Pattern>,
    /// Weapon sheathed/drawn toggles and linked menus, each holding menus of its own.
    pub linked_groups: Vec<LinkedGroup>,
}

/// A selectable piece: what the player picks from a menu.
#[derive(Debug, Clone, PartialEq)]
pub struct Part {
    pub display_name: String,
    /// A second name key, set on about half of parts.
    pub model_display_name: String,
    /// `none`, a short name (`Smooth`, `Armored_Lft`) the body part's naming rules expand, or a
    /// path `V_MALE_HEAD.GEO/GEO_Head_V_Ninja_Oni`, which may hold a `*` wildcard.
    pub model: String,
    pub texture_1: String,
    /// `none`, a texture name, or `Mask`: the pattern the player picks from the menu.
    pub texture_2: String,
    /// An effect file, mostly for auras: `AurasPath/Fire/Fire_Trail.fx`.
    pub fx: String,
    /// Seen: `Phantom_Pauldrons`, `dtoledoo7`.
    pub keys: Vec<String>,
    /// Seen: `Katana_Default`, `Crab_Spider_Backpack_Civilian_Male`.
    pub keys_second: Vec<String>,
    /// Seen: `EyeAura`, `cloth`, `AnimalHead`.
    pub tags: Vec<String>,
    /// Six flags of unsettled meaning (record fields 10–14 and 16); sampled parts showed no
    /// pattern.
    pub unnamed_flags: [bool; 6],
    /// Seen: `LockedShoulder`, `NonStandardTorso`.
    pub flags: Vec<String>,
    /// A postfix condition for showing the part, e.g. `AwakenedTorso menutag? !`.
    pub requires: Vec<String>,
}

/// A pattern for a part whose second texture is `Mask`: `Stars`, `Tiger`, `Celtic` ...
#[derive(Debug, Clone, PartialEq)]
pub struct Pattern {
    pub name: String,
    pub display_name: String,
    pub unnamed_flags: [bool; 4],
}

/// Weapons' sheathed toggle and similar: two icons, two button names, and the menus inside.
#[derive(Debug, Clone, PartialEq)]
pub struct LinkedGroup {
    pub icon: String,
    pub icon_linked: String,
    pub on_button: String,
    pub off_button: String,
    pub menus: Vec<Menu>,
}

/// Reads the whole of `costume.bin`.
pub fn parse_costumes(bytes: &[u8]) -> Result<Vec<BodyType>, Parse7Error> {
    let file = Parse7::open(bytes)?;
    file.records("body type")
        .map(|mut record| {
            let body = BodyType {
                name: record.string()?,
                origins: record.structs("origin", read_origin)?,
            };
            record.finish()?;
            Ok(body)
        })
        .collect()
}

fn read_origin(r: &mut Record) -> Result<Origin, Parse7Error> {
    let name = r.string()?;
    let source_file = r.string()?;
    // Skin colours, a second colour list, and the named colour palettes: not needed yet.
    r.skip_structs("skin colours")?;
    r.skip_structs("colours")?;
    r.skip_structs("colour palette")?;
    let regions = r.structs("region", read_region)?;
    // Whole costume sets (the editor's "Sets" menu): not needed yet.
    r.skip_structs("costume set")?;
    let model_offsets = r.structs("model offset", |r| {
        Ok(ModelOffset {
            model: r.string()?,
            source_file: r.string()?,
            values: [
                r.float()?,
                r.float()?,
                r.float()?,
                r.float()?,
                r.float()?,
                r.float()?,
            ],
        })
    })?;
    Ok(Origin {
        name,
        source_file,
        regions,
        model_offsets,
    })
}

fn read_region(r: &mut Record) -> Result<Region, Parse7Error> {
    Ok(Region {
        name: r.string()?,
        source_file: r.string()?,
        display_name: r.string()?,
        keys: r.strings()?,
        categories: r.structs("category", read_category)?,
        store_product: r.string()?,
    })
}

fn read_category(r: &mut Record) -> Result<Category, Parse7Error> {
    let name = r.string()?;
    let source_file = r.string()?;
    let display_name = r.string()?;
    let keys = r.strings()?;
    r.empty()?;
    let tags = r.strings()?;
    let menus = r.structs("menu", read_menu)?;
    let unnamed_flags = [r.bool()?, r.bool()?, r.bool()?];
    r.empty()?;
    Ok(Category {
        name,
        source_file,
        display_name,
        keys,
        tags,
        menus,
        unnamed_flags,
    })
}

fn read_menu(r: &mut Record) -> Result<Menu, Parse7Error> {
    let display_name = r.string()?;
    let body_part = r.string()?;
    let linked_part = r.string()?;
    let keys = r.strings()?;
    let tags = r.strings()?;
    r.empty()?;
    let unnamed_flag = r.bool()?;
    let anim_bits = r.strings()?;
    let anim_bits_second = r.strings()?;
    let view = [
        r.float()?,
        r.float()?,
        r.float()?,
        r.float()?,
        r.float()?,
        r.float()?,
    ];
    let kind = r.int()?;
    let unnamed_flag_second = r.bool()?;
    let parts = r.structs("part", read_part)?;
    let patterns = r.structs("pattern", read_pattern)?;
    r.empty()?;
    r.empty()?;
    r.empty()?;
    // The face-shape presets of the editor's Shape menu: slider values, not parts.
    r.skip_structs("face shape")?;
    r.empty()?;
    r.empty()?;
    r.empty()?;
    let linked_groups = r.structs("linked group", read_linked_group)?;
    Ok(Menu {
        display_name,
        body_part,
        linked_part,
        keys,
        tags,
        unnamed_flag,
        anim_bits,
        anim_bits_second,
        view,
        kind,
        unnamed_flag_second,
        parts,
        patterns,
        linked_groups,
    })
}

fn read_part(r: &mut Record) -> Result<Part, Parse7Error> {
    let display_name = r.string()?;
    let model_display_name = r.string()?;
    let model = r.string()?;
    let texture_1 = r.string()?;
    let texture_2 = r.string()?;
    let fx = r.string()?;
    r.empty()?;
    let keys = r.strings()?;
    let keys_second = r.strings()?;
    let tags = r.strings()?;
    let (a, b, c, d, e) = (r.bool()?, r.bool()?, r.bool()?, r.bool()?, r.bool()?);
    r.empty()?;
    let f = r.bool()?;
    Ok(Part {
        display_name,
        model_display_name,
        model,
        texture_1,
        texture_2,
        fx,
        keys,
        keys_second,
        tags,
        unnamed_flags: [a, b, c, d, e, f],
        flags: r.strings()?,
        requires: r.strings()?,
    })
}

fn read_pattern(r: &mut Record) -> Result<Pattern, Parse7Error> {
    let name = r.string()?;
    let display_name = r.string()?;
    r.empty()?;
    r.empty()?;
    r.empty()?;
    let unnamed_flags = [r.bool()?, r.bool()?, r.bool()?, r.bool()?];
    r.empty()?;
    Ok(Pattern {
        name,
        display_name,
        unnamed_flags,
    })
}

fn read_linked_group(r: &mut Record) -> Result<LinkedGroup, Parse7Error> {
    Ok(LinkedGroup {
        icon: r.string()?,
        icon_linked: r.string()?,
        on_button: r.string()?,
        off_button: r.string()?,
        menus: r.structs("menu", read_menu)?,
    })
}
