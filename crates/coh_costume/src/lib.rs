//! Reads City of Heroes costume data: the character editor's menus and their parts.
//!
//! No file access here, the same rule as `coh_pigg`: the caller hands over a file's bytes
//! (already pulled out of its bundle), so the web page decides what to read.

pub mod costume;
pub mod parse7;

pub use costume::{
    parse_costumes, BodyType, Category, LinkedGroup, Menu, ModelOffset, Origin, Part, Pattern,
    Region,
};
pub use parse7::Parse7Error;
