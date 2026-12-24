//! Kit definitions, as `kits.toml` and `/createkit` write them.

use std::collections::BTreeMap;

use toml::{Table, Value};

use super::places;

/// One entry of a kit.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Item {
    /// `minecraft:bread 16`.
    Plain { id: String, count: u32 },
    /// A whole stack as SNBT, as `/createkit` saves it.
    Snbt(String),
}

/// The most items one entry may give.
const MAX_COUNT: u32 = 2304;

impl Item {
    pub fn parse(text: &str) -> Option<Item> {
        let text = text.trim();
        if text.starts_with('{') {
            return Some(Item::Snbt(text.to_owned()));
        }
        let mut words = text.split_whitespace();
        let id = words.next()?;
        let count = match words.next() {
            Some(word) => word.parse().ok().filter(|n| (1..=MAX_COUNT).contains(n))?,
            None => 1,
        };
        if words.next().is_some() {
            return None;
        }
        let id = if id.contains(':') {
            id.to_owned()
        } else {
            format!("minecraft:{id}")
        };
        Some(Item::Plain { id, count })
    }

    pub fn text(&self) -> String {
        match self {
            Item::Plain { id, count } => format!("{id} {count}"),
            Item::Snbt(snbt) => snbt.clone(),
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Kit {
    /// Seconds between two uses; negative: once per player.
    pub delay: i64,
    pub items: Vec<Item>,
    /// Shown to the player who takes it; may hold placeholders.
    pub message: Option<String>,
}

impl Kit {
    fn read(table: &Table) -> Result<Kit, String> {
        let delay = match table.get("delay") {
            Some(value) => value.as_integer().ok_or("delay must be a whole number")?,
            None => 0,
        };
        let entries = table
            .get("items")
            .and_then(Value::as_array)
            .ok_or("items must be a list")?;
        let items = entries
            .iter()
            .map(|entry| {
                entry
                    .as_str()
                    .and_then(Item::parse)
                    .ok_or_else(|| format!("unreadable item {entry}"))
            })
            .collect::<Result<Vec<_>, _>>()?;
        if items.is_empty() {
            return Err("items is empty".to_owned());
        }
        let message = table.get("message").and_then(Value::as_str);
        Ok(Kit {
            delay,
            items,
            message: message.map(str::to_owned),
        })
    }

    /// One kit as `/createkit` stores it.
    pub fn parse(text: &str) -> Result<Kit, String> {
        Kit::read(&text.parse::<Table>().map_err(|e| e.to_string())?)
    }

    pub fn write(&self) -> String {
        let mut table = Table::new();
        table.insert("delay".to_owned(), Value::Integer(self.delay));
        let items = self.items.iter().map(|i| Value::String(i.text()));
        table.insert("items".to_owned(), Value::Array(items.collect()));
        if let Some(message) = &self.message {
            table.insert("message".to_owned(), Value::String(message.clone()));
        }
        table.to_string()
    }
}

/// The kits of `kits.toml` and what is wrong with the ones left out.
pub fn read_file(text: &str) -> Result<(BTreeMap<String, Kit>, Vec<String>), String> {
    let file: Table = text.parse().map_err(|e: toml::de::Error| e.to_string())?;
    let mut kits = BTreeMap::new();
    let mut problems = Vec::new();
    let Some(entries) = file.get("kits").and_then(Value::as_table) else {
        return Ok((kits, problems));
    };
    for (raw, entry) in entries {
        let Some(name) = places::name(raw) else {
            problems.push(format!("kit \"{raw}\": the name is not usable"));
            continue;
        };
        match entry
            .as_table()
            .ok_or_else(|| "not a table".to_owned())
            .and_then(Kit::read)
        {
            Ok(kit) => {
                kits.insert(name, kit);
            }
            Err(e) => problems.push(format!("kit \"{raw}\": {e}")),
        }
    }
    Ok((kits, problems))
}

/// Where a player's data keeps when they took a kit. A kit created again after it was
/// deleted has a new generation, so what was taken before does not count for it.
pub fn data_key(name: &str, generation: u64) -> String {
    match generation {
        0 => format!("soulbasics:kit_{name}"),
        // No kit name holds a point.
        n => format!("soulbasics:kit_{name}.{n}"),
    }
}

/// The generation a kit has after it is saved over `stored`; a deleted kit is stored empty.
pub fn generation_after(stored: Option<&str>, generation: u64) -> u64 {
    match stored {
        Some("") => generation.saturating_add(1),
        _ => generation,
    }
}

/// The stacks of `count` items with `max` to a stack.
pub fn stacks(count: u32, max: u32) -> Vec<u32> {
    let max = max.max(1);
    let mut left = count;
    let mut out = Vec::new();
    while left > 0 {
        let part = left.min(max);
        out.push(part);
        left -= part;
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn items() {
        let bread = Item::Plain {
            id: "minecraft:bread".to_owned(),
            count: 16,
        };
        assert_eq!(Item::parse("bread 16"), Some(bread.clone()));
        assert_eq!(Item::parse("minecraft:bread 16"), Some(bread));
        assert!(matches!(Item::parse("{id:\"x\"}"), Some(Item::Snbt(_))));
        for bad in ["", "bread 0", "bread -1", "bread 2305", "bread 1 name:x"] {
            assert_eq!(Item::parse(bad), None, "{bad}");
        }
    }

    #[test]
    fn a_stored_kit_reads_back() {
        let kit = Kit {
            delay: -1,
            items: vec![
                Item::Plain {
                    id: "minecraft:apple".to_owned(),
                    count: 2,
                },
                Item::Snbt("{id:\"minecraft:stick\",count:1,a:'\"quoted\"\\n'}".to_owned()),
            ],
            message: Some("Enjoy".to_owned()),
        };
        assert_eq!(Kit::parse(&kit.write()), Ok(kit));
    }

    #[test]
    fn a_broken_kit_does_not_take_the_others() {
        let file = "[kits.Good]\ndelay = 5\nitems = [\"apple\"]\n\
                    [kits.empty]\nitems = []\n[kits.\"a b\"]\nitems = [\"apple\"]";
        let (kits, problems) = read_file(file).unwrap();
        assert_eq!(kits.keys().collect::<Vec<_>>(), ["good"]);
        assert_eq!(problems.len(), 2);
        assert!(read_file("kits =").is_err());
    }

    #[test]
    fn a_kit_created_again_is_a_new_one() {
        assert_eq!(data_key("a", 0), "soulbasics:kit_a");
        assert_eq!(data_key("a", 2), "soulbasics:kit_a.2");
        // New, or changed while it exists: the same kit.
        assert_eq!(generation_after(None, 0), 0);
        assert_eq!(generation_after(Some("delay = 1"), 3), 3);
        assert_eq!(generation_after(Some(""), 0), 1);
        assert_eq!(generation_after(Some(""), 3), 4);
    }

    #[test]
    fn stacks_split() {
        assert_eq!(stacks(130, 64), [64, 64, 2]);
        assert_eq!(stacks(3, 1), [1, 1, 1]);
    }
}
