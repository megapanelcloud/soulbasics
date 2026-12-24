//! Amounts of money as whole hundredths. Floating point only appears where the server's
//! economy contract hands amounts over, and is converted right there.

/// Hundredths of one currency unit.
pub type Cents = i64;

/// The largest balance a configuration may allow (`max-money` of the original).
pub const MAX_LIMIT: Cents = 1_000_000_000_000_000;

/// How an amount of the economy contract is turned into cents.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Round {
    /// For money that is given: never more than asked for.
    Down,
    /// For money that is taken: never less than asked for.
    Up,
}

/// Reads what a player typed: `12`, `12.5`, `12.50`, `1,000`, `2k`, `1.5m`, `1b`.
/// More than two decimals, signs and anything else are refused.
pub fn parse(text: &str) -> Option<Cents> {
    let text = text.strip_prefix('$').unwrap_or(text);
    let (number, factor) = match text.chars().last()?.to_ascii_lowercase() {
        'k' => (text.get(..text.len() - 1)?, 1_000),
        'm' => (text.get(..text.len() - 1)?, 1_000_000),
        'b' => (text.get(..text.len() - 1)?, 1_000_000_000),
        _ => (text, 1),
    };
    let (whole, part) = number.split_once('.').unwrap_or((number, ""));
    let whole = ungroup(whole)?;
    let digits = |s: &str| s.bytes().all(|b| b.is_ascii_digit());
    if (whole.is_empty() && part.is_empty()) || !digits(&whole) || !digits(part) {
        return None;
    }
    // `1.0005k` would still be a whole number of cents, but nobody types that.
    let part = part.trim_end_matches('0');
    if part.len() > 2 {
        return None;
    }
    let whole: i64 = if whole.is_empty() {
        0
    } else {
        whole.parse().ok()?
    };
    let part: i64 = match part.len() {
        0 => 0,
        1 => part.parse::<i64>().ok()? * 10,
        _ => part.parse().ok()?,
    };
    let cents = whole.checked_mul(100)?.checked_add(part)?;
    cents.checked_mul(factor).filter(|&c| c <= MAX_LIMIT)
}

/// Takes out the separators of thousands. A comma anywhere else refuses the amount:
/// whoever types `1,50` must never pay 150.
fn ungroup(whole: &str) -> Option<String> {
    let mut groups = whole.split(',');
    let first = groups.next()?;
    let mut digits = first.to_owned();
    for group in groups {
        if first.is_empty() || first.len() > 3 || first.starts_with('0') || group.len() != 3 {
            return None;
        }
        digits.push_str(group);
    }
    Some(digits)
}

/// An amount another plugin gives: rounded down, and refused when nothing of it is left.
pub fn given(amount: f64) -> Option<Cents> {
    from_f64(amount, Round::Down).filter(|&cents| cents > 0 || amount <= 0.0)
}

/// A finite, not negative amount of the contract in cents.
pub fn from_f64(amount: f64, round: Round) -> Option<Cents> {
    if !amount.is_finite() || amount < 0.0 {
        return None;
    }
    let scaled = amount * 100.0;
    #[expect(clippy::cast_precision_loss, reason = "far below 2^53")]
    let limit = MAX_LIMIT as f64;
    if scaled > limit {
        return None;
    }
    let nearest = scaled.round();
    // What binary fractions add to a decimal amount is not a part of it.
    let slack = (scaled * f64::EPSILON * 4.0).max(1e-7);
    let whole = if (scaled - nearest).abs() <= slack {
        nearest
    } else {
        match round {
            Round::Down => scaled.floor(),
            Round::Up => scaled.ceil(),
        }
    };
    #[expect(clippy::cast_possible_truncation, reason = "checked against MAX_LIMIT")]
    let cents = whole as i64;
    Some(cents)
}

/// The amount as the contract wants it.
#[expect(clippy::cast_precision_loss, reason = "balances stay below 2^53")]
pub fn to_f64(cents: Cents) -> f64 {
    cents as f64 / 100.0
}

/// `1234.50`, without symbol or separators.
pub fn plain(cents: Cents) -> String {
    let sign = if cents < 0 { "-" } else { "" };
    let abs = cents.unsigned_abs();
    format!("{sign}{}.{:02}", abs / 100, abs % 100)
}

/// `$1,234.50`, and `$5` for a whole amount, as the original writes money.
pub fn format(cents: Cents, symbol: &str, suffix: bool) -> String {
    let sign = if cents < 0 { "-" } else { "" };
    let abs = cents.unsigned_abs();
    let digits = (abs / 100).to_string();
    let mut grouped = String::new();
    for (i, c) in digits.chars().enumerate() {
        if i > 0 && (digits.len() - i).is_multiple_of(3) {
            grouped.push(',');
        }
        grouped.push(c);
    }
    if !abs.is_multiple_of(100) {
        grouped.push_str(&format!(".{:02}", abs % 100));
    }
    if suffix {
        format!("{sign}{grouped}{symbol}")
    } else {
        format!("{sign}{symbol}{grouped}")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_what_players_type() {
        assert_eq!(parse("12"), Some(1200));
        assert_eq!(parse("12.5"), Some(1250));
        assert_eq!(parse(".05"), Some(5));
        assert_eq!(parse("1,000.10"), Some(100_010));
        assert_eq!(parse("$1,234,567"), Some(123_456_700));
        assert_eq!(parse("$3"), Some(300));
        assert_eq!(parse("2k"), Some(200_000));
        assert_eq!(parse("1.5M"), Some(150_000_000));
        assert_eq!(parse("1.2300"), Some(123));
    }

    #[test]
    fn refuses_everything_else() {
        for bad in [
            "",
            ".",
            "k",
            "-5",
            "+5",
            "1.234",
            "1e5",
            "NaN",
            "inf",
            "1..2",
            "1,50",
            "1,5000",
            "0,001",
            ",100",
            "1,000,",
            "1000,000",
            "1.000,5",
            "5x",
            "é",
            "99999999999999999999",
            "10000000000001",
        ] {
            assert_eq!(parse(bad), None, "{bad}");
        }
    }

    #[test]
    fn contract_amounts_never_create_money() {
        assert_eq!(from_f64(0.1 + 0.2, Round::Down), Some(30));
        assert_eq!(from_f64(0.1 + 0.2, Round::Up), Some(30));
        assert_eq!(from_f64(0.29, Round::Down), Some(29));
        assert_eq!(from_f64(1.005, Round::Down), Some(100));
        assert_eq!(from_f64(1.005, Round::Up), Some(101));
        assert_eq!(from_f64(0.001, Round::Down), Some(0));
        assert_eq!(from_f64(0.001, Round::Up), Some(1));
        assert_eq!(from_f64(-1.0, Round::Up), None);
        assert_eq!(from_f64(f64::NAN, Round::Up), None);
        assert_eq!(from_f64(f64::INFINITY, Round::Down), None);
        assert_eq!(from_f64(1e30, Round::Down), None);
    }

    #[test]
    fn less_than_a_cent_is_not_given() {
        assert_eq!(given(0.001), None);
        assert_eq!(given(0.0), Some(0));
        assert_eq!(given(0.015), Some(1));
        assert_eq!(given(-1.0), None);
    }

    #[test]
    fn contract_round_trip_is_exact() {
        for cents in [
            0,
            1,
            29,
            99,
            100,
            123_456_789,
            99_999_999_999_999,
            MAX_LIMIT,
        ] {
            assert_eq!(from_f64(to_f64(cents), Round::Down), Some(cents));
            assert_eq!(from_f64(to_f64(cents), Round::Up), Some(cents));
        }
    }

    #[test]
    fn formats() {
        assert_eq!(format(0, "$", false), "$0");
        assert_eq!(format(123_450, "$", false), "$1,234.50");
        assert_eq!(format(100_000_000, " coins", true), "1,000,000 coins");
        assert_eq!(format(-5, "$", false), "-$0.05");
        assert_eq!(plain(123_405), "1234.05");
    }
}
