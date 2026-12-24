//! The text format of the data file: one change set per line, closed by a checksum. A line is
//! applied completely or not at all, so a transfer can never lose half of itself.

use std::collections::BTreeMap;

/// The current values: key to value.
pub type Table = BTreeMap<String, String>;

/// One changed key; `None` removes it.
pub type Change = (String, Option<String>);

/// FNV-1a, enough to tell a torn or edited line from a whole one.
fn checksum(text: &str) -> u32 {
    text.bytes().fold(0x811c_9dc5, |hash, byte| {
        (hash ^ u32::from(byte)).wrapping_mul(0x0100_0193)
    })
}

fn escape(out: &mut String, text: &str) {
    for c in text.chars() {
        match c {
            '\\' => out.push_str("\\\\"),
            '\t' => out.push_str("\\t"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            c => out.push(c),
        }
    }
}

fn unescape(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut chars = text.chars();
    while let Some(c) = chars.next() {
        if c != '\\' {
            out.push(c);
            continue;
        }
        match chars.next() {
            Some('t') => out.push('\t'),
            Some('n') => out.push('\n'),
            Some('r') => out.push('\r'),
            Some(other) => out.push(other),
            None => {}
        }
    }
    out
}

/// The line of a change set, with its newline. A value is written `=value`, a removal `-`.
pub fn encode(changes: &[Change]) -> String {
    let mut body = String::new();
    for (key, value) in changes {
        escape(&mut body, key);
        body.push('\t');
        match value {
            Some(value) => {
                body.push('=');
                escape(&mut body, value);
            }
            None => body.push('-'),
        }
        body.push('\t');
    }
    let sum = checksum(&body);
    format!("{body}{sum:08x}\n")
}

/// The changes of a line without its newline; `None` when the line is damaged.
pub fn decode(line: &str) -> Option<Vec<Change>> {
    let split = line.rfind('\t')? + 1;
    let (body, sum) = line.split_at_checked(split)?;
    if sum.len() != 8 || u32::from_str_radix(sum, 16).ok()? != checksum(body) {
        return None;
    }
    let mut fields = body.strip_suffix('\t')?.split('\t');
    let mut changes = Vec::new();
    while let Some(key) = fields.next() {
        let value = fields.next()?;
        let value = match value.strip_prefix('=') {
            Some(value) => Some(unescape(value)),
            None if value == "-" => None,
            None => return None,
        };
        changes.push((unescape(key), value));
    }
    Some(changes)
}

pub fn apply(table: &mut Table, changes: &[Change]) {
    for (key, value) in changes {
        match value {
            Some(value) => table.insert(key.clone(), value.clone()),
            None => table.remove(key),
        };
    }
}

/// What a data file holds.
#[derive(Debug, Default, PartialEq, Eq)]
pub struct Replay {
    pub table: Table,
    /// Line numbers that were skipped as damaged. A torn last line is one of them.
    pub damaged: Vec<usize>,
}

pub fn replay(text: &str) -> Replay {
    let mut replay = Replay::default();
    for (index, line) in text.split_inclusive('\n').enumerate() {
        // Without its newline a line was not written to the end.
        match line.strip_suffix('\n').and_then(decode) {
            Some(changes) => apply(&mut replay.table, &changes),
            None if line.trim().is_empty() => {}
            None => replay.damaged.push(index + 1),
        }
    }
    replay
}

/// The shortest file that holds `table`.
pub fn snapshot(table: &Table) -> String {
    table
        .iter()
        .map(|(key, value)| encode(&[(key.clone(), Some(value.clone()))]))
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn set(key: &str, value: &str) -> Change {
        (key.to_owned(), Some(value.to_owned()))
    }

    #[test]
    fn round_trip_with_special_characters() {
        let changes = vec![set("a\tb", "line\nnext\r\\end"), ("gone".to_owned(), None)];
        let line = encode(&changes);
        assert_eq!(line.matches('\n').count(), 1);
        assert_eq!(decode(line.trim_end_matches('\n')), Some(changes));
    }

    #[test]
    fn a_torn_line_changes_nothing() {
        let first = encode(&[set("money/a", "100"), set("money/b", "0")]);
        let transfer = encode(&[set("money/a", "40"), set("money/b", "60")]);
        // Killed anywhere in the middle of the second write.
        for cut in 1..transfer.len() {
            let file = format!("{first}{}", &transfer[..cut]);
            let read = replay(&file);
            assert_eq!(read.table["money/a"], "100", "cut at {cut}");
            assert_eq!(read.table["money/b"], "0", "cut at {cut}");
            assert_eq!(read.damaged, vec![2]);
        }
        let read = replay(&format!("{first}{transfer}"));
        assert_eq!(read.table["money/a"], "40");
        assert_eq!(read.table["money/b"], "60");
    }

    #[test]
    fn a_damaged_line_is_skipped_and_reported() {
        let file = format!(
            "{}garbage\n{}",
            encode(&[set("a", "1")]),
            encode(&[set("b", "2")])
        );
        let read = replay(&file);
        assert_eq!(read.table.len(), 2);
        assert_eq!(read.damaged, vec![2]);
    }

    #[test]
    fn a_snapshot_holds_the_table() {
        let file = [
            encode(&[set("a", "1")]),
            encode(&[set("a", "2"), set("b", "3")]),
            encode(&[("b".to_owned(), None)]),
        ]
        .concat();
        let table = replay(&file).table;
        assert_eq!(replay(&snapshot(&table)).table, table);
        assert_eq!(snapshot(&table).lines().count(), 1);
    }
}
