//! `bin/clientmessages-en.bin`: the English text behind the game's message keys.
//!
//! Keys are `P`-hashes (`P3446401668` → "Ninja Oni"), 26-character encoded ids, or plain names.
//! Not a Parse7 file; its own layout:
//!
//! ```text
//! [u4 date][u4 pool strings][u4 pool bytes][NUL-terminated strings]   the text pool
//! [u4 arg count][u4 bytes][Param\0FmtSpec\0 ...]                      format arguments
//! [u4 key count] then per key:
//!     [u4 len][key bytes][u4 text][u4 text + 1][u4 n][n x u4 arg]
//! ```
//!
//! Each key carries its own text's pool index. The pool holds two strings per key, and the
//! second index always names the one after the text. `tools/bin-crawler`'s `_messages.py` reads
//! the same file framed one record over (each key's index taken from the next record); the
//! answers are the same, and that reader is the parity reference.

use std::collections::HashMap;

#[derive(Debug, thiserror::Error, PartialEq, Eq)]
pub enum MessageError {
    #[error("the message file ends early, at byte {at}")]
    Overrun { at: usize },
    #[error("key {key:?} points at text {index}, but the pool has {pool} strings")]
    TextOutOfRange {
        key: String,
        index: u32,
        pool: usize,
    },
    #[error("key {key:?}: second index {second} is not text index {text} + 1")]
    UnpairedIndex { key: String, text: u32, second: u32 },
    #[error("the pool says {stated} strings and holds {found}")]
    PoolCount { stated: u32, found: usize },
    #[error("{left} bytes follow the last key")]
    LeftOver { left: usize },
}

/// Message key → English text.
#[derive(Debug, Default)]
pub struct MessageTable {
    texts: HashMap<String, String>,
}

impl MessageTable {
    /// The text for `key`, or `None` if the file has no such key.
    pub fn text(&self, key: &str) -> Option<&str> {
        self.texts.get(key).map(String::as_str)
    }

    /// Every key and its text, in no particular order.
    pub fn iter(&self) -> impl Iterator<Item = (&str, &str)> {
        self.texts
            .iter()
            .map(|(key, text)| (key.as_str(), text.as_str()))
    }

    pub fn len(&self) -> usize {
        self.texts.len()
    }

    pub fn is_empty(&self) -> bool {
        self.texts.is_empty()
    }
}

struct Cursor<'a> {
    bytes: &'a [u8],
    at: usize,
}

impl<'a> Cursor<'a> {
    fn take(&mut self, len: usize) -> Result<&'a [u8], MessageError> {
        let end = self.at.saturating_add(len);
        let slice = self
            .bytes
            .get(self.at..end)
            .ok_or(MessageError::Overrun { at: end })?;
        self.at = end;
        Ok(slice)
    }

    fn word(&mut self) -> Result<u32, MessageError> {
        let raw = self.take(4)?;
        Ok(u32::from_le_bytes([raw[0], raw[1], raw[2], raw[3]]))
    }
}

/// Reads the whole message file. When a key appears twice the first text wins, as in the
/// Python reader.
pub fn parse_message_table(bytes: &[u8]) -> Result<MessageTable, MessageError> {
    let mut cursor = Cursor { bytes, at: 0 };
    cursor.word()?;
    let stated = cursor.word()?;
    let pool_len = cursor.word()? as usize;
    let pool = pool_strings(cursor.take(pool_len)?);
    if pool.len() != stated as usize {
        return Err(MessageError::PoolCount {
            stated,
            found: pool.len(),
        });
    }
    cursor.word()?;
    let args_len = cursor.word()? as usize;
    cursor.take(args_len)?;

    let mut texts = HashMap::new();
    for _ in 0..cursor.word()? {
        let key_len = cursor.word()? as usize;
        let key = decode(cursor.take(key_len)?);
        let text = cursor.word()?;
        let second = cursor.word()?;
        let args = cursor.word()? as usize;
        cursor.take(args.saturating_mul(4))?;
        if second != text.wrapping_add(1) {
            return Err(MessageError::UnpairedIndex { key, text, second });
        }
        let Some(value) = pool.get(text as usize) else {
            return Err(MessageError::TextOutOfRange {
                key,
                index: text,
                pool: pool.len(),
            });
        };
        texts.entry(key).or_insert_with(|| value.clone());
    }
    match bytes.len() - cursor.at {
        0 => Ok(MessageTable { texts }),
        left => Err(MessageError::LeftOver { left }),
    }
}

/// The pool's strings in order. Adjacent NULs are empty strings and are kept, or every later
/// index would point one string short.
fn pool_strings(pool: &[u8]) -> Vec<String> {
    let body = pool.strip_suffix(&[0]).unwrap_or(pool);
    body.split(|byte| *byte == 0).map(decode).collect()
}

/// UTF-8, falling back to Latin-1 byte for byte, as the Python reader does.
fn decode(raw: &[u8]) -> String {
    match std::str::from_utf8(raw) {
        Ok(text) => text.to_owned(),
        Err(_) => raw.iter().map(|byte| char::from(*byte)).collect(),
    }
}
