//! Waiting times: cooldowns, warmups and how they read.

/// `1d 2h`, `3m 5s`: the two largest parts, rounded up to whole seconds.
pub fn duration(seconds: u64) -> String {
    let parts = [
        (seconds / 86_400, "d"),
        (seconds % 86_400 / 3600, "h"),
        (seconds % 3600 / 60, "m"),
        (seconds % 60, "s"),
    ];
    let text: Vec<String> = parts
        .iter()
        .skip_while(|(n, _)| *n == 0)
        .take(2)
        .filter(|(n, _)| *n > 0)
        .map(|(n, unit)| format!("{n}{unit}"))
        .collect();
    if text.is_empty() {
        "0s".to_owned()
    } else {
        text.join(" ")
    }
}

/// When a kit may be taken again.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kit {
    Ready,
    /// Seconds to wait.
    Wait(u64),
    /// A kit that is given once.
    Used,
}

/// `delay` in seconds, negative: once. `last` and `now` in seconds since 1970. A clock that
/// went back never makes the wait longer than the delay.
pub fn kit(delay: i64, last: Option<i64>, now: i64) -> Kit {
    let Some(last) = last else {
        return Kit::Ready;
    };
    let Ok(delay) = u64::try_from(delay) else {
        return Kit::Used;
    };
    let passed = u64::try_from(now.saturating_sub(last)).unwrap_or(0);
    match delay.saturating_sub(passed) {
        0 => Kit::Ready,
        left => Kit::Wait(left),
    }
}

/// Whether a player moved during a warmup; turning and small pushes do not count, as in the
/// original, which compares rounded positions.
pub fn moved(from: [f64; 3], to: [f64; 3]) -> bool {
    from.iter().zip(to).any(|(a, b)| (a - b).abs() > 0.1)
}

/// The original's protection after a teleport: only between two players, and whichever of
/// them has just arrived, the one hit or the one hitting.
pub fn protected(
    victim: u128,
    attacker: u128,
    shielded: impl Fn(u128) -> bool,
    is_player: impl Fn(u128) -> bool,
) -> bool {
    attacker != 0
        && attacker != victim
        && (shielded(victim) || shielded(attacker))
        && is_player(victim)
        && is_player(attacker)
}

/// Whether a player now stands where a teleport was to put them.
pub fn arrived(spot: [f64; 3], now: [f64; 3]) -> bool {
    spot.iter().zip(now).all(|(a, b)| (a - b).abs() < 2.0)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn durations() {
        assert_eq!(duration(0), "0s");
        assert_eq!(duration(5), "5s");
        assert_eq!(duration(65), "1m 5s");
        assert_eq!(duration(3600), "1h");
        assert_eq!(duration(90_061), "1d 1h");
    }

    #[test]
    fn kit_cooldowns() {
        assert_eq!(kit(10, None, 100), Kit::Ready);
        assert_eq!(kit(10, Some(100), 105), Kit::Wait(5));
        assert_eq!(kit(10, Some(100), 110), Kit::Ready);
        assert_eq!(kit(10, Some(100), 50), Kit::Wait(10));
        assert_eq!(kit(-1, Some(0), i64::MAX), Kit::Used);
        assert_eq!(kit(-1, None, 0), Kit::Ready);
        assert_eq!(kit(0, Some(100), 100), Kit::Ready);
    }

    #[test]
    fn movement() {
        assert!(!moved([1.0, 2.0, 3.0], [1.05, 2.0, 3.0]));
        assert!(moved([1.0, 2.0, 3.0], [1.0, 2.5, 3.0]));
    }

    #[test]
    fn only_fights_between_players_are_stopped() {
        let shielded = |id| id == 1;
        let player = |id| id < 10;
        assert!(protected(1, 2, shielded, player));
        // The protected player cannot strike either.
        assert!(protected(2, 1, shielded, player));
        assert!(!protected(2, 3, shielded, player));
        // The world, mobs and oneself still hurt.
        assert!(!protected(1, 0, shielded, player));
        assert!(!protected(1, 20, shielded, player));
        assert!(!protected(20, 1, shielded, player));
        assert!(!protected(1, 1, shielded, player));
    }
}
