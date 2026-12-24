//! How often a player's data file is written after other plugins moved their money. A series of
//! sales is written payment by payment; someone paid all the time, as by a jobs plugin, is
//! slowed down, as writing the whole file each time slows the server.

use std::collections::HashMap;
use std::time::{Duration, Instant};

/// Writes for money given that a player has in stock; each of those goes out on the next tick.
/// 40 covers two seconds of a sale on every tick, so that a series of sales is never held back.
pub const STOCK: u32 = 40;
/// How often one write comes back to the stock. With an empty stock this is the rate, so it is
/// one a second.
pub const REFILL: Duration = Duration::from_secs(1);
/// A write not on disk after this long is missing there. A younger one may just be on its way.
const SETTLED: Duration = Duration::from_millis(900);
const TICK: Duration = Duration::from_millis(50);

#[derive(Debug, Default)]
struct State {
    /// Writes missing from the stock, and since when the next one is on its way back.
    used: u32,
    since: Option<Instant>,
    /// A task that only puts the number on the player is on its way.
    marking: bool,
    /// A task for the next tick is on its way.
    queued: bool,
    /// A task for the next write back in stock is on its way.
    delayed: bool,
    /// Money moved since the last write.
    unsaved: bool,
    /// One of those moves does not wait for the stock.
    at_once: bool,
    /// A write for money already taken has not been seen on disk yet.
    unchecked: bool,
    /// A task that looks for it there is on its way.
    checking: bool,
    /// When the last write was asked for.
    written: Option<Instant>,
}

/// What a look for a write on disk found.
#[derive(Debug, PartialEq, Eq)]
pub enum Found {
    OnDisk,
    /// A newer write is on its way: to be looked at again.
    TooEarly,
    Missing,
}

/// What a task does now.
#[derive(Debug, PartialEq, Eq)]
pub enum Step {
    Save,
    /// Look again in this many ticks.
    Wait(u64),
    /// Written already, or another task will.
    Nothing,
}

#[derive(Debug, Default)]
pub struct Pace(HashMap<u128, State>);

impl Pace {
    /// Money of an online player moved. Whether a task for the next tick has to be started.
    pub fn moved(&mut self, player: u128, at_once: bool) -> bool {
        let state = self.0.entry(player).or_default();
        state.unsaved = true;
        state.at_once |= at_once;
        !std::mem::replace(&mut state.queued, true)
    }

    /// Whether a task has to be started that puts the number on the player at once.
    pub fn wants_mark(&mut self, player: u128) -> bool {
        !std::mem::replace(&mut self.0.entry(player).or_default().marking, true)
    }

    /// That task runs, or could not be started: money moved from now on needs another.
    pub fn mark_done(&mut self, player: u128) {
        if let Some(state) = self.0.get_mut(&player) {
            state.marking = false;
        }
    }

    /// The task for the next tick could not be started.
    pub fn not_queued(&mut self, player: u128) {
        if let Some(state) = self.0.get_mut(&player) {
            state.queued = false;
        }
    }

    /// The task for the next tick runs.
    pub fn next_tick(&mut self, player: u128, now: Instant) -> Step {
        let state = self.0.entry(player).or_default();
        state.queued = false;
        step(state, now)
    }

    /// The task that waited for the stock runs.
    pub fn pause_over(&mut self, player: u128, now: Instant) -> Step {
        let state = self.0.entry(player).or_default();
        state.delayed = false;
        step(state, now)
    }

    /// Whether a task has to be started that looks later whether a write for money already
    /// taken reached the disk.
    pub fn wants_check(&mut self, player: u128) -> bool {
        self.0
            .get_mut(&player)
            .is_some_and(|state| state.unchecked && !std::mem::replace(&mut state.checking, true))
    }

    /// That task runs.
    pub fn checked(&mut self, player: u128, on_disk: bool, now: Instant) -> Found {
        let state = self.0.entry(player).or_default();
        state.checking = false;
        let young = |at: Instant| now.saturating_duration_since(at) < SETTLED;
        if !on_disk && state.written.is_some_and(young) {
            return Found::TooEarly;
        }
        state.unchecked = false;
        if on_disk {
            Found::OnDisk
        } else {
            Found::Missing
        }
    }

    /// Forgets a player who left or joined; whether a write was still to come.
    pub fn forget(&mut self, player: u128) -> bool {
        self.0.remove(&player).is_some_and(|state| state.unsaved)
    }
}

impl State {
    fn refill(&mut self, now: Instant) {
        let Some(since) = self.since else { return };
        let passed = now.saturating_duration_since(since).as_millis() / REFILL.as_millis();
        let back = u32::try_from(passed).unwrap_or(u32::MAX).min(self.used);
        self.used -= back;
        self.since = (self.used > 0).then(|| since + REFILL * back);
    }
}

fn step(state: &mut State, now: Instant) -> Step {
    if !state.unsaved {
        return Step::Nothing;
    }
    state.refill(now);
    // Money already taken is written whatever the stock holds, and uses none of it.
    if !state.at_once {
        if state.used >= STOCK {
            if std::mem::replace(&mut state.delayed, true) {
                return Step::Nothing;
            }
            let left = state.since.map_or(Duration::ZERO, |since| {
                REFILL.saturating_sub(now.saturating_duration_since(since))
            });
            let ticks = left.as_millis().div_ceil(TICK.as_millis()).max(1);
            return Step::Wait(u64::try_from(ticks).unwrap_or(1));
        }
        state.used += 1;
        state.since.get_or_insert(now);
    }
    state.unchecked |= state.at_once;
    state.written = Some(now);
    state.unsaved = false;
    state.at_once = false;
    Step::Save
}

#[cfg(test)]
mod tests {
    use super::*;

    const MS: Duration = Duration::from_millis(1);

    /// One payment and the task of the next tick.
    fn pay(pace: &mut Pace, now: Instant) -> Step {
        pace.moved(1, false);
        pace.next_tick(1, now)
    }

    fn empty(pace: &mut Pace, now: Instant) {
        for _ in 0..STOCK {
            assert_eq!(pay(pace, now), Step::Save);
        }
    }

    #[test]
    fn payments_of_one_tick_share_a_write() {
        let (mut pace, now) = (Pace::default(), Instant::now());
        assert!(pace.moved(1, false));
        // Further payments in the same tick use the same task.
        assert!(!pace.moved(1, false));
        assert_eq!(pace.next_tick(1, now), Step::Save);
        assert!(pace.moved(1, false));
    }

    #[test]
    fn every_payment_after_a_mark_asks_for_another() {
        let mut pace = Pace::default();
        assert!(pace.wants_mark(1));
        assert!(!pace.wants_mark(1));
        pace.mark_done(1);
        assert!(pace.wants_mark(1));
        pace.forget(1);
        assert!(pace.wants_mark(1));
    }

    #[test]
    fn the_stock_writes_each_payment_and_then_holds_back() {
        let (mut pace, now) = (Pace::default(), Instant::now());
        empty(&mut pace, now);
        assert_eq!(pay(&mut pace, now + MS * 310), Step::Wait(14));
        assert_eq!(pay(&mut pace, now + MS * 400), Step::Nothing);
        assert_eq!(pace.pause_over(1, now + REFILL), Step::Save);
        // Another player has their own.
        pace.moved(2, false);
        assert_eq!(pace.next_tick(2, now + REFILL), Step::Save);
    }

    #[test]
    fn the_stock_fills_again_up_to_its_size() {
        let (mut pace, now) = (Pace::default(), Instant::now());
        empty(&mut pace, now);
        let later = now + REFILL * 3 + MS * 500;
        for _ in 0..3 {
            assert_eq!(pay(&mut pace, later), Step::Save);
        }
        // The half second already passed counts towards the next one.
        assert_eq!(pay(&mut pace, later), Step::Wait(10));
        assert_eq!(pace.pause_over(1, now + REFILL * 4), Step::Save);
        empty(&mut pace, now + REFILL * 1000);
        assert_eq!(pay(&mut pace, now + REFILL * 1000), Step::Wait(20));
    }

    #[test]
    fn someone_paid_all_the_time_is_written_once_a_second() {
        let (mut pace, start) = (Pace::default(), Instant::now());
        let (mut saves, mut wake) = (Vec::new(), None);
        // 20 payments a second for a minute.
        for tick in 0..1200_u32 {
            let now = start + TICK * tick;
            let mut steps = Vec::new();
            if wake == Some(tick) {
                wake = None;
                steps.push(pace.pause_over(1, now));
            }
            steps.push(pay(&mut pace, now));
            for step in steps {
                match step {
                    Step::Save => saves.push(tick),
                    Step::Wait(ticks) => wake = Some(tick + u32::try_from(ticks).unwrap()),
                    Step::Nothing => {}
                }
            }
        }
        assert!((0..40).all(|tick| saves.contains(&tick)));
        assert_eq!(saves.iter().filter(|tick| **tick >= 600).count(), 30);
    }

    #[test]
    fn money_taken_neither_waits_nor_uses_the_stock() {
        let (mut pace, now) = (Pace::default(), Instant::now());
        for _ in 0..STOCK * 2 {
            pace.moved(1, true);
            assert_eq!(pace.next_tick(1, now), Step::Save);
        }
        empty(&mut pace, now);
        assert_eq!(pay(&mut pace, now + MS * 100), Step::Wait(18));
        pace.moved(1, true);
        assert_eq!(pace.next_tick(1, now + MS * 200), Step::Save);
        // That write covered what waited.
        assert_eq!(pace.pause_over(1, now + REFILL), Step::Nothing);
    }

    #[test]
    fn a_write_for_money_taken_is_looked_for_on_disk() {
        let (mut pace, now) = (Pace::default(), Instant::now());
        pace.moved(1, true);
        assert_eq!(pace.next_tick(1, now), Step::Save);
        assert!(pace.wants_check(1));
        assert!(!pace.wants_check(1));
        assert_eq!(pace.checked(1, false, now + REFILL), Found::Missing);
        assert!(!pace.wants_check(1));
        // A newer write since the task was started: no verdict yet.
        pace.moved(1, true);
        assert_eq!(pace.next_tick(1, now + REFILL), Step::Save);
        assert!(pace.wants_check(1));
        assert_eq!(pace.checked(1, false, now + REFILL + MS), Found::TooEarly);
        assert!(pace.wants_check(1));
        assert_eq!(pace.checked(1, true, now + REFILL + MS), Found::OnDisk);
        assert!(!pace.wants_check(1));
        // Money given is open until it is seen in the file, which is looked at elsewhere.
        pace.forget(1);
        assert_eq!(pay(&mut pace, now), Step::Save);
        assert!(!pace.wants_check(1));
    }

    #[test]
    fn leaving_tells_whether_a_write_was_still_to_come() {
        let (mut pace, now) = (Pace::default(), Instant::now());
        empty(&mut pace, now);
        assert!(!pace.forget(1));
        empty(&mut pace, now);
        pace.moved(1, false);
        assert!(pace.forget(1));
        assert!(pace.moved(1, false));
        pace.not_queued(1);
        assert!(pace.moved(1, false));
        assert!(!pace.forget(2));
    }
}
