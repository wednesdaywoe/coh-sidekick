//! The game's Parse7 binary layout, as Homecoming ships its `.bin` files.
//!
//! ```text
//! [CrypticS 8b][CRC32 4b][u16 len + "Parse7"]      header
//! [u4 size][NUL-separated strings]                  string table, padded to 4 bytes
//! [u4 size][root record]                            data block
//! ```
//!
//! The root record's fields are usually struct arrays: `costume.bin` has one (the body types),
//! `tricks.bin` two (texture tricks, then model tricks).
//!
//! A record is a fixed sequence of fields, each one of: a 4-byte word (int, float, bool, or a
//! string as an offset into the table), an array (`u4 count` + that many words), or a struct
//! array (`u4 count`, then per element `u4 length` + its bytes). Nothing in the file names the
//! fields, so every reader built on this states its own sequence, and [`Record::finish`]
//! refuses a record that did not end exactly where its length said. That closure is what
//! catches a sequence that is wrong.

const MAGIC: &[u8] = b"CrypticS";
const FORMAT: &[u8] = b"Parse7";

#[derive(Debug, thiserror::Error, PartialEq, Eq)]
pub enum Parse7Error {
    #[error("not a CrypticS binary")]
    NotCryptic,
    #[error("format is {found:?}, not Parse7")]
    WrongFormat { found: String },
    #[error("{what}: ran past the end of its bytes at {at}")]
    Overrun { what: &'static str, at: usize },
    #[error("{what}: {left} bytes left over after its last field")]
    LeftOver { what: &'static str, left: usize },
    #[error("{what}: string offset {offset} is outside the {size}-byte table")]
    StringOutOfRange {
        what: &'static str,
        offset: u32,
        size: usize,
    },
    #[error("{what}: string at {offset} is not UTF-8")]
    NotUtf8 { what: &'static str, offset: u32 },
    #[error("{what}: field {field} should be a bool, holds {value}")]
    NotBool {
        what: &'static str,
        field: usize,
        value: u32,
    },
    #[error("{what}: field {field} has always been empty and now holds {value}")]
    NotEmpty {
        what: &'static str,
        field: usize,
        value: u32,
    },
}

type Result<T> = std::result::Result<T, Parse7Error>;

/// An opened Parse7 file: its string table and its top-level records.
pub struct Parse7<'a> {
    strings: &'a [u8],
    data: &'a [u8],
}

impl<'a> Parse7<'a> {
    pub fn open(bytes: &'a [u8]) -> Result<Self> {
        let what = "Parse7 header";
        if bytes.get(..MAGIC.len()) != Some(MAGIC) {
            return Err(Parse7Error::NotCryptic);
        }
        let len_bytes = take(bytes, 12, 2, what)?;
        let format_len = usize::from(u16::from_le_bytes([len_bytes[0], len_bytes[1]]));
        let format = take(bytes, 14, format_len, what)?;
        if format != FORMAT {
            return Err(Parse7Error::WrongFormat {
                found: String::from_utf8_lossy(format).into_owned(),
            });
        }
        let table_at = 14 + format_len;
        let table_size = word(bytes, table_at, what)? as usize;
        let strings = take(bytes, table_at + 4, table_size, what)?;
        let data_at = table_at + 4 + table_size.next_multiple_of(4);
        let data_size = word(bytes, data_at, "data block")? as usize;
        let data = take(bytes, data_at + 4, data_size, "data block")?;
        let end = data_at + 4 + data_size;
        if end != bytes.len() {
            return Err(Parse7Error::LeftOver {
                what: "file after its data block",
                left: bytes.len().saturating_sub(end),
            });
        }
        Ok(Self { strings, data })
    }

    /// The root record, read as `what` (the name errors will use). End it with
    /// [`Record::finish`] so a file with more fields than the reader knows is refused.
    pub fn root(&self, what: &'static str) -> Record<'a> {
        Record {
            bytes: self.data,
            strings: self.strings,
            at: 0,
            field: 0,
            what,
        }
    }
}

/// One record being read field by field, in file order.
pub struct Record<'a> {
    bytes: &'a [u8],
    strings: &'a [u8],
    at: usize,
    field: usize,
    what: &'static str,
}

impl<'a> Record<'a> {
    fn next_word(&mut self) -> Result<u32> {
        let value = word(self.bytes, self.at, self.what)?;
        self.at += 4;
        self.field += 1;
        Ok(value)
    }

    pub fn int(&mut self) -> Result<u32> {
        self.next_word()
    }

    pub fn float(&mut self) -> Result<f32> {
        self.next_word().map(f32::from_bits)
    }

    pub fn bool(&mut self) -> Result<bool> {
        let field = self.field;
        match self.next_word()? {
            0 => Ok(false),
            1 => Ok(true),
            value => Err(Parse7Error::NotBool {
                what: self.what,
                field,
                value,
            }),
        }
    }

    /// A string field. Offset 0 is the empty string.
    pub fn string(&mut self) -> Result<String> {
        let offset = self.next_word()?;
        self.resolve(offset)
    }

    /// A field no shipped record has ever filled. Refusing a value here, rather than skipping
    /// it, means a game update that starts using it is reported instead of silently dropped.
    pub fn empty(&mut self) -> Result<()> {
        let field = self.field;
        match self.next_word()? {
            0 => Ok(()),
            value => Err(Parse7Error::NotEmpty {
                what: self.what,
                field,
                value,
            }),
        }
    }

    pub fn strings(&mut self) -> Result<Vec<String>> {
        let count = self.next_word()?;
        (0..count)
            .map(|_| {
                let offset = word(self.bytes, self.at, self.what)?;
                self.at += 4;
                self.resolve(offset)
            })
            .collect()
    }

    /// A struct array, each element read by `read` and checked to close exactly.
    pub fn structs<T>(
        &mut self,
        what: &'static str,
        mut read: impl FnMut(&mut Record<'a>) -> Result<T>,
    ) -> Result<Vec<T>> {
        self.each_struct(what, |record| {
            let value = read(record)?;
            Ok(Some(value))
        })
    }

    /// A struct array whose contents this crate does not model yet. The elements' lengths are
    /// still checked, so a wrong field sequence before it is caught all the same.
    pub fn skip_structs(&mut self, what: &'static str) -> Result<()> {
        self.each_struct(what, |record| {
            record.at = record.bytes.len();
            Ok(None::<()>)
        })
        .map(drop)
    }

    fn each_struct<T>(
        &mut self,
        what: &'static str,
        mut read: impl FnMut(&mut Record<'a>) -> Result<Option<T>>,
    ) -> Result<Vec<T>> {
        let count = self.next_word()?;
        let mut out = Vec::new();
        for _ in 0..count {
            let len = word(self.bytes, self.at, self.what)? as usize;
            let bytes = take(self.bytes, self.at + 4, len, self.what)?;
            self.at += 4 + len;
            let mut record = Record {
                bytes,
                strings: self.strings,
                at: 0,
                field: 0,
                what,
            };
            if let Some(value) = read(&mut record)? {
                out.push(value);
            }
            record.finish()?;
        }
        Ok(out)
    }

    /// Ends the record, refusing it if any bytes are left: the field sequence was wrong.
    pub fn finish(&self) -> Result<()> {
        match self.bytes.len() - self.at.min(self.bytes.len()) {
            0 => Ok(()),
            left => Err(Parse7Error::LeftOver {
                what: self.what,
                left,
            }),
        }
    }

    fn resolve(&self, offset: u32) -> Result<String> {
        if offset == 0 {
            return Ok(String::new());
        }
        let out_of_range = Parse7Error::StringOutOfRange {
            what: self.what,
            offset,
            size: self.strings.len(),
        };
        let tail = self.strings.get(offset as usize..).ok_or(out_of_range)?;
        let text = tail.split(|byte| *byte == 0).next().unwrap_or_default();
        String::from_utf8(text.to_vec()).map_err(|_| Parse7Error::NotUtf8 {
            what: self.what,
            offset,
        })
    }
}

fn take<'a>(bytes: &'a [u8], at: usize, len: usize, what: &'static str) -> Result<&'a [u8]> {
    let end = at.saturating_add(len);
    bytes
        .get(at..end)
        .ok_or(Parse7Error::Overrun { what, at: end })
}

fn word(bytes: &[u8], at: usize, what: &'static str) -> Result<u32> {
    let raw = take(bytes, at, 4, what)?;
    Ok(u32::from_le_bytes([raw[0], raw[1], raw[2], raw[3]]))
}
