//! The pause between two teleports. It starts when a teleport is accepted, so that further
//! commands wait while that one is on its way, and is taken back when it does not happen.

use std::collections::HashMap;
use std::time::{Duration, Instant};

#[derive(Debug, Default)]
pub struct Cooldowns(HashMap<u128, Last>);

#[derive(Debug)]
struct Last {
    accepted: Instant,
    /// The number of the teleport while it is on its way.
    on_its_way: Option<u64>,
}

impl Cooldowns {
    /// Seconds still to wait, counted up to the next whole one.
    pub fn left(&self, player: u128, cooldown: Duration, now: Instant) -> Option<u64> {
        let passed = now.saturating_duration_since(self.0.get(&player)?.accepted);
        let left = cooldown.checked_sub(passed).filter(|l| !l.is_zero())?;
        Some(left.as_secs() + u64::from(left.subsec_nanos() > 0))
    }

    pub fn accept(&mut self, player: u128, ticket: u64, now: Instant) {
        let last = Last {
            accepted: now,
            on_its_way: Some(ticket),
        };
        self.0.insert(player, last);
    }

    /// The teleport happened.
    pub fn arrived(&mut self, player: u128, ticket: u64) {
        if let Some(last) = self.0.get_mut(&player)
            && last.on_its_way == Some(ticket)
        {
            last.on_its_way = None;
        }
    }

    /// The teleport did not happen. A newer one keeps its pause.
    pub fn failed(&mut self, player: u128, ticket: u64) {
        if self
            .0
            .get(&player)
            .is_some_and(|l| l.on_its_way == Some(ticket))
        {
            self.0.remove(&player);
        }
    }

    /// A player who leaves takes no teleport along; a pause already earned stays.
    pub fn left_server(&mut self, player: u128) {
        if self.0.get(&player).is_some_and(|l| l.on_its_way.is_some()) {
            self.0.remove(&player);
        }
    }

    pub fn forget(&mut self, player: u128) {
        self.0.remove(&player);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const PAUSE: Duration = Duration::from_secs(10);

    #[test]
    fn the_pause_starts_when_the_teleport_is_accepted() {
        let (mut cooldowns, now) = (Cooldowns::default(), Instant::now());
        assert_eq!(cooldowns.left(1, PAUSE, now), None);
        cooldowns.accept(1, 7, now);
        assert_eq!(cooldowns.left(1, PAUSE, now), Some(10));
        cooldowns.arrived(1, 7);
        assert_eq!(cooldowns.left(1, PAUSE, now + PAUSE / 4), Some(8));
        assert_eq!(cooldowns.left(1, PAUSE, now + PAUSE), None);
        assert_eq!(cooldowns.left(2, PAUSE, now), None);
    }

    #[test]
    fn a_teleport_that_does_not_happen_costs_nothing() {
        let (mut cooldowns, now) = (Cooldowns::default(), Instant::now());
        cooldowns.accept(1, 7, now);
        cooldowns.failed(1, 7);
        assert_eq!(cooldowns.left(1, PAUSE, now), None);
        cooldowns.accept(1, 8, now);
        cooldowns.left_server(1);
        assert_eq!(cooldowns.left(1, PAUSE, now), None);
    }

    #[test]
    fn only_the_newest_teleport_takes_its_pause_back() {
        let (mut cooldowns, now) = (Cooldowns::default(), Instant::now());
        cooldowns.accept(1, 7, now);
        cooldowns.accept(1, 8, now);
        cooldowns.failed(1, 7);
        assert!(cooldowns.left(1, PAUSE, now).is_some());
        cooldowns.arrived(1, 8);
        cooldowns.failed(1, 8);
        cooldowns.left_server(1);
        assert!(cooldowns.left(1, PAUSE, now).is_some());
        cooldowns.forget(1);
        assert_eq!(cooldowns.left(1, PAUSE, now), None);
    }
}
