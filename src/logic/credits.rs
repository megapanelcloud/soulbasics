//! Money that counts but may not be passed on yet. What another plugin gives an online player
//! is "open" under a number until the player's saved data shows that number: that save also
//! shows the items the money was given for as gone.

use std::collections::{BTreeMap, BTreeSet};

use super::journal::{Change, Table};
use super::ledger::{self, Refused};
use super::money::Cents;

const OPEN: &str = "open/";
/// The last number given out.
const LAST: &str = "credit-number";
/// The server process that wrote the data last.
const PROCESS: &str = "process";
/// Credits up to this number are from before the server last started.
const BEFORE_START: &str = "credits-before-start";

/// Zero-padded, so that the keys of an account are in the order of their numbers.
fn key(id: &str, number: u64) -> String {
    format!("{OPEN}{id}/{number:020}")
}

/// Writes what is left of a credit; nothing left removes it.
pub fn change(id: &str, number: u64, cents: Cents) -> Change {
    (key(id, number), (cents > 0).then(|| cents.to_string()))
}

/// The open credits of an account, oldest first: number and amount.
pub fn of(table: &Table, id: &str) -> Vec<(u64, Cents)> {
    ledger::range(table, &format!("{OPEN}{id}/"))
        .filter_map(|(number, cents)| Some((number.parse().ok()?, cents.parse().ok()?)))
        .collect()
}

pub fn total(table: &Table, id: &str) -> Cents {
    of(table, id)
        .iter()
        .fold(0, |sum: Cents, (_, cents)| sum.saturating_add(*cents))
}

/// The open sum of every account that has one.
pub fn totals(table: &Table) -> BTreeMap<&str, Cents> {
    let mut totals = BTreeMap::new();
    for (rest, cents) in ledger::range(table, OPEN) {
        if let (Some((id, _)), Ok(cents)) = (rest.split_once('/'), cents.parse::<Cents>()) {
            let sum: &mut Cents = totals.entry(id).or_default();
            *sum = sum.saturating_add(cents);
        }
    }
    totals
}

/// The accounts with open credits.
pub fn accounts(table: &Table) -> BTreeSet<String> {
    totals(table).into_keys().map(str::to_owned).collect()
}

fn stored(table: &Table, key: &str) -> u64 {
    table.get(key).and_then(|v| v.parse().ok()).unwrap_or(0)
}

/// Adds an open credit. The number is at least `now` (milliseconds since 1970), so that it
/// stays above the numbers on the players even when the data file is lost.
pub fn give(
    table: &Table,
    id: &str,
    amount: Cents,
    max: Cents,
    now: u64,
) -> Result<Vec<Change>, Refused> {
    // The same rules as for money given at once.
    ledger::deposit(table, id, amount, max)?;
    if amount == 0 {
        return Ok(Vec::new());
    }
    let number = now.max(stored(table, LAST).saturating_add(1));
    Ok(vec![
        change(id, number, amount),
        (LAST.to_owned(), Some(number.to_string())),
    ])
}

/// Where a player is when another plugin gives them money.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Presence {
    Playing,
    /// Between leaving and the next join.
    Leaving,
    Away,
}

/// Money from another plugin. A playing player's is open. A leaving or absent player's counts
/// at once: no later save would carry its number, and the next restart would drop it.
pub fn receive(
    table: &Table,
    id: &str,
    amount: Cents,
    max: Cents,
    now: u64,
    presence: Presence,
) -> Result<Vec<Change>, Refused> {
    match presence {
        Presence::Playing => give(table, id, amount, max, now),
        Presence::Leaving | Presence::Away => Ok(vec![ledger::deposit(table, id, amount, max)?]),
    }
}

/// Remembers which server process runs. In a new one, the credits open now are from before
/// the restart; a reload of the plugin changes nothing.
pub fn started(table: &Table, process: &str) -> Vec<Change> {
    if table.get(PROCESS).map(String::as_str) == Some(process) {
        return Vec::new();
    }
    vec![
        (PROCESS.to_owned(), Some(process.to_owned())),
        (
            BEFORE_START.to_owned(),
            Some(stored(table, LAST).to_string()),
        ),
    ]
}

/// The number to put on the player before saving them: the newest open credit. `None` without
/// one, and while a credit from before the start is undecided, as a newer number on the player
/// would confirm it too.
pub fn markable(table: &Table, id: &str) -> Option<u64> {
    let before = stored(table, BEFORE_START);
    let open = of(table, id);
    let (oldest, newest) = (open.first()?.0, open.last()?.0);
    (oldest > before).then_some(newest)
}

/// What a player's saved data decides.
#[derive(Debug, Default, PartialEq, Eq)]
pub struct Settled {
    pub changes: Vec<Change>,
    /// Money the saved data does not know; a sale behind it did not happen for the player.
    pub undone: Cents,
}

/// Decides the open credits of an account by the number its saved data holds (0 for none).
/// Credits up to it are paid out. Those above it from before the start are dropped, the
/// others wait for the next save.
pub fn settle(table: &Table, id: &str, saved: u64) -> Settled {
    let before = stored(table, BEFORE_START);
    let mut settled = Settled::default();
    let mut paid: Cents = 0;
    for (number, cents) in of(table, id) {
        if number <= saved {
            paid = paid.saturating_add(cents);
        } else if number <= before {
            settled.undone = settled.undone.saturating_add(cents);
        } else {
            continue;
        }
        settled.changes.push(change(id, number, 0));
    }
    if paid > 0 {
        settled.changes.push(ledger::add(table, id, paid));
    }
    settled
}

/// Rounds of the watch, one every two ticks.
const SECOND: u32 = 10;
/// The longest between two looks at a file that cannot be read, in rounds.
const SLOWEST: u32 = 30 * SECOND;
/// Rounds of two ticks in which an account is looked at every time.
const QUICK: u32 = 20;

/// How long no further money must have come before an overtaken file is written again.
const QUIET: u64 = 75;
/// The shortest time between two such writes, so that steady payments stay paced.
const AGAIN: u64 = 1000;
/// How far a file's time may lag behind the clock the numbers come from.
const COARSE: u64 = 10;
/// Rounds still looked at every time after something was decided or a file was overtaken.
const SETTLE: u32 = 4;

/// The oldest open credit a file with this number does not show, and the newest one. `None`
/// without one, or while the newest may not be put on the player ([`markable`]).
pub fn unshown(table: &Table, id: &str, saved: u64) -> Option<(u64, u64)> {
    let newest = markable(table, id)?;
    let oldest = of(table, id)
        .into_iter()
        .find(|(number, _)| *number > saved)?
        .0;
    Some((oldest, newest))
}

/// What a player's file says about itself: the number it holds and when it was written.
#[derive(Clone, Copy, Debug)]
pub struct PlayerFile {
    pub number: u64,
    pub written: u64,
}

/// An account with open credits that is waiting for its player's file.
#[derive(Debug, Default)]
pub struct Waiting {
    /// Rounds without anything decided, counted on from `QUICK` once something was.
    rounds: u32,
    /// Rounds left to look every time, as the file was just written.
    eager: u32,
    /// The number and time of the last write asked for because a file was overtaken.
    repaired: Option<(u64, u64)>,
    /// Rounds between two looks while the file cannot be read; 0 while it can.
    backoff: u32,
    /// Rounds left until the next of those looks.
    pause: u32,
}

/// What a round does with a waiting account.
#[derive(Debug, PartialEq, Eq)]
pub struct Due {
    pub rounds: u32,
    pub look: bool,
    pub save: bool,
    /// Time to say that the money is still open.
    pub tell: bool,
}

impl Waiting {
    /// Often at first and after a write, then every second, and a new save every five. A file
    /// that cannot be read is asked for less and less often: the server logs every such try.
    pub fn round(&mut self) -> Due {
        let rounds = self.rounds;
        self.rounds = rounds.wrapping_add(1);
        // After ten seconds, and then once a minute.
        let tell = rounds % 600 == 100;
        self.pause = self.pause.saturating_sub(1);
        let look = match self.backoff {
            0 => rounds < QUICK || rounds.is_multiple_of(10) || self.eager > 0,
            _ => self.pause == 0 || tell,
        };
        self.eager = self.eager.saturating_sub(1);
        let save = rounds > 0 && rounds.is_multiple_of(50);
        Due {
            rounds,
            look,
            save,
            tell,
        }
    }

    /// Whether the file could be read at the last look. After failures in a row the looks are
    /// 1, 2, 4 and so on seconds apart, at most 30.
    pub fn looked(&mut self, readable: bool) {
        self.backoff = match readable {
            true => 0,
            false => self.backoff.saturating_mul(2).clamp(SECOND, SLOWEST),
        };
        self.pause = self.backoff;
    }

    pub fn written(&mut self) {
        self.eager = QUICK;
    }

    /// The file decided something. What stays open waits for a later write, which is no
    /// reason to look often or to warn.
    pub fn progressed(&mut self) {
        self.rounds = QUICK;
        self.eager = self.eager.min(SETTLE);
    }

    /// The server writes a player's file on its own too, so a write can take sold items along
    /// without their number. Whether to write it again now: it is younger than a credit it
    /// does not show ([`unshown`]), and no further money has come for a moment.
    pub fn overtaken(&mut self, unshown: (u64, u64), written: u64, now: u64) -> bool {
        let (oldest, newest) = unshown;
        if oldest > written.saturating_add(COARSE) {
            return false;
        }
        if self
            .repaired
            .is_some_and(|(number, at)| number >= newest || now < at.saturating_add(AGAIN))
        {
            return false;
        }
        if now < newest.saturating_add(QUIET) {
            self.eager = self.eager.max(SETTLE);
            return false;
        }
        self.repaired = Some((newest, now));
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::logic::journal::apply;

    const MAX: Cents = 10_000;

    fn run(table: &mut Table, changes: Vec<Change>) {
        apply(table, &changes);
    }

    fn accounts_with(money: Cents) -> Table {
        let mut table = Table::new();
        let opened = ledger::open(&table, "a", Some("Ann"), money);
        run(&mut table, opened);
        let opened = ledger::open(&table, "b", Some("Ben"), 0);
        run(&mut table, opened);
        table
    }

    fn sell(table: &mut Table, id: &str, amount: Cents, now: u64) {
        let changes = give(table, id, amount, MAX, now).unwrap();
        run(table, changes);
    }

    #[test]
    fn money_for_a_leaving_player_counts_at_once() {
        // No save after the leave step carries a new number, so an open credit would be
        // dropped at the next restart.
        for presence in [Presence::Leaving, Presence::Away] {
            let mut table = accounts_with(0);
            let changes = receive(&table, "a", 100, MAX, 1, presence).unwrap();
            run(&mut table, changes);
            assert!(of(&table, "a").is_empty());
            assert_eq!(ledger::covered(&table, "a"), Some(100));
        }
    }

    #[test]
    fn a_gift_counts_but_cannot_be_passed_on() {
        let mut table = accounts_with(100);
        sell(&mut table, "a", 500, 1000);
        assert_eq!(ledger::balance(&table, "a"), Some(600));
        assert_eq!(ledger::covered(&table, "a"), Some(100));
        assert_eq!(
            ledger::transfer(&table, "a", "b", 101, MAX),
            Err(Refused::Pending)
        );
        assert_eq!(ledger::withdraw(&table, "a", 101), Err(Refused::Pending));
        assert_eq!(
            ledger::withdraw(&table, "a", 601),
            Err(Refused::Insufficient)
        );
        let paid = ledger::transfer(&table, "a", "b", 100, MAX).unwrap();
        run(&mut table, paid);
        assert_eq!(ledger::balance(&table, "a"), Some(500));
        assert_eq!(ledger::covered(&table, "a"), Some(0));
    }

    #[test]
    fn numbers_grow_and_follow_the_clock() {
        let mut table = accounts_with(0);
        sell(&mut table, "a", 1, 1000);
        sell(&mut table, "a", 2, 1000);
        sell(&mut table, "b", 3, 5000);
        // A clock set back does not give a number twice.
        sell(&mut table, "a", 4, 10);
        assert_eq!(of(&table, "a"), [(1000, 1), (1001, 2), (5001, 4)]);
        assert_eq!(markable(&table, "a"), Some(5001));
        assert_eq!(markable(&table, "b"), Some(5000));
        assert_eq!(accounts(&table), BTreeSet::from(["a".into(), "b".into()]));
    }

    #[test]
    fn saved_data_pays_out_up_to_its_number() {
        let mut table = accounts_with(100);
        sell(&mut table, "a", 10, 1000);
        sell(&mut table, "a", 20, 2000);
        assert_eq!(settle(&table, "a", 999), Settled::default());
        let settled = settle(&table, "a", 1000);
        assert_eq!(settled.undone, 0);
        run(&mut table, settled.changes);
        assert_eq!(ledger::covered(&table, "a"), Some(110));
        assert_eq!(ledger::balance(&table, "a"), Some(130));
        let settled = settle(&table, "a", 2000);
        run(&mut table, settled.changes);
        assert_eq!(ledger::covered(&table, "a"), Some(130));
        assert!(of(&table, "a").is_empty());
    }

    #[test]
    fn after_a_restart_an_unsaved_sale_is_undone() {
        let mut table = accounts_with(100);
        let changes = started(&table, "first");
        run(&mut table, changes);
        sell(&mut table, "a", 10, 1000);
        sell(&mut table, "a", 20, 2000);
        // A reload keeps both waiting.
        assert!(started(&table, "first").is_empty());
        assert_eq!(settle(&table, "a", 0), Settled::default());
        let changes = started(&table, "second");
        run(&mut table, changes);
        // A newer number on the player would confirm the old ones.
        sell(&mut table, "a", 40, 3000);
        assert_eq!(markable(&table, "a"), None);
        let settled = settle(&table, "a", 1000);
        assert_eq!(settled.undone, 20);
        run(&mut table, settled.changes);
        assert_eq!(ledger::covered(&table, "a"), Some(110));
        assert_eq!(of(&table, "a"), [(3000, 40)]);
        assert_eq!(markable(&table, "a"), Some(3000));
    }

    #[test]
    fn a_gift_keeps_the_limit_and_needs_an_account() {
        let mut table = accounts_with(MAX - 10);
        sell(&mut table, "a", 10, 1);
        assert_eq!(give(&table, "a", 1, MAX, 2), Err(Refused::Limit));
        assert_eq!(give(&table, "x", 1, MAX, 2), Err(Refused::NoAccount));
        assert_eq!(give(&table, "b", -1, MAX, 2), Err(Refused::Invalid));
        assert_eq!(give(&table, "b", 0, MAX, 2), Ok(Vec::new()));
    }

    #[test]
    fn waiting_accounts_are_looked_at_less_often() {
        let mut waiting = Waiting::default();
        let rounds: Vec<Due> = (0..=50).map(|_| waiting.round()).collect();
        let due = |n: usize| (rounds[n].look, rounds[n].save);
        assert_eq!(due(0), (true, false));
        assert_eq!(due(19), (true, false));
        assert_eq!(due(21), (false, false));
        assert_eq!(due(30), (true, false));
        assert_eq!(due(50), (true, true));
        // A write makes the next rounds look each time again.
        waiting.written();
        assert!((0..QUICK).all(|_| waiting.round().look));
        assert!(!waiting.round().look);
    }

    #[test]
    fn a_file_that_cannot_be_read_is_asked_for_less_often() {
        let mut waiting = Waiting::default();
        let mut looks = Vec::new();
        for round in 0..1500_u32 {
            if waiting.round().look {
                looks.push(round);
                waiting.looked(false);
            }
            // Writes make no difference while the file stays unreadable.
            if round % 50 == 0 {
                waiting.written();
            }
        }
        assert_eq!(looks[..6], [0, 10, 30, 70, 100, 260]);
        // Half a minute apart in the end.
        assert_eq!(looks[looks.len() - 2..], [1000, 1300]);
        waiting.looked(true);
        waiting.written();
        assert!((0..QUICK).all(|_| waiting.round().look));
    }

    #[test]
    fn a_file_written_without_a_number_is_written_again() {
        let mut waiting = Waiting::default();
        // The file is older than the money: the items are still in it.
        assert!(!waiting.overtaken((5000, 5000), 4500, 6000));
        // Younger than the first of two sales, but more money may be on its way.
        assert!(!waiting.overtaken((5000, 5300), 5050, 5310));
        assert!(waiting.overtaken((5000, 5300), 5050, 5400));
        assert!(!waiting.overtaken((5000, 5300), 5050, 7000));
        // Not more than once a second.
        assert!(!waiting.overtaken((5500, 5500), 5550, 5900));
        assert!(waiting.overtaken((5500, 5500), 5550, 6400));
    }

    #[test]
    fn a_file_is_compared_with_the_oldest_credit_it_lacks() {
        let mut table = accounts_with(0);
        sell(&mut table, "a", 1, 1000);
        sell(&mut table, "a", 2, 2000);
        sell(&mut table, "a", 3, 3000);
        assert_eq!(unshown(&table, "a", 1000), Some((2000, 3000)));
        assert_eq!(unshown(&table, "a", 3000), None);
        assert_eq!(unshown(&table, "b", 0), None);
    }

    #[test]
    fn an_account_fed_all_the_time_is_not_taken_for_stuck() {
        let mut waiting = Waiting::default();
        for _ in 0..1000 {
            waiting.written();
            waiting.round();
            waiting.progressed();
            for _ in 0..9 {
                assert!(waiting.round().rounds < 50);
            }
        }
    }
}
