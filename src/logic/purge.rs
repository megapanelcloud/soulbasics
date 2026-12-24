//! Everything the data file holds about one player, for `/deletedata`.

use super::journal::{Change, Table};
use super::ledger;

/// Keys that end with the player's id.
const SINGLE: [&str; 5] = ["money/", "name/", "back/", "tptoggle/", "paytoggle/"];
/// Keys with something of the player's after the id.
const MANY: [&str; 2] = ["open/", "home/"];

/// Removes every key of the player; empty when nothing is stored.
pub fn changes(table: &Table, id: &str) -> Vec<Change> {
    let mut changes: Vec<Change> = SINGLE
        .iter()
        .map(|prefix| format!("{prefix}{id}"))
        .filter(|key| table.contains_key(key))
        .map(|key| (key, None))
        .collect();
    for prefix in MANY {
        let prefix = format!("{prefix}{id}/");
        let found = ledger::range(table, &prefix);
        changes.extend(found.map(|(rest, _)| (format!("{prefix}{rest}"), None)));
    }
    changes
}

pub fn homes(table: &Table, id: &str) -> usize {
    ledger::range(table, &format!("home/{id}/")).count()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::logic::journal::apply;

    #[test]
    fn only_that_player_goes() {
        let mut table = Table::new();
        for key in [
            "money/a",
            "name/a",
            "open/a/1",
            "open/a/2",
            "home/a/home",
            "home/a/base",
            "back/a",
            "tptoggle/a",
            "paytoggle/a",
            "money/ab",
            "home/ab/home",
            "warp/a",
            "kit/a",
            "spawn",
        ] {
            table.insert(key.to_owned(), "1".to_owned());
        }
        assert_eq!(homes(&table, "a"), 2);
        let found = changes(&table, "a");
        assert_eq!(found.len(), 9);
        apply(&mut table, &found);
        let left: Vec<&str> = table.keys().map(String::as_str).collect();
        assert_eq!(
            left,
            ["home/ab/home", "kit/a", "money/ab", "spawn", "warp/a"]
        );
        assert!(changes(&table, "a").is_empty());
    }
}
