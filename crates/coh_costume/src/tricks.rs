//! `bin/tricks.bin`: named texture recipes ("tricks"). A part whose texture is `X_…` (and a
//! few others, such as `Widow_Shader_Emblem`) is drawn from a recipe's texture slots rather
//! than one file.
//!
//! Every texture trick is the same 700 bytes. No reference parser exists here: the layout was
//! read off Homecoming's file. Words 20–107 are eleven 8-word texture slots, a name then seven
//! words of scale and scroll. Each slot is named by what its textures are, counted over all
//! 16,506 tricks: diffuse; white/grey and chrome maps; `_DC` and mask maps (the two-colour
//! split); glows; normal maps; masks; then a second diffuse, chrome, `_DC`/mask and normal
//! slot; and last a slot holding chrome and specular maps. The first ten match the layer names
//! CoH-Blender-Tools reads out of Ouroboros's `bindump` (`Base1`, `Multiply1`, `DualColor1`,
//! `AddGlow1`, `BumpMap1`, `Mask`, `Base2`, `Multiply2`, `DualColor2`, `BumpMap2`); the
//! eleventh has no name to match, so it keeps a neutral one.

use crate::parse7::{Parse7, Parse7Error, Record};

/// A trick's texture slots, `none` already turned into `None`. A name may end in `.tga`.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct TrickSlots<T> {
    pub base: Option<T>,
    pub multiply: Option<T>,
    /// The two-colour split (`_DC` and mask maps).
    pub dual_color: Option<T>,
    pub add_glow: Option<T>,
    pub bump_map: Option<T>,
    /// Blends the first layer (the five above) with the second (the four below).
    pub mask: Option<T>,
    pub base_2: Option<T>,
    pub multiply_2: Option<T>,
    pub dual_color_2: Option<T>,
    pub bump_map_2: Option<T>,
    /// Chrome and specular maps in every trick that fills it.
    pub last_slot: Option<T>,
}

impl<T> TrickSlots<T> {
    /// Every slot in file order.
    pub fn each(&self) -> [&Option<T>; 11] {
        [
            &self.base,
            &self.multiply,
            &self.dual_color,
            &self.add_glow,
            &self.bump_map,
            &self.mask,
            &self.base_2,
            &self.multiply_2,
            &self.dual_color_2,
            &self.bump_map_2,
            &self.last_slot,
        ]
    }

    /// The same slots with each filled one mapped through `f`, stopping at its first error.
    pub fn try_map<U, E>(&self, mut f: impl FnMut(&T) -> Result<U, E>) -> Result<TrickSlots<U>, E> {
        let mut g = |slot: &Option<T>| slot.as_ref().map(&mut f).transpose();
        Ok(TrickSlots {
            base: g(&self.base)?,
            multiply: g(&self.multiply)?,
            dual_color: g(&self.dual_color)?,
            add_glow: g(&self.add_glow)?,
            bump_map: g(&self.bump_map)?,
            mask: g(&self.mask)?,
            base_2: g(&self.base_2)?,
            multiply_2: g(&self.multiply_2)?,
            dual_color_2: g(&self.dual_color_2)?,
            bump_map_2: g(&self.bump_map_2)?,
            last_slot: g(&self.last_slot)?,
        })
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Trick {
    /// `X_Eyes_Sweetheart_01`.
    pub name: String,
    pub source_file: String,
    pub slots: TrickSlots<String>,
}

pub fn parse_tricks(bytes: &[u8]) -> Result<Vec<Trick>, Parse7Error> {
    let file = Parse7::open(bytes)?;
    let mut root = file.root("tricks.bin");
    let tricks = root.structs("trick", read_trick)?;
    // Tricks for whole models (`AnniversaryCapsule`): not needed to draw a costume part.
    root.skip_structs("model trick")?;
    root.finish()?;
    Ok(tricks)
}

fn read_trick(r: &mut Record) -> Result<Trick, Parse7Error> {
    let name = r.string()?;
    let source_file = r.string()?;
    // A timestamp-like word, then the name again (in every record).
    r.int()?;
    r.string()?;
    // Flags, a material kind (`METAL`, `wood`), scales, a blend texture, a top-level bump map
    // that repeats `BumpMap1`, and more: not needed to draw a part.
    skip(r, 16)?;
    let mut slot = || -> Result<Option<String>, Parse7Error> {
        let name = r.string()?;
        skip(r, 7)?;
        Ok(texture(&name))
    };
    let slots = TrickSlots {
        base: slot()?,
        multiply: slot()?,
        dual_color: slot()?,
        add_glow: slot()?,
        bump_map: slot()?,
        mask: slot()?,
        base_2: slot()?,
        multiply_2: slot()?,
        dual_color_2: slot()?,
        bump_map_2: slot()?,
        last_slot: slot()?,
    };
    // Colours, scroll rates and shader settings after the slots.
    skip(r, 175 - 108)?;
    Ok(Trick {
        name,
        source_file,
        slots,
    })
}

fn texture(name: &str) -> Option<String> {
    match name {
        "" => None,
        name if name.eq_ignore_ascii_case("none") => None,
        name => Some(name.to_owned()),
    }
}

fn skip(r: &mut Record, words: usize) -> Result<(), Parse7Error> {
    for _ in 0..words {
        r.int()?;
    }
    Ok(())
}
