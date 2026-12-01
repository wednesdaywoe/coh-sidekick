//! One line per mesh of every `player_library/*.geo` in a folder of `.pigg` bundles:
//! `bundle path index name verts tris` then sha256 of positions, normals, texture coordinates,
//! second texture coordinates and triangles (little-endian f32 / u32), then the texture runs.
//! A file that fails prints one `ERROR` line. `tools/geo-parity.py` diffs this against
//! CoH-Blender-Tools' Python reader.
//!
//!   cargo run -q --release -p coh_costume --example geo_hashes -- <folder>

use std::io::Write;
use std::path::Path;

use coh_costume::parse_geo;
use coh_pigg::{extract_entry, parse_index};
use sha2::{Digest, Sha256};

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let folder = std::env::args()
        .nth(1)
        .ok_or("usage: geo_hashes <folder of .pigg bundles>")?;
    let mut bundles: Vec<_> = std::fs::read_dir(&folder)?
        .map(|item| item.map(|item| item.path()))
        .collect::<Result<_, _>>()?;
    bundles.retain(|path| path.extension().is_some_and(|ext| ext == "pigg"));
    bundles.sort();
    let mut out = std::io::BufWriter::new(std::io::stdout().lock());
    for bundle in &bundles {
        hash_bundle(bundle, &mut out)?;
    }
    Ok(())
}

fn hash_bundle(path: &Path, out: &mut impl Write) -> Result<(), Box<dyn std::error::Error>> {
    let bytes = std::fs::read(path)?;
    let name = path.file_name().unwrap_or_default().to_string_lossy();
    for entry in parse_index(&bytes)? {
        let lower = entry.path.to_ascii_lowercase();
        if !(lower.starts_with("player_library/") && lower.ends_with(".geo")) {
            continue;
        }
        let range = entry.stored_range();
        let file = extract_entry(&entry, &bytes[range.start as usize..range.end as usize])?;
        let geo = match parse_geo(&file) {
            Ok(geo) => geo,
            Err(error) => {
                writeln!(out, "{name}\t{}\tERROR\t{error}", entry.path)?;
                continue;
            }
        };
        for (index, mesh) in geo.meshes.iter().enumerate() {
            let floats = |values: &mut dyn Iterator<Item = f32>| {
                digest(values.flat_map(f32::to_le_bytes).collect())
            };
            let runs: Vec<String> = mesh
                .texture_runs
                .iter()
                .map(|run| {
                    format!(
                        "{}:{}",
                        geo.texture_names[usize::from(run.texture)],
                        run.triangles
                    )
                })
                .collect();
            writeln!(
                out,
                "{name}\t{}\t{index}\t{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}",
                entry.path,
                mesh.name,
                mesh.positions.len(),
                mesh.triangles.len(),
                floats(&mut mesh.positions.iter().flatten().copied()),
                floats(&mut mesh.normals.iter().flatten().copied()),
                floats(&mut mesh.uvs.iter().flatten().copied()),
                floats(&mut mesh.uvs_second.iter().flatten().copied()),
                digest(
                    mesh.triangles
                        .iter()
                        .flatten()
                        .flat_map(|i| i.to_le_bytes())
                        .collect()
                ),
                runs.join(","),
            )?;
        }
    }
    Ok(())
}

fn digest(bytes: Vec<u8>) -> String {
    Sha256::digest(&bytes)
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect()
}
