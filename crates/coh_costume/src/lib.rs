//! Reads City of Heroes costume data: the character editor's menus and their parts, and the
//! English names behind their message keys, and the 3D models the parts name.
//!
//! No file access here, the same rule as `coh_pigg`: the caller hands over a file's bytes
//! (already pulled out of its bundle), so the web page decides what to read.

pub mod costume;
pub mod geo;
pub mod messages;
pub mod parse7;
pub mod resolve;
pub mod tricks;

pub use costume::{
    parse_costumes, BodyType, Category, LinkedGroup, Menu, ModelOffset, Origin, Part, Pattern,
    Region,
};
pub use geo::{geo_header_len, geo_mesh_names, parse_geo, GeoError, GeoFile, Mesh, TextureRun};
pub use messages::{parse_message_table, MessageError, MessageTable};
pub use parse7::Parse7Error;
pub use resolve::{
    parse_body_parts, parse_chest_links, resolve_part, AssetIndex, BodyPart, ChestLink,
    EffectTextures, Naming, ResolvedMesh, ResolvedPart, ResolvedTexture, SlotTexture, Unresolved,
};
pub use tricks::{parse_tricks, Trick, TrickSlots};
