//! `config.toml` read into checked values; a wrong value keeps its default and is reported.

use toml::{Table, Value};

use super::money::{self, Cents, MAX_LIMIT};

#[derive(Clone, Debug, PartialEq)]
pub struct Settings {
    pub starting_balance: Cents,
    pub max_balance: Cents,
    pub minimum_pay: Cents,
    pub currency_symbol: String,
    pub symbol_suffix: bool,
    pub currency_name: String,
    pub currency_name_plural: String,
    pub baltop_size: usize,
    pub warmup: u64,
    pub cooldown: u64,
    pub invulnerability: u64,
    pub safe_teleport: bool,
    pub request_lifetime: u64,
    pub request_limit: usize,
    pub spawn_if_no_home: bool,
    /// Home limit groups: name and count.
    pub home_limits: Vec<(String, u32)>,
    pub per_warp_permission: bool,
}

impl Default for Settings {
    fn default() -> Self {
        Settings {
            starting_balance: 0,
            max_balance: MAX_LIMIT,
            minimum_pay: 1,
            currency_symbol: "$".to_owned(),
            symbol_suffix: false,
            currency_name: "Dollar".to_owned(),
            currency_name_plural: "Dollars".to_owned(),
            baltop_size: 10,
            warmup: 0,
            cooldown: 0,
            invulnerability: 4,
            safe_teleport: true,
            request_lifetime: 120,
            request_limit: 5,
            spawn_if_no_home: true,
            home_limits: vec![
                ("default".to_owned(), 3),
                ("vip".to_owned(), 5),
                ("staff".to_owned(), 10),
            ],
            per_warp_permission: false,
        }
    }
}

struct Reader<'a> {
    table: &'a Table,
    problems: Vec<String>,
}

impl Reader<'_> {
    /// Reads `[section] key` into `into`, if `parse` accepts what is there.
    fn read<T>(
        &mut self,
        section: &str,
        key: &str,
        into: &mut T,
        parse: impl Fn(&Value) -> Option<T>,
    ) {
        let Some(value) = self.table.get(section).and_then(|s| s.get(key)) else {
            return;
        };
        match parse(value) {
            Some(parsed) => *into = parsed,
            None => self
                .problems
                .push(format!("[{section}] {key}: {value} is not usable")),
        }
    }
}

/// An amount written as `"12.50"` or `12`; decimals are only read from text.
fn amount(value: &Value) -> Option<Cents> {
    match value {
        Value::String(text) => money::parse(text),
        Value::Integer(n) => money::parse(&n.to_string()),
        _ => None,
    }
}

fn number(value: &Value, most: u64) -> Option<u64> {
    u64::try_from(value.as_integer()?)
        .ok()
        .filter(|&n| n <= most)
}

fn size(value: &Value, most: u64) -> Option<usize> {
    usize::try_from(number(value, most).filter(|&n| n > 0)?).ok()
}

fn text(value: &Value) -> Option<String> {
    value.as_str().filter(|t| t.len() <= 32).map(str::to_owned)
}

pub fn read(file: &str) -> Result<(Settings, Vec<String>), String> {
    let table: Table = file.parse().map_err(|e: toml::de::Error| e.to_string())?;
    let mut settings = Settings::default();
    let s = &mut settings;
    let mut r = Reader {
        table: &table,
        problems: Vec::new(),
    };
    r.read("money", "starting-balance", &mut s.starting_balance, amount);
    r.read("money", "max-balance", &mut s.max_balance, amount);
    r.read("money", "minimum-pay", &mut s.minimum_pay, amount);
    r.read("money", "currency-symbol", &mut s.currency_symbol, text);
    r.read(
        "money",
        "symbol-suffix",
        &mut s.symbol_suffix,
        Value::as_bool,
    );
    r.read("money", "currency-name", &mut s.currency_name, text);
    r.read(
        "money",
        "currency-name-plural",
        &mut s.currency_name_plural,
        text,
    );
    r.read("money", "baltop-size", &mut s.baltop_size, |v| size(v, 50));
    let day = 86_400;
    r.read("teleport", "warmup", &mut s.warmup, |v| number(v, 3600));
    r.read("teleport", "cooldown", &mut s.cooldown, |v| number(v, day));
    r.read("teleport", "invulnerability", &mut s.invulnerability, |v| {
        number(v, 60)
    });
    r.read("teleport", "safety", &mut s.safe_teleport, Value::as_bool);
    r.read("tpa", "expires", &mut s.request_lifetime, |v| {
        number(v, day)
    });
    r.read("tpa", "max-requests", &mut s.request_limit, |v| {
        size(v, 100)
    });
    r.read(
        "homes",
        "spawn-if-no-home",
        &mut s.spawn_if_no_home,
        Value::as_bool,
    );
    r.read(
        "warps",
        "per-warp-permission",
        &mut s.per_warp_permission,
        Value::as_bool,
    );
    let mut problems = r.problems;
    if let Some(groups) = table.get("home-limits").and_then(Value::as_table) {
        s.home_limits.clear();
        for (group, count) in groups {
            let count = number(count, 10_000).and_then(|n| u32::try_from(n).ok());
            match (super::places::name(group), count) {
                (Some(group), Some(count)) => s.home_limits.push((group, count)),
                _ => problems.push(format!("[home-limits] {group} is not usable")),
            }
        }
    }
    if s.starting_balance > s.max_balance {
        problems.push("[money] starting-balance is above max-balance".to_owned());
        s.starting_balance = s.max_balance;
    }
    Ok((settings, problems))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_shipped_file_holds_the_defaults() {
        let (settings, problems) = read(include_str!("../../config.toml")).unwrap();
        assert_eq!(problems, Vec::<String>::new());
        let mut expected = Settings::default();
        // A TOML table has no order of its own.
        expected.home_limits.sort();
        let mut got = settings;
        got.home_limits.sort();
        assert_eq!(got, expected);
    }

    #[test]
    fn wrong_values_keep_the_default() {
        let file = "[money]\nstarting-balance = 1.5\nbaltop-size = 0\nminimum-pay = \"2.50\"\n\
                    [teleport]\nwarmup = -1\n[home-limits]\nbig = 4\nbad = \"x\"";
        let (settings, problems) = read(file).unwrap();
        assert_eq!(settings.starting_balance, 0);
        assert_eq!(settings.baltop_size, 10);
        assert_eq!(settings.minimum_pay, 250);
        assert_eq!(settings.home_limits, [("big".to_owned(), 4)]);
        assert_eq!(problems.len(), 4);
        assert!(read("[money").is_err());
    }
}
