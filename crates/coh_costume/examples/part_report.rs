//! Resolves every costume part in a Homecoming install to its files and reports what did not
//! resolve, by reason. Parts are tried with a `Tight` chest; a collar, brooch or cape that only
//! resolves with another chest is counted as such.
//!
//!   cargo run -q --release -p coh_costume --example part_report -- <Homecoming/assets> [--list]
//!
//! `--list` prints every distinct failure (body, body part, name, reason, parts affected);
//! `--effect <name>` prints how one effect texture (`X_Eyes_Sweetheart_01`) resolves.

use std::collections::BTreeMap;
use std::path::Path;

use coh_costume::{
    geo_mesh_names, parse_body_parts, parse_chest_links, parse_costumes, parse_tricks,
    resolve_part, AssetIndex, Menu, Naming, Part, ResolvedTexture, Unresolved,
};
use coh_pigg::{extract_entry, parse_index};

const LAYERS: [&str; 2] = ["live", "issue24"];

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let mut args = std::env::args().skip(1);
    let assets_dir = args
        .next()
        .ok_or("usage: part_report <Homecoming/assets> [--list | --effect <name>]")?;
    let flag = args.next();
    let list = flag.as_deref() == Some("--list");
    let effect = match flag.as_deref() {
        Some("--effect") => Some(args.next().ok_or("--effect needs a name")?),
        _ => None,
    };

    let mut assets = AssetIndex::default();
    let mut bins: BTreeMap<String, Vec<u8>> = BTreeMap::new();
    let mut geo_files = 0;
    for layer in LAYERS {
        let folder = Path::new(&assets_dir).join(layer);
        let mut bundles: Vec<_> = std::fs::read_dir(&folder)?
            .map(|item| item.map(|item| item.path()))
            .collect::<Result<_, _>>()?;
        bundles.retain(|path| path.extension().is_some_and(|ext| ext == "pigg"));
        bundles.sort();
        for bundle in bundles {
            let bytes = std::fs::read(&bundle)?;
            for entry in parse_index(&bytes)? {
                let lower = entry.path.to_ascii_lowercase();
                let range = entry.stored_range();
                let stored = &bytes[range.start as usize..range.end as usize];
                if lower.starts_with("player_library/") && lower.ends_with(".geo") {
                    let file = extract_entry(&entry, stored)?;
                    assets.add_geo(&entry.path, geo_mesh_names(&file)?);
                    geo_files += 1;
                } else if lower.ends_with(".texture") {
                    assets.add_texture(&entry.path);
                } else if matches!(
                    lower.as_str(),
                    "bin/costume.bin"
                        | "bin/bodyparts.bin"
                        | "bin/chestgeolink.bin"
                        | "bin/tricks.bin"
                ) && !bins.contains_key(&lower)
                {
                    bins.insert(lower, extract_entry(&entry, stored)?);
                }
            }
        }
    }
    let bin = |name: &str| bins.get(name).ok_or(format!("{name} in neither layer"));
    let naming = Naming::new(
        parse_body_parts(bin("bin/bodyparts.bin")?)?,
        parse_chest_links(bin("bin/chestgeolink.bin")?)?,
    );
    assets.add_tricks(parse_tricks(bin("bin/tricks.bin")?)?);
    if let Some(name) = effect {
        let probe = Part {
            texture_1: name.clone(),
            ..Part::default()
        };
        let resolved = resolve_part(&probe, "Male", "Head", "Tight", &naming, &assets);
        println!("{name}: {resolved:#?}");
        return Ok(());
    }
    let chests: Vec<String> = naming.chest_categories().map(str::to_owned).collect();
    let bodies = parse_costumes(bin("bin/costume.bin")?)?;

    let mut outcome: BTreeMap<String, usize> = BTreeMap::new();
    let mut textures: BTreeMap<&str, usize> = BTreeMap::new();
    let mut failures: BTreeMap<(String, String, String), usize> = BTreeMap::new();
    let mut parts = 0;
    for body in &bodies {
        for origin in &body.origins {
            for region in &origin.regions {
                for category in &region.categories {
                    for menu in category.menus.iter().flat_map(with_linked) {
                        for part in &menu.parts {
                            parts += 1;
                            let resolve = |chest: &str| {
                                resolve_part(
                                    part,
                                    &body.name,
                                    &menu.body_part,
                                    chest,
                                    &naming,
                                    &assets,
                                )
                            };
                            let result = resolve("Tight");
                            let key = match &result {
                                Ok(resolved) => {
                                    for texture in [&resolved.texture_1, &resolved.texture_2] {
                                        *textures.entry(texture_kind(texture)).or_default() += 1;
                                    }
                                    "resolved".to_owned()
                                }
                                Err(error) => match chests.iter().find(|c| resolve(c).is_ok()) {
                                    Some(chest) => format!("resolved with a {chest} chest"),
                                    None => {
                                        let (reason, name) = describe(error);
                                        *failures
                                            .entry((
                                                format!("{} {}", body.name, menu.body_part),
                                                name,
                                                reason.to_owned(),
                                            ))
                                            .or_default() += 1;
                                        format!("FAILED: {reason}")
                                    }
                                },
                            };
                            let group = if key.starts_with("resolved with") {
                                "resolved with a non-Tight chest".to_owned()
                            } else {
                                key
                            };
                            *outcome.entry(group).or_default() += 1;
                        }
                    }
                }
            }
        }
    }
    println!("model files indexed: {geo_files} (both layers)");
    println!("parts: {parts}");
    for (key, count) in &outcome {
        println!("  {key}: {count}");
    }
    println!("textures of resolved parts:");
    for (key, count) in &textures {
        println!("  {key}: {count}");
    }
    println!("distinct failures: {}", failures.len());
    if list {
        for ((who, name, reason), count) in &failures {
            println!("  {who}\t{name}\t{reason}\t{count}");
        }
    }
    Ok(())
}

fn with_linked(menu: &Menu) -> Vec<&Menu> {
    let mut out = vec![menu];
    for group in &menu.linked_groups {
        for inner in &group.menus {
            out.extend(with_linked(inner));
        }
    }
    out
}

fn texture_kind(texture: &ResolvedTexture) -> &'static str {
    match texture {
        ResolvedTexture::None => "none",
        ResolvedTexture::Pattern => "pattern (Mask)",
        ResolvedTexture::File(_) => "file",
        ResolvedTexture::Effect(_) => "effect (tricks.bin)",
    }
}

fn describe(error: &Unresolved) -> (&'static str, String) {
    match error {
        Unresolved::UnknownBodyPart(name) => ("body part not in bodyparts.bin", name.clone()),
        Unresolved::UnknownBodyType(name) => ("body type has no file naming", name.clone()),
        Unresolved::FileMissing(file) => ("model file in neither layer", file.clone()),
        Unresolved::MeshMissing { file, meshes } => (
            "mesh not in its file",
            format!("{file}: {}", meshes.join(" | ")),
        ),
        Unresolved::EffectMissing(name) => ("effect name not in tricks.bin", name.clone()),
        Unresolved::EffectTextureMissing { effect, texture } => (
            "effect names a texture no file holds",
            format!("{effect}: {texture}"),
        ),
        Unresolved::TextureMissing(name) => {
            ("no texture file by any form of the name", name.clone())
        }
    }
}
