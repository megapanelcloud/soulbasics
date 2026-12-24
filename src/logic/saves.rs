//! How often a player's data file is written after other plugins moved their money. A jobs
//! plugin may pay many times a second; writing the whole file each time slows the server.

use std::collections::HashMap;
use std::time::{Duration, Instant};

/// The shortest time between two writes that only money given to a player asks for.
pub const PAUSE: Duration = Duration::from_secs(1);
const TICK: Duration = Duration::from_millis(50);

#[derive(Debug, Default)]
struct State {
    saved: Option<Instant>,
    /// A task that only puts the number on the player is on its way.
    marking: bool,
    /// A task for the next tick is on its way.
    queued: bool,
    /// A task for the end of the pause is on its way.
    delayed: bool,
    /// Money moved since the last write.
    unsaved: bool,
    /// One of those moves does not wait for the pause.
    at_once: bool,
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

    /// The task for the end of the pause runs.
    pub fn pause_over(&mut self, player: u128, now: Instant) -> Step {
        let state = self.0.entry(player).or_default();
        state.delayed = false;
        step(state, now)
    }

    /// Forgets a player who left or joined; whether a write was still to come.
    pub fn forget(&mut self, player: u128) -> bool {
        self.0.remove(&player).is_some_and(|state| state.unsaved)
    }
}

fn step(state: &mut State, now: Instant) -> Step {
    if !state.unsaved {
        return Step::Nothing;
    }
    let left = state.saved.map_or(Duration::ZERO, |saved| {
        PAUSE.saturating_sub(now.saturating_duration_since(saved))
    });
    if state.at_once || left.is_zero() {
        state.saved = Some(now);
        state.unsaved = false;
        state.at_once = false;
        return Step::Save;
    }
    if std::mem::replace(&mut state.delayed, true) {
        return Step::Nothing;
    }
    let ticks = left.as_millis().div_ceil(TICK.as_millis()).max(1);
    Step::Wait(u64::try_from(ticks).unwrap_or(1))
}

#[cfg(test)]
mod tests {
    use super::*;

    const MS: Duration = Duration::from_millis(1);

    #[test]
    fn the_first_payment_is_written_on_the_next_tick() {
        let (mut pace, now) = (Pace::default(), Instant::now());
        assert!(pace.moved(1, false));
        // Further payments in the same tick use the same task.
        assert!(!pace.moved(1, false));
        assert_eq!(pace.next_tick(1, now), Step::Save);
        assert!(pace.moved(1, false));
        assert_eq!(pace.next_tick(1, now + PAUSE), Step::Save);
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
    fn frequent_payments_are_written_once_a_second() {
        let (mut pace, start) = (Pace::default(), Instant::now());
        let (mut saves, mut wake) = (0, None);
        // 20 payments a second for ten seconds.
        for tick in 0..200_u32 {
            let now = start + TICK * tick;
            if wake == Some(tick) {
                wake = None;
                match pace.pause_over(1, now) {
                    Step::Save => saves += 1,
                    Step::Wait(ticks) => wake = Some(tick + u32::try_from(ticks).unwrap()),
                    Step::Nothing => {}
                }
            }
            assert!(pace.moved(1, false));
            match pace.next_tick(1, now) {
                Step::Save => saves += 1,
                Step::Wait(ticks) => wake = Some(tick + u32::try_from(ticks).unwrap()),
                Step::Nothing => {}
            }
        }
        assert_eq!(saves, 10);
    }

    #[test]
    fn a_waiting_payment_is_written_at_the_end_of_the_pause() {
        let (mut pace, now) = (Pace::default(), Instant::now());
        pace.moved(1, false);
        pace.next_tick(1, now);
        pace.moved(1, false);
        assert_eq!(pace.next_tick(1, now + MS * 310), Step::Wait(14));
        pace.moved(1, false);
        assert_eq!(pace.next_tick(1, now + MS * 400), Step::Nothing);
        assert_eq!(pace.pause_over(1, now + PAUSE), Step::Save);
    }

    #[test]
    fn money_taken_does_not_wait() {
        let (mut pace, now) = (Pace::default(), Instant::now());
        pace.moved(1, false);
        pace.next_tick(1, now);
        pace.moved(1, false);
        assert_eq!(pace.next_tick(1, now + MS * 100), Step::Wait(18));
        pace.moved(1, true);
        assert_eq!(pace.next_tick(1, now + MS * 200), Step::Save);
        // That write covered what waited for the pause.
        assert_eq!(pace.pause_over(1, now + PAUSE), Step::Nothing);
    }

    #[test]
    fn leaving_tells_whether_a_write_was_still_to_come() {
        let (mut pace, now) = (Pace::default(), Instant::now());
        pace.moved(1, false);
        pace.next_tick(1, now);
        assert!(!pace.forget(1));
        pace.moved(1, false);
        assert!(pace.forget(1));
        assert!(pace.moved(1, false));
        pace.not_queued(1);
        assert!(pace.moved(1, false));
        assert!(!pace.forget(2));
    }
}
