//! Reads `bin/costume.bin` out of a Homecoming `assets/live` folder and prints the checks the
//! costume reader is held to: counts per level, the distinct model paths it found against a raw
//! scan of the file's string table, and one menu's parts in file order.
//!
//!   cargo run -q --release -p coh_costume --example costume_tree -- <assets/live folder> [Body/Region/Category | --dump-parts]

use std::collections::BTreeSet;
use std::path::Path;

use coh_costume::{parse_costumes, Menu};
use coh_pigg::{extract_entry, parse_index};

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let mut args = std::env::args().skip(1);
    let folder = args
        .next()
        .ok_or("usage: costume_tree <assets/live folder> [Body/Region/Category]")?;
    let show = args.next().unwrap_or_else(|| "Male/Head/Standard".into());
    let dump = show == "--dump-parts";
    let bytes = extract(&Path::new(&folder).join("bin.pigg"), "bin/costume.bin")?;
    let bodies = parse_costumes(&bytes)?;

    let mut menus = Vec::new();
    for body in &bodies {
        for origin in &body.origins {
            for region in &origin.regions {
                for category in &region.categories {
                    for menu in &category.menus {
                        collect(menu, &mut menus);
                    }
                }
            }
        }
    }
    let parts: Vec<_> = menus.iter().flat_map(|menu| &menu.parts).collect();
    if dump {
        for part in &parts {
            let fields = [
                &part.display_name,
                &part.model,
                &part.texture_1,
                &part.texture_2,
            ];
            println!("{}\t{}", fields.map(String::as_str).join("\t"), part.fx);
        }
        return Ok(());
    }
    let is_path = |model: &&str| model.to_ascii_lowercase().contains(".geo/");
    let from_parts: BTreeSet<&str> = parts
        .iter()
        .map(|part| part.model.as_str())
        .filter(is_path)
        .collect();
    let from_offsets: BTreeSet<&str> = bodies
        .iter()
        .flat_map(|body| &body.origins)
        .flat_map(|origin| &origin.model_offsets)
        .map(|offset| offset.model.as_str())
        .filter(is_path)
        .collect();
    let read: BTreeSet<&str> = from_parts.union(&from_offsets).copied().collect();
    let scanned = raw_model_paths(&bytes);
    let names: Vec<&str> = bodies.iter().map(|body| body.name.as_str()).collect();
    println!("body types: {} {names:?}", bodies.len());
    println!("menus (with linked ones): {}", menus.len());
    println!("parts: {}", parts.len());
    println!(
        "distinct model paths: parts {}, model offsets {}, together {}; raw scan {}",
        from_parts.len(),
        from_offsets.len(),
        read.len(),
        scanned.len()
    );
    let unread: Vec<_> = scanned
        .iter()
        .filter(|path| !read.contains(path.as_str()))
        .collect();
    let unscanned: Vec<_> = read
        .iter()
        .filter(|path| !scanned.contains(**path))
        .collect();
    println!("in the raw scan, not read: {unread:?}");
    println!("read, not in the raw scan: {unscanned:?}");

    let wanted: Vec<&str> = show.split('/').collect();
    for body in bodies.iter().filter(|body| body.name == wanted[0]) {
        for origin in &body.origins {
            for region in origin
                .regions
                .iter()
                .filter(|region| region.name == wanted[1])
            {
                for category in region.categories.iter().filter(|c| c.name == wanted[2]) {
                    println!("\n{show} (origin {}):", origin.name);
                    for menu in &category.menus {
                        println!("  menu {} on {}", menu.display_name, menu.body_part);
                        for part in &menu.parts {
                            println!(
                                "    {}  {}  {}  {}",
                                part.display_name, part.model, part.texture_1, part.texture_2
                            );
                        }
                    }
                }
            }
        }
    }
    Ok(())
}

fn collect<'a>(menu: &'a Menu, out: &mut Vec<&'a Menu>) {
    out.push(menu);
    for group in &menu.linked_groups {
        for inner in &group.menus {
            collect(inner, out);
        }
    }
}

/// Every `<file>.geo/<mesh>` string in the file's string table, read without the reader.
fn raw_model_paths(bytes: &[u8]) -> BTreeSet<String> {
    let format_len = usize::from(u16::from_le_bytes([bytes[12], bytes[13]]));
    let at = 14 + format_len;
    let size = u32::from_le_bytes([bytes[at], bytes[at + 1], bytes[at + 2], bytes[at + 3]]);
    bytes[at + 4..at + 4 + size as usize]
        .split(|byte| *byte == 0)
        .map(|text| String::from_utf8_lossy(text).into_owned())
        .filter(|text| text.to_ascii_lowercase().contains(".geo/"))
        .collect()
}

fn extract(bundle: &Path, path: &str) -> Result<Vec<u8>, Box<dyn std::error::Error>> {
    let bytes = std::fs::read(bundle)?;
    let entries = parse_index(&bytes)?;
    let entry = entries
        .iter()
        .find(|entry| entry.path.eq_ignore_ascii_case(path))
        .ok_or_else(|| format!("{path} not in {}", bundle.display()))?;
    let range = entry.stored_range();
    Ok(extract_entry(
        entry,
        &bytes[range.start as usize..range.end as usize],
    )?)
}
