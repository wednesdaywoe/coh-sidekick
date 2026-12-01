//! The costume reader against small Parse7 files built here: CI has no game files, so the
//! whole-install checks run through `examples/costume_tree.rs` on a machine that has them.

use coh_costume::{parse_costumes, Parse7Error};

/// Builds a Parse7 file: strings go into a table, records are word sequences.
#[derive(Default)]
struct Builder {
    table: Vec<u8>,
}

enum Field {
    Word(u32),
    Str(&'static str),
    Strs(Vec<&'static str>),
    Structs(Vec<Vec<Field>>),
}

use Field::{Str, Strs, Structs, Word};

impl Builder {
    fn string(&mut self, text: &str) -> u32 {
        if text.is_empty() {
            return 0;
        }
        if self.table.is_empty() {
            self.table.push(0);
        }
        let at = self.table.len() as u32;
        self.table.extend_from_slice(text.as_bytes());
        self.table.push(0);
        at
    }

    fn record(&mut self, fields: &[Field]) -> Vec<u8> {
        let mut out = Vec::new();
        for field in fields {
            match field {
                Word(value) => out.extend_from_slice(&value.to_le_bytes()),
                Str(text) => {
                    let at = self.string(text);
                    out.extend_from_slice(&at.to_le_bytes());
                }
                Strs(texts) => {
                    out.extend_from_slice(&(texts.len() as u32).to_le_bytes());
                    for text in texts {
                        let at = self.string(text);
                        out.extend_from_slice(&at.to_le_bytes());
                    }
                }
                Structs(elements) => {
                    out.extend_from_slice(&(elements.len() as u32).to_le_bytes());
                    for element in elements {
                        let body = self.record(element);
                        out.extend_from_slice(&(body.len() as u32).to_le_bytes());
                        out.extend_from_slice(&body);
                    }
                }
            }
        }
        out
    }

    fn file(mut self, records: &[Vec<Field>]) -> Vec<u8> {
        let bodies: Vec<Vec<u8>> = records.iter().map(|r| self.record(r)).collect();
        let mut out = b"CrypticS".to_vec();
        out.extend_from_slice(&[0; 4]);
        out.extend_from_slice(&6u16.to_le_bytes());
        out.extend_from_slice(b"Parse7");
        out.extend_from_slice(&(self.table.len() as u32).to_le_bytes());
        out.extend_from_slice(&self.table);
        out.resize(out.len().next_multiple_of(4), 0);
        let mut data = (bodies.len() as u32).to_le_bytes().to_vec();
        for body in &bodies {
            data.extend_from_slice(&(body.len() as u32).to_le_bytes());
            data.extend_from_slice(body);
        }
        out.extend_from_slice(&(data.len() as u32).to_le_bytes());
        out.extend_from_slice(&data);
        out
    }
}

fn part(name: &'static str, model: &'static str, flags_word: u32) -> Vec<Field> {
    let mut fields = vec![
        Str(name),
        Str(""),
        Str(model),
        Str("Face_V_Ninja_Oni"),
        Str("Face_V_Ninja_Oni_Mask"),
        Str(""),
        Word(0),
        Strs(vec![]),
        Strs(vec![]),
        Strs(vec!["AnimalHead"]),
    ];
    fields.extend((0..4).map(|_| Word(0)));
    fields.extend([Word(flags_word), Word(0), Word(1)]);
    fields.push(Strs(vec![]));
    fields.push(Strs(vec!["AwakenedTorso", "menutag?", "!"]));
    fields
}

fn menu(parts: Vec<Vec<Field>>) -> Vec<Field> {
    let mut fields = vec![
        Str("P687117166"),
        Str("Head"),
        Str(""),
        Strs(vec![]),
        Strs(vec![]),
        Word(0),
        Word(0),
        Strs(vec!["PROFILE", "WEAPON"]),
        Strs(vec![]),
    ];
    fields.extend([0.7f32, 2.6, 13.5, 0.0, 4.8, 4.2].map(|v| Word(v.to_bits())));
    fields.extend([Word(1), Word(0), Structs(parts)]);
    fields.push(Structs(vec![vec![
        Str("Stars"),
        Str("P862539219"),
        Word(0),
        Word(0),
        Word(0),
        Word(1),
        Word(0),
        Word(0),
        Word(0),
        Word(0),
    ]]));
    fields.extend([
        Word(0),
        Word(0),
        Word(0),
        Structs(vec![]),
        Word(0),
        Word(0),
        Word(0),
    ]);
    fields.push(Structs(vec![]));
    fields
}

fn costume_file(part_flags_word: u32) -> Vec<u8> {
    let category = vec![
        Str("Standard"),
        Str("MENU_STANDARD.CTM"),
        Str("P3094635179"),
        Strs(vec![]),
        Word(0),
        Strs(vec![]),
        Structs(vec![menu(vec![
            part(
                "P3446401668",
                "V_MALE_HEAD.GEO/GEO_Head_V_Ninja_Oni",
                part_flags_word,
            ),
            part("P2388161207", "Standard", 0),
        ])]),
        Word(0),
        Word(1),
        Word(0),
        Word(0),
    ];
    let region = vec![
        Str("Head"),
        Str("REGIONS.CTM"),
        Str("P37314423"),
        Strs(vec![]),
        Structs(vec![category]),
        Str("050-030-000_COSTUME_HEAD"),
    ];
    let colour = || {
        Structs(vec![vec![
            Structs(vec![vec![Word(0), Word(0), Word(0)]]),
            Word(0),
        ]])
    };
    let origin = vec![
        Str("All"),
        Str("ORIGINS.CTM"),
        colour(),
        colour(),
        Structs(vec![]),
        Structs(vec![region]),
        Structs(vec![]),
        Structs(vec![vec![
            Str("Armored_Lft"),
            Str("OFFSETS_GLOVES.CTM"),
            Word(0),
            Word(0),
            Word(0),
            Word(0.0873f32.to_bits()),
            Word(0),
            Word(0),
        ]]),
    ];
    Builder::default().file(&[vec![Str("Male"), Structs(vec![origin])]])
}

#[test]
fn reads_the_menu_tree_down_to_parts() {
    let bodies = parse_costumes(&costume_file(0)).expect("reads");
    let origin = &bodies[0].origins[0];
    let category = &origin.regions[0].categories[0];
    let menu = &category.menus[0];
    assert_eq!(bodies[0].name, "Male");
    assert_eq!(origin.regions[0].store_product, "050-030-000_COSTUME_HEAD");
    assert_eq!(category.unnamed_flags, [false, true, false]);
    assert_eq!(menu.body_part, "Head");
    assert_eq!(menu.anim_bits, ["PROFILE", "WEAPON"]);
    assert_eq!(menu.view[2], 13.5);
    assert_eq!(menu.patterns[0].name, "Stars");
    let oni = &menu.parts[0];
    assert_eq!(oni.display_name, "P3446401668");
    assert_eq!(oni.model, "V_MALE_HEAD.GEO/GEO_Head_V_Ninja_Oni");
    assert_eq!(oni.texture_2, "Face_V_Ninja_Oni_Mask");
    assert_eq!(oni.tags, ["AnimalHead"]);
    assert_eq!(oni.requires, ["AwakenedTorso", "menutag?", "!"]);
    assert_eq!(menu.parts[1].model, "Standard");
    assert_eq!(origin.model_offsets[0].model, "Armored_Lft");
    assert!((origin.model_offsets[0].values[3] - 0.0873).abs() < 1e-6);
}

#[test]
fn a_flag_that_is_not_0_or_1_is_refused() {
    let error = parse_costumes(&costume_file(7)).expect_err("refuses");
    assert_eq!(
        error,
        Parse7Error::NotBool {
            what: "part",
            field: 14,
            value: 7
        }
    );
}

#[test]
fn a_record_with_bytes_left_over_is_refused() {
    let file = Builder::default().file(&[vec![Str("Male"), Structs(vec![]), Word(9)]]);
    let error = parse_costumes(&file).expect_err("refuses");
    assert_eq!(
        error,
        Parse7Error::LeftOver {
            what: "body type",
            left: 4
        }
    );
}

#[test]
fn a_field_that_has_always_been_empty_is_refused_when_filled() {
    let mut file = costume_file(0);
    // The part's first always-empty field sits right after its six strings. Find the Oni part
    // by its model's string offset and fill the word five places on.
    let needle = b"V_MALE_HEAD.GEO/GEO_Head_V_Ninja_Oni\0";
    let in_table = file
        .windows(needle.len())
        .position(|window| window == needle)
        .expect("model string");
    let table_start = 14 + 6 + 4;
    let offset = ((in_table - table_start) as u32).to_le_bytes();
    let model_word = file
        .windows(4)
        .enumerate()
        .skip(in_table + needle.len())
        .find(|(_, window)| *window == offset)
        .map(|(at, _)| at)
        .expect("model word");
    let empty_word = model_word + 4 * 4;
    file[empty_word..empty_word + 4].copy_from_slice(&3u32.to_le_bytes());
    let error = parse_costumes(&file).expect_err("refuses");
    assert_eq!(
        error,
        Parse7Error::NotEmpty {
            what: "part",
            field: 6,
            value: 3
        }
    );
}

#[test]
fn not_a_parse7_file_is_refused() {
    assert_eq!(parse_costumes(b"nothing"), Err(Parse7Error::NotCryptic));
}
