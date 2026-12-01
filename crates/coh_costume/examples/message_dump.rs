//! Every key of `bin/clientmessages-en.bin` in a Homecoming `assets/live` folder, sorted, one
//! `key<TAB>text` line each, with `\`, tab, CR and LF escaped. `tools/message-parity.py` diffs
//! this against `tools/bin-crawler`'s reader.
//!
//!   cargo run -q --release -p coh_costume --example message_dump -- <assets/live folder>

use std::io::Write;
use std::path::Path;

use coh_costume::parse_message_table;
use coh_pigg::{extract_entry, parse_index};

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let folder = std::env::args()
        .nth(1)
        .ok_or("usage: message_dump <assets/live folder>")?;
    let bundle = std::fs::read(Path::new(&folder).join("bin.pigg"))?;
    let entry = parse_index(&bundle)?
        .into_iter()
        .find(|entry| entry.path.eq_ignore_ascii_case("bin/clientmessages-en.bin"))
        .ok_or("bin/clientmessages-en.bin not in bin.pigg")?;
    let range = entry.stored_range();
    let bytes = extract_entry(&entry, &bundle[range.start as usize..range.end as usize])?;
    let table = parse_message_table(&bytes)?;
    let mut rows: Vec<_> = table.iter().collect();
    rows.sort_unstable();
    let mut out = std::io::BufWriter::new(std::io::stdout().lock());
    for (key, text) in rows {
        writeln!(out, "{}\t{}", escape(key), escape(text))?;
    }
    Ok(())
}

fn escape(text: &str) -> String {
    text.replace('\\', "\\\\")
        .replace('\t', "\\t")
        .replace('\r', "\\r")
        .replace('\n', "\\n")
}
