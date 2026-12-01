//! The message reader against small files built here; `tools/message-parity.py` covers a real
//! install.

use coh_costume::{parse_message_table, MessageError};

/// `pool` is the text pool in order; `keys` are (key, text index, second index).
fn message_file(pool: &[&str], keys: &[(&str, u32, u32)]) -> Vec<u8> {
    let mut bytes = Vec::new();
    let mut text = Vec::new();
    for string in pool {
        text.extend_from_slice(string.as_bytes());
        text.push(0);
    }
    for word in [20090521, pool.len() as u32, text.len() as u32] {
        bytes.extend_from_slice(&word.to_le_bytes());
    }
    bytes.extend_from_slice(&text);
    let args = b"Param\0%s\0";
    bytes.extend_from_slice(&1u32.to_le_bytes());
    bytes.extend_from_slice(&(args.len() as u32).to_le_bytes());
    bytes.extend_from_slice(args);
    bytes.extend_from_slice(&(keys.len() as u32).to_le_bytes());
    for (index, (key, text, second)) in keys.iter().enumerate() {
        bytes.extend_from_slice(&(key.len() as u32).to_le_bytes());
        bytes.extend_from_slice(key.as_bytes());
        bytes.extend_from_slice(&text.to_le_bytes());
        bytes.extend_from_slice(&second.to_le_bytes());
        // The first key carries one format argument, so the reader has to step over it.
        let args: &[u32] = if index == 0 { &[0] } else { &[] };
        bytes.extend_from_slice(&(args.len() as u32).to_le_bytes());
        for arg in args {
            bytes.extend_from_slice(&arg.to_le_bytes());
        }
    }
    bytes
}

#[test]
fn each_key_reads_its_own_text_and_the_last_key_is_kept() {
    let pool = ["Ninja Oni", "", "", "", "Motiva (Small) Letter W", ""];
    let file = message_file(
        &pool,
        &[("P3446401668", 0, 1), ("Empty", 2, 3), ("P166585973", 4, 5)],
    );
    let table = parse_message_table(&file).expect("reads");
    assert_eq!(table.len(), 3);
    assert_eq!(table.text("P3446401668"), Some("Ninja Oni"));
    // Adjacent NULs are empty strings; skipping them would shift the last key's text.
    assert_eq!(table.text("Empty"), Some(""));
    assert_eq!(table.text("P166585973"), Some("Motiva (Small) Letter W"));
    assert_eq!(table.text("P0"), None);
}

#[test]
fn a_repeated_key_keeps_its_first_text() {
    let file = message_file(&["first", "", "second", ""], &[("K", 0, 1), ("K", 2, 3)]);
    assert_eq!(
        parse_message_table(&file).expect("reads").text("K"),
        Some("first")
    );
}

#[test]
fn a_second_index_that_is_not_text_plus_one_is_refused() {
    let file = message_file(&["a", "", "b", ""], &[("K", 0, 3)]);
    assert_eq!(
        parse_message_table(&file).expect_err("refuses"),
        MessageError::UnpairedIndex {
            key: "K".into(),
            text: 0,
            second: 3
        }
    );
}

#[test]
fn a_text_index_past_the_pool_is_refused() {
    let file = message_file(&["a", ""], &[("K", 6, 7)]);
    assert!(matches!(
        parse_message_table(&file),
        Err(MessageError::TextOutOfRange { index: 6, .. })
    ));
}

#[test]
fn bytes_after_the_last_key_are_refused() {
    let mut file = message_file(&["a", ""], &[("K", 0, 1)]);
    file.extend_from_slice(&[0; 4]);
    assert_eq!(
        parse_message_table(&file).expect_err("refuses"),
        MessageError::LeftOver { left: 4 }
    );
}
