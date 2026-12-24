//! What happens after a player's data did not get to the disk. Every try holds up the tick
//! while the server cannot write, so all players share one try at a time and each player's
//! tries come further and further apart.

use std::collections::HashMap;
use std::time::{Duration, Instant};

/// The pause before a player's first retry.
pub const FIRST: Duration = Duration::from_secs(1);
/// The longest pause between two tries for a player.
pub const LONGEST: Duration = Duration::from_secs(60);
/// The shortest time between two tries, whoever they are for.
pub const GAP: Duration = Duration::from_secs(1);

#[derive(Debug)]
struct Held {
    due: Instant,
    /// The pause after the next try.
    wait: Duration,
    /// The server took the last write, so finding it on disk is enough.
    taken: bool,
    /// The data was seen not to be on disk.
    missing: bool,
    /// Money moved that no write has been tried for.
    newer: bool,
}

/// The players whose writes are left to the retries.
#[derive(Debug, Default)]
pub struct Retries {
    held: HashMap<u128, Held>,
    tried: Option<Instant>,
    looked: Option<Instant>,
    /// The log has been warned, and not yet told that it is over.
    warned: bool,
}

/// What a look for a held player's data brought.
#[derive(Debug, Default, PartialEq, Eq)]
pub struct Seen {
    /// The player is written as usual again, and now, as money moved meanwhile.
    pub write: bool,
    /// The trouble the log was warned of is over.
    pub over: bool,
}

impl Retries {
    /// The server refused a write. Whether to warn.
    pub fn refused(&mut self, player: u128, now: Instant) -> bool {
        self.held
            .entry(player)
            .and_modify(|held| held.taken = false)
            .or_insert(Held {
                due: now + FIRST,
                wait: FIRST * 2,
                taken: false,
                missing: false,
                newer: false,
            });
        self.warn()
    }

    /// A write the server took is not on disk a while later: the next one is due now.
    pub fn missing(&mut self, player: u128, now: Instant) {
        self.held.entry(player).or_insert(Held {
            due: now,
            wait: FIRST,
            taken: true,
            missing: true,
            newer: false,
        });
    }

    /// Whether the player's writes are left to the retries; notes that one is wanted.
    pub fn holds(&mut self, player: u128) -> bool {
        self.held
            .get_mut(&player)
            .map(|held| held.newer = true)
            .is_some()
    }

    /// The held players to look for on disk now. Looking is cheap and writes nothing.
    pub fn due_looks(&mut self, now: Instant) -> Vec<u128> {
        if self.held.is_empty() || self.looked.is_some_and(|at| now < at + GAP) {
            return Vec::new();
        }
        self.looked = Some(now);
        self.held.keys().copied().collect()
    }

    pub fn seen(&mut self, player: u128, on_disk: bool, now: Instant) -> Seen {
        let Some(held) = self.held.get_mut(&player) else {
            return Seen::default();
        };
        if !on_disk {
            held.missing = true;
            return Seen::default();
        }
        if !held.taken {
            // The server finished an earlier write, so it can write again.
            if std::mem::take(&mut held.missing) {
                held.due = now;
            }
            return Seen::default();
        }
        let write = held.newer;
        self.held.remove(&player);
        // What stopped the others may well be gone too.
        for other in self.held.values_mut() {
            other.due = now;
        }
        Seen {
            write,
            over: self.saved(),
        }
    }

    /// The player whose turn it is, and whether to warn. Those with fewer failed tries come
    /// first, so that one player who keeps failing does not hold up the others.
    pub fn turn(&mut self, now: Instant) -> Option<(u128, bool)> {
        if self.tried.is_some_and(|at| now < at + GAP) {
            return None;
        }
        let (&player, held) = self
            .held
            .iter_mut()
            .filter(|(_, held)| held.due <= now)
            .min_by_key(|(player, held)| (held.wait, held.due, **player))?;
        // One retry alone may only mean a slow disk, a second one is trouble.
        let lasting = held.wait > FIRST;
        held.due = now + held.wait;
        held.wait = (held.wait * 2).min(LONGEST);
        self.tried = Some(now);
        Some((player, lasting && self.warn()))
    }

    /// The server took a retry's write: it now has to show up on disk.
    pub fn taken(&mut self, player: u128) {
        if let Some(held) = self.held.get_mut(&player) {
            held.taken = true;
            held.newer = false;
        }
    }

    /// Some write reached the disk. Whether that ends the trouble the log was warned of.
    pub fn saved(&mut self) -> bool {
        self.held.is_empty() && std::mem::take(&mut self.warned)
    }

    /// Whether the log has not been warned yet; it counts as warned now.
    pub fn warn(&mut self) -> bool {
        !std::mem::replace(&mut self.warned, true)
    }

    /// A player who leaves or joins; whether their data was still waiting.
    pub fn forget(&mut self, player: u128) -> bool {
        self.held.remove(&player).is_some()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const ROUND: Duration = Duration::from_millis(100);

    /// Looks every round for `seconds`; when each try came, in rounds, and for whom.
    fn run(retries: &mut Retries, start: Instant, seconds: u32) -> (Vec<(u32, u128)>, u32) {
        let (mut tries, mut warnings) = (Vec::new(), 0);
        for round in 0..seconds * 10 {
            if let Some((player, warn)) = retries.turn(start + ROUND * round) {
                tries.push((round, player));
                warnings += u32::from(warn);
            }
        }
        (tries, warnings)
    }

    #[test]
    fn tries_for_a_player_come_further_apart() {
        let (mut retries, now) = (Retries::default(), Instant::now());
        // Found missing a second after the write: the first try is at once.
        retries.missing(1, now);
        let (tries, warnings) = run(&mut retries, now, 250);
        let rounds: Vec<u32> = tries.iter().map(|&(round, _)| round / 10).collect();
        assert_eq!(rounds, [0, 1, 3, 7, 15, 31, 63, 123, 183, 243]);
        assert_eq!(warnings, 1);
    }

    #[test]
    fn all_players_share_one_try_a_second() {
        let (mut retries, now) = (Retries::default(), Instant::now());
        let warnings = (0..50).filter(|&p| retries.refused(p, now)).count();
        assert_eq!(warnings, 1);
        let (tries, more) = run(&mut retries, now, 61);
        // The first after its second, then one a second, each player in turn.
        assert_eq!(tries.len(), 60);
        assert_eq!(tries.first(), Some(&(10, 0)));
        assert!(tries.windows(2).all(|pair| pair[1].0 - pair[0].0 >= 10));
        let first: Vec<u128> = tries.iter().take(50).map(|&(_, player)| player).collect();
        assert_eq!(first, (0..50).collect::<Vec<_>>());
        assert_eq!(more, 0);
    }

    #[test]
    fn a_player_who_keeps_failing_waits_behind_the_others() {
        let (mut retries, now) = (Retries::default(), Instant::now());
        retries.refused(0, now);
        assert_eq!(retries.turn(now + FIRST), Some((0, false)));
        for player in 1..4 {
            retries.refused(player, now + FIRST);
        }
        // Each success makes everyone due at once, player 0 included.
        for (second, expected) in (2..).zip([1, 2, 3, 0]) {
            let at = now + FIRST * second;
            assert_eq!(retries.turn(at).map(|(player, _)| player), Some(expected));
            if expected != 0 {
                retries.taken(expected);
                retries.seen(expected, true, at);
            }
        }
    }

    #[test]
    fn money_moved_meanwhile_waits_for_the_turn() {
        let (mut retries, now) = (Retries::default(), Instant::now());
        assert!(!retries.holds(1));
        retries.refused(1, now);
        for _ in 0..100 {
            assert!(retries.holds(1));
        }
        assert_eq!(retries.turn(now + FIRST / 2), None);
        assert_eq!(retries.turn(now + FIRST), Some((1, false)));
        assert_eq!(retries.turn(now + FIRST * 2), None);
    }

    #[test]
    fn a_taken_write_found_on_disk_ends_the_trouble() {
        let (mut retries, now) = (Retries::default(), Instant::now());
        // A slow disk: seen there before any try, nothing is said or written.
        retries.missing(1, now);
        assert_eq!(retries.due_looks(now), [1]);
        assert!(retries.due_looks(now + ROUND).is_empty());
        assert_eq!(retries.seen(1, true, now), Seen::default());
        assert!(!retries.holds(1));

        assert!(retries.refused(1, now));
        assert!(!retries.refused(2, now));
        assert_eq!(retries.turn(now + FIRST), Some((1, false)));
        retries.taken(1);
        assert!(retries.holds(1));
        let seen = retries.seen(1, true, now + FIRST);
        assert_eq!(
            seen,
            Seen {
                write: true,
                over: false
            }
        );
        // The other one is due at once now.
        assert_eq!(retries.turn(now + FIRST * 2), Some((2, false)));
        retries.taken(2);
        let seen = retries.seen(2, true, now + FIRST * 3);
        assert_eq!(
            seen,
            Seen {
                write: false,
                over: true
            }
        );
        assert!(!retries.saved());
    }

    #[test]
    fn a_refused_write_is_not_taken_for_saved() {
        let (mut retries, now) = (Retries::default(), Instant::now());
        retries.refused(1, now);
        // Older data on disk says nothing about the refused write.
        assert_eq!(retries.seen(1, true, now), Seen::default());
        assert_eq!(retries.turn(now), None);
        assert!(retries.holds(1));
        // Missing and then there: the server can write again, so the try comes early.
        assert_eq!(retries.turn(now + FIRST), Some((1, false)));
        retries.refused(1, now + FIRST);
        assert_eq!(retries.turn(now + FIRST * 2), None);
        retries.seen(1, false, now + FIRST * 2);
        retries.seen(1, true, now + FIRST * 2);
        assert_eq!(retries.turn(now + FIRST * 2), Some((1, false)));
    }

    #[test]
    fn trouble_is_over_with_the_next_write_after_a_held_player_left() {
        let (mut retries, now) = (Retries::default(), Instant::now());
        assert!(retries.refused(1, now));
        assert!(!retries.saved());
        assert!(retries.forget(1));
        assert!(!retries.forget(1));
        assert!(!retries.warn());
        assert!(retries.saved());
        assert!(retries.warn());
    }
}
