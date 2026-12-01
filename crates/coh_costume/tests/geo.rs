//! The .geo reader against small files built here; `tools/geo-parity.py` covers a real install.

use std::io::Write;

use coh_costume::{parse_geo, GeoError, TextureRun};
use flate2::{write::ZlibEncoder, Compression};

/// The game's delta coding, written the other way round: 2-bit codes, a scale byte, then the
/// 0/1/2/4-byte steps. Floats are multiples of 1/2^scale_log2, or (code 3) raw floats.
fn encode(steps: &[Step], scale_log2: u8) -> Vec<u8> {
    let mut codes = vec![0u8; (2 * steps.len()).div_ceil(8)];
    let mut tail = vec![scale_log2];
    for (index, step) in steps.iter().enumerate() {
        let code = match *step {
            Step::Int(0) => 0,
            Step::Int(int) if (-0x7f..=0x80).contains(&int) => {
                tail.push((int + 0x7f) as u8);
                1
            }
            Step::Int(int) => {
                tail.extend_from_slice(&((int + 0x7fff) as u16).to_le_bytes());
                2
            }
            Step::Raw(value) => {
                tail.extend_from_slice(&value.to_le_bytes());
                3
            }
        };
        codes[index / 4] |= code << ((index % 4) * 2);
    }
    codes.extend(tail);
    codes
}

#[derive(Clone, Copy)]
enum Step {
    Int(i32),
    Raw(f32),
}

fn zlib(bytes: &[u8]) -> Vec<u8> {
    let mut encoder = ZlibEncoder::new(Vec::new(), Compression::default());
    encoder.write_all(bytes).expect("in memory");
    encoder.finish().expect("in memory")
}

fn words(values: &[u32]) -> Vec<u8> {
    values.iter().flat_map(|v| v.to_le_bytes()).collect()
}

struct Arrays {
    tris: Vec<u8>,
    verts: Vec<u8>,
    norms: Vec<u8>,
    sts: Vec<u8>,
}

/// Two triangles over four points. Positions use all four step sizes, including a raw float.
fn arrays() -> Arrays {
    // Triangles (0,1,2) and (2,1,3): each index is stored as (value - previous - 1).
    let tris = encode(&[-1, 0, 1, 1, -1, 0].map(Step::Int), 0);
    // Scale 2^10: x steps 0, 5, 300 (two bytes), then a raw 2.5; y and z small.
    let verts = encode(
        &[
            Step::Int(0),
            Step::Int(0),
            Step::Int(0),
            Step::Int(5),
            Step::Int(1024),
            Step::Int(0),
            Step::Int(300),
            Step::Int(-3),
            Step::Int(0),
            Step::Raw(2.5),
            Step::Int(0),
            Step::Int(512),
        ],
        10,
    );
    let norms = encode(&[0, 0, 256, 0, 0, 0, 0, 0, 0, 0, 0, 0].map(Step::Int), 8);
    let sts = encode(&[0, 0, 4096, 0, 0, 4096, -4096, 0].map(Step::Int), 12);
    Arrays {
        tris,
        verts,
        norms,
        sts,
    }
}

/// The header blocks every version shares, ending with the model header.
fn header_blocks(mesh_count: u32, lod_block: bool) -> (Vec<u8>, usize) {
    let textures = ["white.tga", "Face_V_Ninja_Oni"];
    let mut names = Vec::new();
    let mut offsets = Vec::new();
    for texture in textures {
        offsets.push(names.len() as u32);
        names.extend_from_slice(texture.as_bytes());
        names.push(0);
    }
    let mut texture_block = words(&[textures.len() as u32]);
    texture_block.extend(words(&offsets));
    texture_block.extend(names);
    let mesh_names = b"GEO_Head_V_Ninja_Oni__dblsided\0".to_vec();
    let runs: Vec<u8> = [1u16, 2].iter().flat_map(|v| v.to_le_bytes()).collect();
    let mut sizes = vec![
        texture_block.len() as u32,
        mesh_names.len() as u32,
        runs.len() as u32,
    ];
    if lod_block {
        sizes.push(0);
    }
    let mut out = Vec::new();
    out.extend(words(&sizes));
    out.extend(texture_block);
    out.extend(mesh_names);
    out.extend(runs);
    let mut model_header = b"V_MALE_HEAD".to_vec();
    model_header.resize(124, 0);
    model_header.extend(words(&[0, 0, 0, mesh_count]));
    let at = out.len();
    out.extend(model_header);
    (out, at)
}

/// Packed data: triangles zipped, the rest stored, to cover both.
fn packed(a: &Arrays) -> (Vec<u8>, [[u32; 3]; 4]) {
    let zipped_tris = zlib(&a.tris);
    let mut data = Vec::new();
    let mut packs = [[0u32; 3]; 4];
    for (index, (stored, len, zipped)) in [
        (&zipped_tris, a.tris.len(), zipped_tris.len()),
        (&a.verts, a.verts.len(), 0),
        (&a.norms, a.norms.len(), 0),
        (&a.sts, a.sts.len(), 0),
    ]
    .into_iter()
    .enumerate()
    {
        packs[index] = [zipped as u32, len as u32, data.len() as u32];
        data.extend_from_slice(stored);
    }
    (data, packs)
}

fn v8_file() -> Vec<u8> {
    let a = arrays();
    let (data, packs) = packed(&a);
    let (blocks, _) = header_blocks(1, false);
    let mut mesh = Vec::new();
    mesh.extend(1.5f32.to_le_bytes()); // radius
    mesh.extend(words(&[1, 0, 4, 2, 0, 0])); // runs, bone info, verts, tris, quads, runs at
    mesh.extend([0u8; 32]); // grid
    mesh.extend(words(&[0, 0])); // name at, alt pivots
    mesh.extend(
        [1f32, 1.0, 1.0, -1.0, -1.0, -1.0, 1.0, 1.0, 1.0]
            .iter()
            .flat_map(|v| v.to_le_bytes()),
    );
    for pack in packs {
        mesh.extend(words(&pack));
    }
    mesh.extend([0u8; 12 * 6]); // second uvs, weights, matidxs, grid, reductions, quads
    mesh.extend([10f32, 20.0, 30.0].iter().flat_map(|v| v.to_le_bytes()));
    mesh.extend((-2i16).to_le_bytes());
    let mut header = words(&[data.len() as u32]);
    header.extend(blocks);
    header.extend(words(&[mesh.len() as u32 + 4]));
    header.extend(mesh);
    let zipped = zlib(&header);
    let mut file = words(&[zipped.len() as u32 + 12, 0, 8, header.len() as u32]);
    file.extend(zipped);
    file.extend(data);
    file
}

#[test]
fn reads_a_version_8_mesh() {
    let geo = parse_geo(&v8_file()).expect("reads");
    assert_eq!(geo.version, 8);
    assert_eq!(geo.name, "V_MALE_HEAD");
    assert_eq!(geo.texture_names, ["white.tga", "Face_V_Ninja_Oni"]);
    let mesh = &geo.meshes[0];
    assert_eq!(mesh.name, "GEO_Head_V_Ninja_Oni__dblsided");
    assert_eq!(mesh.triangles, [[0, 1, 2], [2, 1, 3]]);
    let x = 5.0 / 1024.0;
    assert_eq!(
        mesh.positions,
        [
            [0.0, 0.0, 0.0],
            [x, 1.0, 0.0],
            [x + 300.0 / 1024.0, 1.0 - 3.0 / 1024.0, 0.0],
            [x + 300.0 / 1024.0 + 2.5, 1.0 - 3.0 / 1024.0, 0.5],
        ]
    );
    assert_eq!(mesh.normals[0], [0.0, 0.0, 1.0]);
    assert_eq!(mesh.uvs, [[0.0, 0.0], [1.0, 0.0], [1.0, 1.0], [0.0, 1.0]]);
    assert!(mesh.uvs_second.is_empty());
    assert_eq!(
        mesh.texture_runs,
        [TextureRun {
            texture: 1,
            triangles: 2
        }]
    );
    assert_eq!(mesh.lod_distances, Some([10.0, 20.0, 30.0]));
    assert_eq!(mesh.bone_id, -2);
}

#[test]
fn reads_a_version_2_mesh() {
    let a = arrays();
    let (data, packs) = packed(&a);
    let (blocks, _) = header_blocks(1, true);
    let mut mesh = words(&[0]); // flags
    mesh.extend(1.5f32.to_le_bytes());
    mesh.extend(words(&[0, 1])); // vbo, texture runs
    mesh.extend(7i16.to_le_bytes());
    mesh.extend([0u8; 2]);
    mesh.extend(words(&[0, 0, 4, 2, 0])); // bone info, trick, verts, tris, runs at
    mesh.extend([0u8; 32]);
    mesh.extend(words(&[0, 0, 0, 0, 0])); // ctris, tags, name at, alt pivots, extra
    mesh.extend([0u8; 36]); // scale, min, max
    mesh.extend(words(&[0])); // gld
    for pack in packs {
        mesh.extend(words(&pack));
    }
    mesh.extend([0u8; 36]); // weights, matidxs, grid
    let mut header = words(&[data.len() as u32]);
    header.extend(blocks);
    header.extend(mesh);
    let zipped = zlib(&header);
    let mut file = words(&[zipped.len() as u32 + 12, 0, 2, header.len() as u32]);
    file.extend(zipped);
    file.extend(data);
    let geo = parse_geo(&file).expect("reads");
    let mesh = &geo.meshes[0];
    assert_eq!(mesh.bone_id, 7);
    assert_eq!(mesh.lod_distances, None);
    assert_eq!(mesh.triangles, [[0, 1, 2], [2, 1, 3]]);
    assert_eq!(mesh.uvs[3], [0.0, 1.0]);
}

#[test]
fn an_unknown_version_is_refused() {
    let mut file = v8_file();
    file[8] = 6;
    assert_eq!(parse_geo(&file), Err(GeoError::UnknownVersion(6)));
}

#[test]
fn a_truncated_file_is_refused() {
    let file = v8_file();
    assert!(matches!(
        parse_geo(&file[..file.len() - 3]),
        Err(GeoError::Overrun { .. })
    ));
}
