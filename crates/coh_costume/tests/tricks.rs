//! The trick reader against a small `tricks.bin` built here; `examples/part_report.rs` covers a
//! real install.

use coh_costume::{parse_tricks, Parse7Error};

const SLOT_NAMES: [&str; 11] = [
    "base", "multiply", "dual", "glow", "bump", "mask", "base2", "mult2", "dual2", "bump2", "last",
];

/// One 700-byte trick: name, file, a word, the name again, 16 words, eleven 8-word slots
/// (a name then 1.0s), and 67 more words.
fn trick_words(name: u32, file: u32, slots: [u32; 11]) -> Vec<u32> {
    let mut words = vec![name, file, 1_680_314_164, name];
    words.extend([0u32; 16]);
    for slot in slots {
        words.extend([slot, 8, 1f32.to_bits(), 1f32.to_bits(), 0, 0, 0, 0]);
    }
    words.extend([0u32; 175 - 108]);
    assert_eq!(words.len() * 4, 700);
    words
}

/// A Parse7 file whose root holds the texture tricks and then one model trick.
fn tricks_file(empty_last_slot: bool) -> Vec<u8> {
    let mut table = vec![0u8];
    let mut string = |text: &str| -> u32 {
        let at = table.len() as u32;
        table.extend_from_slice(text.as_bytes());
        table.push(0);
        at
    };
    let file = string("TRICKS/EYES.TXT");
    let none = string("none");
    let named: Vec<u32> = SLOT_NAMES.iter().map(|n| string(n)).collect();
    let mut slots: [u32; 11] = named.clone().try_into().expect("eleven");
    if empty_last_slot {
        slots[10] = none;
    }
    let first = trick_words(string("X_Eyes_Sweetheart_01"), file, slots);
    let second = trick_words(string("X_Plain"), file, [none; 11]);
    let model_trick = [string("AnniversaryCapsule"), file, 0];

    let mut root = Vec::new();
    for list in [vec![first, second], vec![model_trick.to_vec()]] {
        root.extend((list.len() as u32).to_le_bytes());
        for record in list {
            root.extend((record.len() as u32 * 4).to_le_bytes());
            root.extend(record.iter().flat_map(|w| w.to_le_bytes()));
        }
    }
    let mut out = b"CrypticS".to_vec();
    out.extend([0; 4]);
    out.extend(6u16.to_le_bytes());
    out.extend_from_slice(b"Parse7");
    out.extend((table.len() as u32).to_le_bytes());
    out.extend(&table);
    out.resize(out.len().next_multiple_of(4), 0);
    out.extend((root.len() as u32).to_le_bytes());
    out.extend(root);
    out
}

#[test]
fn reads_every_slot_in_file_order() {
    let tricks = parse_tricks(&tricks_file(false)).expect("reads");
    assert_eq!(tricks.len(), 2);
    let slots = &tricks[0].slots;
    let read: Vec<&str> = slots
        .each()
        .iter()
        .map(|slot| slot.as_deref().unwrap_or("-"))
        .collect();
    assert_eq!(read, SLOT_NAMES);
    assert_eq!(slots.dual_color.as_deref(), Some("dual"));
    assert_eq!(slots.mask.as_deref(), Some("mask"));
    assert_eq!(tricks[0].source_file, "TRICKS/EYES.TXT");
}

#[test]
fn none_becomes_an_empty_slot() {
    let tricks = parse_tricks(&tricks_file(true)).expect("reads");
    assert_eq!(tricks[0].slots.last_slot, None);
    assert!(tricks[1].slots.each().iter().all(|slot| slot.is_none()));
}

#[test]
fn a_file_with_a_third_list_is_refused() {
    let mut file = tricks_file(false);
    // Append an empty third list to the root and grow the data block's size word to match.
    file.extend(0u32.to_le_bytes());
    let table_len = u32::from_le_bytes([file[20], file[21], file[22], file[23]]) as usize;
    let data_at = 24 + table_len.next_multiple_of(4);
    let size = u32::from_le_bytes([
        file[data_at],
        file[data_at + 1],
        file[data_at + 2],
        file[data_at + 3],
    ]);
    file[data_at..data_at + 4].copy_from_slice(&(size + 4).to_le_bytes());
    assert_eq!(
        parse_tricks(&file),
        Err(Parse7Error::LeftOver {
            what: "tricks.bin",
            left: 4
        })
    );
}
