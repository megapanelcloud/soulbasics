//! Teleport requests that wait for an answer.

use std::time::{Duration, Instant};

/// Who moves when a request is accepted.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Kind {
    /// `/tpa`: the sender comes to the asked player.
    ToTarget,
    /// `/tpahere`: the asked player comes to the sender.
    Here,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Request {
    pub from: u128,
    pub to: u128,
    pub kind: Kind,
    at: Instant,
}

#[derive(Debug)]
pub struct Requests {
    open: Vec<Request>,
    /// How long a request waits.
    lifetime: Duration,
    /// How many may wait for one player.
    most: usize,
}

impl Requests {
    pub fn new(lifetime: Duration, most: usize) -> Self {
        Requests {
            open: Vec::new(),
            lifetime,
            most: most.max(1),
        }
    }

    fn expire(&mut self, now: Instant) {
        let lifetime = self.lifetime;
        self.open
            .retain(|r| now.saturating_duration_since(r.at) < lifetime);
    }

    /// Asks `to`; a new request of the same sender replaces the old one, and the oldest goes
    /// when too many wait.
    pub fn add(&mut self, from: u128, to: u128, kind: Kind, now: Instant) {
        self.expire(now);
        self.open.retain(|r| !(r.from == from && r.to == to));
        if self.open.iter().filter(|r| r.to == to).count() >= self.most
            && let Some(oldest) = self.open.iter().position(|r| r.to == to)
        {
            self.open.remove(oldest);
        }
        self.open.push(Request {
            from,
            to,
            kind,
            at: now,
        });
    }

    /// The request `to` would answer: of `from`, or the newest. It keeps waiting.
    pub fn find(&mut self, to: u128, from: Option<u128>, now: Instant) -> Option<Request> {
        let at = self.position(to, from, now)?;
        self.open.get(at).cloned()
    }

    /// Takes the request `to` answers: of `from`, or the newest. It can be answered once.
    pub fn take(&mut self, to: u128, from: Option<u128>, now: Instant) -> Option<Request> {
        let at = self.position(to, from, now)?;
        Some(self.open.remove(at))
    }

    fn position(&mut self, to: u128, from: Option<u128>, now: Instant) -> Option<usize> {
        self.expire(now);
        self.open
            .iter()
            .rposition(|r| r.to == to && from.is_none_or(|from| r.from == from))
    }

    /// Takes back the requests of `from`, to `to` or to everyone; how many there were.
    pub fn cancel(&mut self, from: u128, to: Option<u128>, now: Instant) -> usize {
        self.expire(now);
        let before = self.open.len();
        self.open
            .retain(|r| !(r.from == from && to.is_none_or(|to| r.to == to)));
        before - self.open.len()
    }

    /// Forgets everything of a player who left.
    pub fn forget(&mut self, player: u128) {
        self.open.retain(|r| r.from != player && r.to != player);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const SECOND: Duration = Duration::from_secs(1);

    fn book() -> Requests {
        Requests::new(SECOND * 120, 2)
    }

    #[test]
    fn a_request_is_answered_once() {
        let (mut requests, now) = (book(), Instant::now());
        requests.add(1, 9, Kind::ToTarget, now);
        requests.add(2, 9, Kind::Here, now);
        // Looking at a request leaves it open.
        assert_eq!(requests.find(9, None, now).unwrap().from, 2);
        assert_eq!(requests.take(9, None, now).unwrap().from, 2);
        assert_eq!(requests.take(9, Some(1), now).unwrap().from, 1);
        assert_eq!(requests.take(9, None, now), None);
    }

    #[test]
    fn requests_expire_and_are_limited() {
        let (mut requests, now) = (book(), Instant::now());
        requests.add(1, 9, Kind::ToTarget, now);
        assert_eq!(requests.take(9, None, now + SECOND * 120), None);
        for from in 1..=3 {
            requests.add(from, 9, Kind::ToTarget, now);
        }
        assert_eq!(requests.take(9, Some(1), now), None);
        assert!(requests.take(9, Some(2), now).is_some());
    }

    #[test]
    fn cancel_and_leave() {
        let (mut requests, now) = (book(), Instant::now());
        requests.add(1, 8, Kind::ToTarget, now);
        requests.add(1, 9, Kind::ToTarget, now);
        requests.add(1, 9, Kind::Here, now);
        assert_eq!(requests.cancel(1, Some(9), now), 1);
        assert_eq!(requests.cancel(1, None, now), 1);
        requests.add(1, 9, Kind::ToTarget, now);
        requests.forget(1);
        assert_eq!(requests.take(9, None, now), None);
    }
}
