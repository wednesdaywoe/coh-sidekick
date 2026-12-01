//! `.geo` model files: every mesh a file holds, with points, normals, texture coordinates,
//! triangles and which texture covers which run of triangles.
//!
//! Ported from the read side of CoH-Blender-Tools' `io_coh_anim/formats/geo.py` (itself from
//! the game's `anim.c`), which stays the reference: `tools/geo-parity.py` checks every mesh of
//! every body-part model against it. Versions 1–5, 7 and 8 all ship in Homecoming.
//!
//! ```text
//! v2+: [u4 zipped header len + 12][u4 0][u4 version][u4 header len][zlib header][packed data]
//! v1:  [u4 zipped header len + 4][u4 header len][zlib header][4 bytes][packed data]
//! header: [u4 data size][u4 texture names][u4 mesh names][u4 texture runs]([u4 lod info] v2–6)
//!         [the four blocks][model header: 124-byte name, u4, f4 length, u4, u4 mesh count][meshes]
//! ```
//!
//! Each mesh points into the packed data for its arrays, each zlib'd or stored, and each
//! delta-coded (see [`deltas`]). Bone weights are not read: nothing here poses a mesh yet.

use std::io::Read;

use flate2::read::ZlibDecoder;

#[derive(Debug, thiserror::Error, PartialEq, Eq)]
pub enum GeoError {
    #[error("{what}: ends early, at byte {at}")]
    Overrun { what: &'static str, at: usize },
    #[error("version {0} is not one this reader knows (1–5, 7, 8)")]
    UnknownVersion(u32),
    #[error("{what}: zlib failed: {reason}")]
    Inflate { what: &'static str, reason: String },
    #[error("{what}: inflated to {got} bytes, expected {expected}")]
    WrongSize {
        what: &'static str,
        got: usize,
        expected: usize,
    },
    #[error("mesh name at {0} is not the start of a name")]
    BadName(u32),
    #[error("mesh {mesh}: texture {index} of a {count}-name table")]
    TextureOutOfRange {
        mesh: String,
        index: u16,
        count: usize,
    },
    #[error("the header holds {left} bytes after its last mesh")]
    LeftOver { left: usize },
}

type Result<T> = std::result::Result<T, GeoError>;

#[derive(Debug, Clone, PartialEq)]
pub struct GeoFile {
    pub version: u32,
    /// The model header's name, e.g. `V_MALE_HEAD`.
    pub name: String,
    pub texture_names: Vec<String>,
    pub meshes: Vec<Mesh>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Mesh {
    /// e.g. `GEO_Head_V_Ninja_Oni`, or a suffixed `GEO_Neck_Sweetheart_01__dblsided`.
    pub name: String,
    pub radius: f32,
    pub min: [f32; 3],
    pub max: [f32; 3],
    /// The skeleton bone the mesh belongs to; -2 for a mesh that is not a bone.
    pub bone_id: i16,
    /// Distances at which lower-detail meshes take over (v7+).
    pub lod_distances: Option<[f32; 3]>,
    /// Consecutive triangles sharing a texture, in triangle order.
    pub texture_runs: Vec<TextureRun>,
    pub positions: Vec<[f32; 3]>,
    pub normals: Vec<[f32; 3]>,
    pub uvs: Vec<[f32; 2]>,
    pub uvs_second: Vec<[f32; 2]>,
    pub triangles: Vec<[u32; 3]>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct TextureRun {
    /// Index into [`GeoFile::texture_names`].
    pub texture: u16,
    pub triangles: u16,
}

/// Where one array sits in the packed data: zipped length (0 = stored), real length, offset.
#[derive(Debug, Clone, Copy, Default)]
struct Pack {
    zipped: u32,
    len: u32,
    at: u32,
}

pub fn parse_geo(bytes: &[u8]) -> Result<GeoFile> {
    let header = read_header(bytes)?;
    let packed = Reader::new(bytes, "packed data")
        .slice(header.packed_at..header.packed_at.saturating_add(header.data_size))?;
    let ctx = Context {
        names: &header.names,
        runs: &header.runs,
        texture_count: header.texture_names.len(),
        packed,
    };
    let meshes = header
        .meshes
        .into_iter()
        .map(|fields| unpack(fields, &ctx))
        .collect::<Result<Vec<_>>>()?;
    Ok(GeoFile {
        version: header.version,
        name: header.name,
        texture_names: header.texture_names,
        meshes,
    })
}

/// Just the names of a file's meshes, from its header alone: enough to know whether a part's
/// mesh exists without decoding any geometry. Needs only the file's first
/// [`geo_header_len`] bytes.
pub fn geo_mesh_names(bytes: &[u8]) -> Result<Vec<String>> {
    let header = read_header(bytes)?;
    header
        .meshes
        .iter()
        .map(|fields| mesh_name(&header.names, fields.name_at))
        .collect()
}

/// How many bytes from the start of a `.geo` file hold its header, read from its first 16.
pub fn geo_header_len(first_16: &[u8]) -> Result<usize> {
    let file = Reader::new(first_16, "file header");
    Ok(if file.u32_at(4)? == 0 {
        16 + (file.u32_at(0)? as usize).saturating_sub(12)
    } else {
        8 + (file.u32_at(0)? as usize).saturating_sub(4)
    })
}

/// Everything before the packed data, with each mesh's fields read but its arrays not unpacked.
struct Header {
    version: u32,
    name: String,
    texture_names: Vec<String>,
    names: Vec<u8>,
    runs: Vec<u8>,
    meshes: Vec<Fields>,
    packed_at: usize,
    data_size: usize,
}

fn read_header(bytes: &[u8]) -> Result<Header> {
    let file = Reader::new(bytes, "file header");
    let (version, header_len, zipped, packed_at) = if file.u32_at(4)? == 0 {
        let zipped = (file.u32_at(0)? as usize).saturating_sub(12);
        (
            file.u32_at(8)?,
            file.u32_at(12)? as usize,
            16..16 + zipped,
            16 + zipped,
        )
    } else {
        let declared = file.u32_at(0)? as usize;
        (
            1,
            file.u32_at(4)? as usize,
            8..8 + declared.saturating_sub(4),
            8 + declared,
        )
    };
    if !matches!(version, 1..=5 | 7 | 8) {
        return Err(GeoError::UnknownVersion(version));
    }
    let header = inflate(file.slice(zipped)?, header_len, "header")?;
    let mut h = Reader::new(&header, "header");
    let data_size = h.u32()? as usize;
    let texture_block = h.u32()? as usize;
    let name_block = h.u32()? as usize;
    let run_block = h.u32()? as usize;
    let lod_block = if (2..=6).contains(&version) {
        h.u32()? as usize
    } else {
        0
    };
    let texture_names = name_table(h.take(texture_block)?)?;
    let names = h.take(name_block)?.to_vec();
    let runs = h.take(run_block)?.to_vec();
    h.take(lod_block)?;
    let model_name = h.take(124)?;
    h.take(4)?;
    h.f32()?;
    h.take(4)?;
    let mesh_count = h.u32()?;
    let meshes = (0..mesh_count)
        .map(|_| {
            if version < 3 {
                read_mesh_v2(&mut h)
            } else {
                let start = h.at;
                let size = h.u32()? as usize;
                let fields = read_mesh_v3(&mut h, version)?;
                h.at = start + size;
                Ok(fields)
            }
        })
        .collect::<Result<Vec<_>>>()?;
    // Three base-game v3 files (V_Plant_Monster_Arms, _Body, _Head) end their header with one
    // zeroed word per mesh, likely the mesh pointer table written out empty. Only that exact
    // shape is let through.
    let rest = header.get(h.at..).unwrap_or_default();
    let pointer_table = rest.len() == 4 * meshes.len() && rest.iter().all(|byte| *byte == 0);
    if !rest.is_empty() && !pointer_table {
        return Err(GeoError::LeftOver { left: rest.len() });
    }
    Ok(Header {
        version,
        name: c_string(model_name),
        texture_names,
        names,
        runs,
        meshes,
        packed_at,
        data_size,
    })
}

struct Context<'a> {
    names: &'a [u8],
    runs: &'a [u8],
    texture_count: usize,
    packed: &'a [u8],
}

/// The fields every version shares, gathered before the arrays are unpacked.
struct Fields {
    radius: f32,
    texture_count: u32,
    vert_count: u32,
    tri_count: u32,
    runs_at: u32,
    name_at: u32,
    min: [f32; 3],
    max: [f32; 3],
    bone_id: i16,
    lod_distances: Option<[f32; 3]>,
    tris: Pack,
    verts: Pack,
    norms: Pack,
    sts: Pack,
    sts_second: Pack,
}

fn read_mesh_v2(h: &mut Reader) -> Result<Fields> {
    h.u32()?; // flags
    let radius = h.f32()?;
    h.u32()?; // vbo
    let texture_count = h.u32()?;
    let bone_id = h.i16()?;
    h.take(2)?; // blend mode, load state
    h.u32()?; // bone info
    h.u32()?; // trick
    let vert_count = h.u32()?;
    let tri_count = h.u32()?;
    let runs_at = h.u32()?;
    h.take(32)?; // collision grid
    h.take(8)?; // ctris, tags
    let name_at = h.u32()?;
    h.take(8)?; // alt pivots, extra
    h.vec3()?; // scale
    let min = h.vec3()?;
    let max = h.vec3()?;
    h.u32()?; // gld
    let [tris, verts, norms, sts] = [h.pack()?, h.pack()?, h.pack()?, h.pack()?];
    h.take(3 * 12)?; // weights, matidxs, grid
    let fields = Fields {
        radius,
        texture_count,
        vert_count,
        tri_count,
        runs_at,
        name_at,
        min,
        max,
        bone_id,
        lod_distances: None,
        tris,
        verts,
        norms,
        sts,
        sts_second: Pack::default(),
    };
    Ok(fields)
}

fn read_mesh_v3(h: &mut Reader, version: u32) -> Result<Fields> {
    let radius = h.f32()?;
    let texture_count = h.u32()?;
    h.u32()?; // bone info
    let vert_count = h.u32()?;
    let tri_count = h.u32()?;
    if version >= 8 {
        h.u32()?; // reflection quads
    }
    let runs_at = h.u32()?;
    h.take(32)?; // collision grid
    let name_at = h.u32()?;
    h.u32()?; // alt pivots
    h.vec3()?; // scale
    let min = h.vec3()?;
    let max = h.vec3()?;
    let [tris, verts, norms, sts, sts_second] =
        [h.pack()?, h.pack()?, h.pack()?, h.pack()?, h.pack()?];
    h.take(3 * 12)?; // weights, matidxs, grid
    if version == 4 {
        h.take(2 * 12)?; // light-map transforms
    }
    if version >= 7 {
        h.take(12)?; // reductions
    }
    if version >= 8 {
        h.take(12)?; // reflection quads
    }
    let lod_distances = if version >= 7 { Some(h.vec3()?) } else { None };
    let bone_id = h.i16()?;
    let fields = Fields {
        radius,
        texture_count,
        vert_count,
        tri_count,
        runs_at,
        name_at,
        min,
        max,
        bone_id,
        lod_distances,
        tris,
        verts,
        norms,
        sts,
        sts_second,
    };
    Ok(fields)
}

fn unpack(f: Fields, ctx: &Context) -> Result<Mesh> {
    let name = mesh_name(ctx.names, f.name_at)?;
    let mut runs = Reader::new(ctx.runs, "texture runs");
    runs.at = f.runs_at as usize;
    let texture_runs = (0..f.texture_count)
        .map(|_| {
            let texture = runs.u16()?;
            let triangles = runs.u16()?;
            if usize::from(texture) >= ctx.texture_count {
                return Err(GeoError::TextureOutOfRange {
                    mesh: name.clone(),
                    index: texture,
                    count: ctx.texture_count,
                });
            }
            Ok(TextureRun { texture, triangles })
        })
        .collect::<Result<Vec<_>>>()?;
    let verts = f.vert_count as usize;
    let floats = |pack: Pack, stride: usize, what| -> Result<Vec<f32>> {
        match (verts, pack.len) {
            (0, _) | (_, 0) => Ok(Vec::new()),
            _ => deltas::floats(&block(pack, ctx.packed, what)?, stride, verts, what),
        }
    };
    let triangles = match (f.tri_count, f.tris.len) {
        (0, _) | (_, 0) => Vec::new(),
        (count, _) => {
            let data = block(f.tris, ctx.packed, "triangles")?;
            deltas::indices(&data, count as usize)?
        }
    };
    Ok(Mesh {
        name,
        radius: f.radius,
        min: f.min,
        max: f.max,
        bone_id: f.bone_id,
        lod_distances: f.lod_distances,
        texture_runs,
        positions: triples(floats(f.verts, 3, "positions")?),
        normals: triples(floats(f.norms, 3, "normals")?),
        uvs: pairs(floats(f.sts, 2, "texture coordinates")?),
        uvs_second: pairs(floats(f.sts_second, 2, "second texture coordinates")?),
        triangles,
    })
}

/// The game's delta coding: per component a 2-bit code (none, 1, 2 or 4 bytes follow), then
/// each value is the previous value of the same component plus the delta. Floats use a
/// power-of-two scale stored after the codes; code 3 carries a raw float. Indices add one more,
/// so a run of consecutive indices costs nothing.
mod deltas {
    use super::{GeoError, Result};

    /// One component's change: a whole number of scale steps, or (code 3) four raw bytes.
    #[derive(Clone, Copy)]
    enum Step {
        Int(i32),
        Raw(u32),
    }

    /// Returns the float scale byte and calls `put(component, step)` for each value in order.
    fn decode(
        data: &[u8],
        stride: usize,
        count: usize,
        what: &'static str,
        mut put: impl FnMut(usize, Step),
    ) -> Result<u8> {
        let total = count * stride;
        let code_bytes = (2 * total).div_ceil(8);
        let overrun = |at| GeoError::Overrun { what, at };
        let scale_log2 = *data.get(code_bytes).ok_or(overrun(code_bytes + 1))?;
        let mut at = code_bytes + 1;
        for index in 0..total {
            let code = (data[index / 4] >> ((index % 4) * 2)) & 3;
            let len = [0, 1, 2, 4][usize::from(code)];
            let raw = data.get(at..at + len).ok_or(overrun(at + len))?;
            at += len;
            let step = match code {
                0 => Step::Int(0),
                1 => Step::Int(i32::from(raw[0]) - 0x7f),
                2 => Step::Int(i32::from(u16::from_le_bytes([raw[0], raw[1]])) - 0x7fff),
                _ => Step::Raw(u32::from_le_bytes([raw[0], raw[1], raw[2], raw[3]])),
            };
            put(index % stride, step);
        }
        Ok(scale_log2)
    }

    /// Floats accumulate in 32 bits, as the game's `uncompressDeltas` does.
    pub fn floats(
        data: &[u8],
        stride: usize,
        count: usize,
        what: &'static str,
    ) -> Result<Vec<f32>> {
        let mut steps = Vec::with_capacity(count * stride);
        let scale_log2 = decode(data, stride, count, what, |j, step| steps.push((j, step)))?;
        let scale = 2f32.powi(i32::from(scale_log2));
        let mut last = vec![0f32; stride];
        Ok(steps
            .into_iter()
            .map(|(j, step)| {
                last[j] += match step {
                    Step::Int(int) => int as f32 / scale,
                    Step::Raw(bits) => f32::from_bits(bits),
                };
                last[j]
            })
            .collect())
    }

    pub fn indices(data: &[u8], count: usize) -> Result<Vec<[u32; 3]>> {
        let mut last = [0i64; 3];
        let mut flat = Vec::with_capacity(count * 3);
        decode(data, 3, count, "triangles", |j, step| {
            last[j] += 1 + match step {
                Step::Int(int) => i64::from(int),
                Step::Raw(bits) => i64::from(bits as i32),
            };
            flat.push(last[j] as u32);
        })?;
        Ok(flat.chunks_exact(3).map(|t| [t[0], t[1], t[2]]).collect())
    }
}

fn block(pack: Pack, packed: &[u8], what: &'static str) -> Result<Vec<u8>> {
    let stored = if pack.zipped > 0 {
        pack.zipped
    } else {
        pack.len
    };
    let start = pack.at as usize;
    let raw = packed
        .get(start..start + stored as usize)
        .ok_or(GeoError::Overrun {
            what,
            at: start + stored as usize,
        })?;
    if pack.zipped == 0 {
        return Ok(raw.to_vec());
    }
    inflate(raw, pack.len as usize, what)
}

fn inflate(raw: &[u8], expected: usize, what: &'static str) -> Result<Vec<u8>> {
    let mut out = Vec::with_capacity(expected);
    ZlibDecoder::new(raw)
        .read_to_end(&mut out)
        .map_err(|error| GeoError::Inflate {
            what,
            reason: error.to_string(),
        })?;
    if out.len() != expected {
        return Err(GeoError::WrongSize {
            what,
            got: out.len(),
            expected,
        });
    }
    Ok(out)
}

/// Texture names: `u4 count`, `count` offsets from the end of the offsets, then the strings.
fn name_table(block: &[u8]) -> Result<Vec<String>> {
    if block.is_empty() {
        return Ok(Vec::new());
    }
    let mut r = Reader::new(block, "texture names");
    let count = r.u32()?;
    let offsets = (0..count).map(|_| r.u32()).collect::<Result<Vec<_>>>()?;
    let base = r.at;
    offsets
        .into_iter()
        .map(|offset| {
            let at = base + offset as usize;
            block.get(at..).map(c_string).ok_or(GeoError::Overrun {
                what: "texture names",
                at,
            })
        })
        .collect()
}

/// A mesh's name: a byte offset into a block of NUL-separated names, at the start of one.
fn mesh_name(names: &[u8], at: u32) -> Result<String> {
    let start = at as usize;
    let is_start = start == 0 || names.get(start - 1) == Some(&0);
    match names.get(start..) {
        Some(tail) if is_start && tail.first().is_some_and(|byte| *byte != 0) => Ok(c_string(tail)),
        _ => Err(GeoError::BadName(at)),
    }
}

fn c_string(bytes: &[u8]) -> String {
    let text = bytes.split(|byte| *byte == 0).next().unwrap_or_default();
    String::from_utf8_lossy(text).into_owned()
}

fn triples(flat: Vec<f32>) -> Vec<[f32; 3]> {
    flat.chunks_exact(3).map(|v| [v[0], v[1], v[2]]).collect()
}

fn pairs(flat: Vec<f32>) -> Vec<[f32; 2]> {
    flat.chunks_exact(2).map(|v| [v[0], v[1]]).collect()
}

struct Reader<'a> {
    bytes: &'a [u8],
    at: usize,
    what: &'static str,
}

impl<'a> Reader<'a> {
    fn new(bytes: &'a [u8], what: &'static str) -> Self {
        Self { bytes, at: 0, what }
    }

    fn slice(&self, range: std::ops::Range<usize>) -> Result<&'a [u8]> {
        let end = range.end;
        self.bytes.get(range).ok_or(GeoError::Overrun {
            what: self.what,
            at: end,
        })
    }

    fn take(&mut self, len: usize) -> Result<&'a [u8]> {
        let slice = self.slice(self.at..self.at.saturating_add(len))?;
        self.at += len;
        Ok(slice)
    }

    fn u32_at(&self, at: usize) -> Result<u32> {
        let raw = self.slice(at..at + 4)?;
        Ok(u32::from_le_bytes([raw[0], raw[1], raw[2], raw[3]]))
    }

    fn u32(&mut self) -> Result<u32> {
        let value = self.u32_at(self.at)?;
        self.at += 4;
        Ok(value)
    }

    fn u16(&mut self) -> Result<u16> {
        let raw = self.take(2)?;
        Ok(u16::from_le_bytes([raw[0], raw[1]]))
    }

    fn i16(&mut self) -> Result<i16> {
        self.u16().map(|value| value as i16)
    }

    fn f32(&mut self) -> Result<f32> {
        self.u32().map(f32::from_bits)
    }

    fn vec3(&mut self) -> Result<[f32; 3]> {
        Ok([self.f32()?, self.f32()?, self.f32()?])
    }

    fn pack(&mut self) -> Result<Pack> {
        Ok(Pack {
            zipped: self.u32()?,
            len: self.u32()?,
            at: self.u32()?,
        })
    }
}
