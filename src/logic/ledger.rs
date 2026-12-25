//! Accounts. Every function checks first and returns the changes to write; nothing changes
//! when it refuses, and both sides of a transfer are in one change set.
//!
//! A balance is the covered money under the account's key plus its open credits
//! ([`credits`]). Only covered money is taken for a purchase or a payment.

use super::credits;
use super::journal::{Change, Table};
use super::money::Cents;

const MONEY: &str = "money/";
const NAME: &str = "name/";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Refused {
    NoAccount,
    Insufficient,
    /// The balance would pass the limit.
    Limit,
    /// A negative amount.
    Invalid,
    /// Enough on the account, but part of it is still open.
    Pending,
}

fn key(id: &str) -> String {
    format!("{MONEY}{id}")
}

pub fn covered(table: &Table, id: &str) -> Option<Cents> {
    table.get(&key(id))?.parse().ok()
}

pub fn balance(table: &Table, id: &str) -> Option<Cents> {
    Some(covered(table, id)?.saturating_add(credits::total(table, id)))
}

fn existing(table: &Table, id: &str) -> Result<Cents, Refused> {
    balance(table, id).ok_or(Refused::NoAccount)
}

fn write(id: &str, cents: Cents) -> Change {
    (key(id), Some(cents.to_string()))
}

/// Creates the account and keeps the player's name current; empty when nothing changes.
pub fn open(table: &Table, id: &str, name: Option<&str>, starting: Cents) -> Vec<Change> {
    let mut changes = Vec::new();
    // An account that cannot be read is left alone rather than reset.
    if !table.contains_key(&key(id)) {
        changes.push(write(id, starting));
    }
    let name_key = format!("{NAME}{id}");
    if let Some(name) = name {
        if table.get(&name_key).map(String::as_str) != Some(name) {
            changes.push((name_key, Some(name.to_owned())));
        }
        // A name belongs to one player: who had it before has renamed since.
        changes.extend(
            holders(table, name)
                .filter(|&other| other != id)
                .map(|other| (format!("{NAME}{other}"), None)),
        );
    }
    changes
}

/// Adds to the covered money, without any rule.
pub fn add(table: &Table, id: &str, amount: Cents) -> Change {
    write(id, covered(table, id).unwrap_or(0).saturating_add(amount))
}

pub fn deposit(table: &Table, id: &str, amount: Cents, max: Cents) -> Result<Change, Refused> {
    if amount < 0 {
        return Err(Refused::Invalid);
    }
    existing(table, id)?
        .checked_add(amount)
        .filter(|&after| after <= max)
        .ok_or(Refused::Limit)?;
    Ok(add(table, id, amount))
}

/// Takes covered money.
pub fn withdraw(table: &Table, id: &str, amount: Cents) -> Result<Change, Refused> {
    if amount < 0 {
        return Err(Refused::Invalid);
    }
    let total = existing(table, id)?;
    let covered = covered(table, id).unwrap_or(0);
    if total < amount {
        return Err(Refused::Insufficient);
    }
    if covered < amount {
        return Err(Refused::Pending);
    }
    Ok(write(id, covered - amount))
}

/// Takes money as an administrator does: covered money first, then the newest open credits.
pub fn take(table: &Table, id: &str, amount: Cents) -> Result<Vec<Change>, Refused> {
    if amount < 0 {
        return Err(Refused::Invalid);
    }
    if existing(table, id)? < amount {
        return Err(Refused::Insufficient);
    }
    let covered = covered(table, id).unwrap_or(0);
    let mut left = amount - amount.min(covered);
    let mut changes = vec![write(id, covered - amount.min(covered))];
    for (number, cents) in credits::of(table, id).into_iter().rev() {
        if left == 0 {
            break;
        }
        changes.push(credits::change(id, number, cents - left.min(cents)));
        left -= left.min(cents);
    }
    Ok(changes)
}

/// Moves covered money; paying oneself changes nothing and needs the money all the same.
pub fn transfer(
    table: &Table,
    from: &str,
    to: &str,
    amount: Cents,
    max: Cents,
) -> Result<Vec<Change>, Refused> {
    let take = withdraw(table, from, amount)?;
    if from == to {
        return Ok(Vec::new());
    }
    Ok(vec![take, deposit(table, to, amount, max)?])
}

/// Replaces the whole balance, open credits included.
pub fn set(table: &Table, id: &str, amount: Cents, max: Cents) -> Result<Vec<Change>, Refused> {
    existing(table, id)?;
    if amount < 0 {
        return Err(Refused::Invalid);
    }
    if amount > max {
        return Err(Refused::Limit);
    }
    let mut changes = vec![write(id, amount)];
    let open = credits::of(table, id).into_iter();
    changes.extend(open.map(|(number, _)| credits::change(id, number, 0)));
    Ok(changes)
}

/// What an administrator does with a balance.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Admin {
    Give,
    Take,
    Set,
}

/// What `/eco` writes: opens the account if there is none and changes the balance, in one change
/// set, so that a refusal changes nothing at all. The balance before, and the changes.
pub fn administer(
    table: &Table,
    id: &str,
    name: &str,
    what: Admin,
    cents: Cents,
    max: Cents,
    starting: Cents,
) -> Result<(Cents, Vec<Change>), Refused> {
    let mut changes = open(table, id, Some(name), starting);
    let new;
    // The rules see the account as it will be once it is open.
    let seen = if table.contains_key(&key(id)) {
        table
    } else {
        new = Table::from([(key(id), starting.to_string())]);
        &new
    };
    let before = existing(seen, id)?;
    changes.extend(match what {
        Admin::Give => vec![deposit(seen, id, cents, max)?],
        Admin::Take => take(seen, id, cents)?,
        Admin::Set => set(seen, id, cents, max)?,
    });
    Ok((before, changes))
}

pub fn name<'a>(table: &'a Table, id: &str) -> Option<&'a str> {
    table.get(&format!("{NAME}{id}")).map(String::as_str)
}

/// The ids stored with this name, whatever its case.
fn holders<'a>(table: &'a Table, name: &str) -> impl Iterator<Item = &'a str> {
    range(table, NAME)
        .filter(move |(_, known)| known.eq_ignore_ascii_case(name))
        .map(|(id, _)| id)
}

/// The id of the player with this name. `None` when two accounts carry it (data of an
/// earlier version): then only the server knows whose it is.
pub fn find<'a>(table: &'a Table, name: &str) -> Option<&'a str> {
    let mut all = holders(table, name);
    let first = all.next()?;
    all.next().is_none().then_some(first)
}

/// The entries below a prefix, without it.
pub fn range<'a>(table: &'a Table, prefix: &'a str) -> impl Iterator<Item = (&'a str, &'a str)> {
    table
        .range(prefix.to_owned()..)
        .map_while(move |(key, value)| Some((key.strip_prefix(prefix)?, value.as_str())))
}

/// Every account by name, or by the start of its id when the name is not known.
pub fn balances(table: &Table) -> Vec<(String, Cents)> {
    let open = credits::totals(table);
    range(table, MONEY)
        .filter_map(|(id, cents)| {
            let short = id.get(..8).unwrap_or(id);
            let covered: Cents = cents.parse().ok()?;
            Some((
                name(table, id).unwrap_or(short).to_owned(),
                covered.saturating_add(open.get(id).copied().unwrap_or(0)),
            ))
        })
        .collect()
}

/// Richest first; equal balances by name. Kept apart from reading, which holds the lock.
pub fn rank(all: &mut [(String, Cents)]) {
    all.sort_by(|a, b| b.1.cmp(&a.1).then_with(|| a.0.cmp(&b.0)));
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::logic::journal::apply;

    #[test]
    fn a_refused_administration_opens_no_account() {
        let table = Table::new();
        let refused = administer(&table, "a", "Ann", Admin::Take, 600, 10_000, 500);
        assert_eq!(refused, Err(Refused::Insufficient));
        for (what, after) in [(Admin::Take, 200), (Admin::Give, 800), (Admin::Set, 300)] {
            let (before, changes) = administer(&table, "a", "Ann", what, 300, 10_000, 500).unwrap();
            assert_eq!(before, 500);
            let mut table = Table::new();
            apply(&mut table, &changes);
            assert_eq!(balance(&table, "a"), Some(after), "{what:?}");
            assert_eq!(name(&table, "a"), Some("Ann"));
        }
    }

    const MAX: Cents = 10_000;

    fn accounts() -> Table {
        let mut table = Table::new();
        let opened = open(&table, "a", Some("Ann"), 1000);
        apply(&mut table, &opened);
        let opened = open(&table, "b", Some("bob"), 0);
        apply(&mut table, &opened);
        table
    }

    fn top(table: &Table) -> Vec<(String, Cents)> {
        let mut all = balances(table);
        rank(&mut all);
        all
    }

    fn total(table: &Table) -> Cents {
        top(table).iter().map(|(_, cents)| cents).sum()
    }

    #[test]
    fn opening_twice_keeps_the_balance() {
        let table = accounts();
        assert!(open(&table, "a", Some("Ann"), 5).is_empty());
        let renamed = open(&table, "a", Some("Anna"), 5);
        assert_eq!(renamed.len(), 1);
        assert_eq!(renamed[0].0, "name/a");
    }

    #[test]
    fn transfers_keep_the_sum_and_refuse_without_changes() {
        let mut table = accounts();
        let changes = transfer(&table, "a", "b", 600, MAX).unwrap();
        assert_eq!(changes.len(), 2);
        apply(&mut table, &changes);
        assert_eq!(balance(&table, "a"), Some(400));
        assert_eq!(balance(&table, "b"), Some(600));
        assert_eq!(total(&table), 1000);
        // The same payment a second time is checked against the new balance.
        assert_eq!(
            transfer(&table, "a", "b", 600, MAX),
            Err(Refused::Insufficient)
        );
        assert_eq!(transfer(&table, "a", "x", 1, MAX), Err(Refused::NoAccount));
        assert_eq!(transfer(&table, "a", "b", -1, MAX), Err(Refused::Invalid));
        assert_eq!(transfer(&table, "b", "a", 600, 900), Err(Refused::Limit));
        assert_eq!(transfer(&table, "a", "a", 100, MAX), Ok(Vec::new()));
        assert_eq!(
            transfer(&table, "a", "a", 401, MAX),
            Err(Refused::Insufficient)
        );
    }

    #[test]
    fn limits() {
        let table = accounts();
        assert_eq!(deposit(&table, "a", 9001, MAX), Err(Refused::Limit));
        assert_eq!(deposit(&table, "a", i64::MAX, MAX), Err(Refused::Limit));
        assert_eq!(withdraw(&table, "a", 1001), Err(Refused::Insufficient));
        assert_eq!(set(&table, "a", -1, MAX), Err(Refused::Invalid));
        assert_eq!(set(&table, "x", 1, MAX), Err(Refused::NoAccount));
        assert!(set(&table, "a", MAX, MAX).is_ok());
    }

    #[test]
    fn set_and_take_reach_open_credits() {
        let mut table = accounts();
        for now in [1, 2] {
            let changes = credits::give(&table, "a", 300, MAX, now).unwrap();
            apply(&mut table, &changes);
        }
        assert_eq!(total(&table), 1600);
        let taken = take(&table, "a", 1400).unwrap();
        apply(&mut table, &taken);
        assert_eq!(credits::of(&table, "a"), [(1, 200)]);
        assert_eq!(covered(&table, "a"), Some(0));
        assert_eq!(take(&table, "a", 201), Err(Refused::Insufficient));
        let changes = set(&table, "a", 50, MAX).unwrap();
        apply(&mut table, &changes);
        assert_eq!(balance(&table, "a"), Some(50));
        assert!(credits::of(&table, "a").is_empty());
    }

    #[test]
    fn top_and_names() {
        let mut table = accounts();
        let opened = open(&table, "c", None, 1000);
        apply(&mut table, &opened);
        let names: Vec<_> = top(&table).into_iter().map(|(name, _)| name).collect();
        assert_eq!(names, ["Ann", "c", "bob"]);
        assert_eq!(find(&table, "BOB"), Some("b"));
        assert_eq!(find(&table, "nobody"), None);
    }

    #[test]
    fn a_reused_name_belongs_to_its_new_player() {
        let mut table = accounts();
        let opened = open(&table, "c", Some("ANN"), 0);
        apply(&mut table, &opened);
        assert_eq!(find(&table, "Ann"), Some("c"));
        assert_eq!(name(&table, "a"), None);
        assert_eq!(balance(&table, "a"), Some(1000));
    }

    #[test]
    fn a_name_stored_twice_is_nobodys_until_its_player_returns() {
        let mut table = accounts();
        table.insert("name/b".to_owned(), "Ann".to_owned());
        assert_eq!(find(&table, "ann"), None);
        // The owner joins with an unchanged name; the other entry goes.
        let opened = open(&table, "b", Some("Ann"), 0);
        assert_eq!(opened, [("name/a".to_owned(), None)]);
        apply(&mut table, &opened);
        assert_eq!(find(&table, "ann"), Some("b"));
    }
}
