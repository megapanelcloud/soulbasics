//! Saved places: how they are written, what they may be called and how many a player gets.

use super::journal::Table;
use super::ledger;

/// The key of a warp is this and its name.
pub const WARP: &str = "warp/";
/// The key of the place of `/setspawn`.
pub const SPAWN: &str = "spawn";

/// The keys of a player's homes begin with this; `id` is the player's in the data file.
pub fn homes_of(id: &str) -> String {
    format!("home/{id}/")
}

/// The places below a prefix, by name; one that cannot be read is left out.
pub fn below(table: &Table, prefix: &str) -> Vec<(String, Place)> {
    ledger::range(table, prefix)
        .filter_map(|(name, place)| Some((name.to_owned(), Place::decode(place)?)))
        .collect()
}

/// A place in a world; the world by its name, so that it survives a restart.
#[derive(Clone, Debug, PartialEq)]
pub struct Place {
    pub world: String,
    pub x: f64,
    pub y: f64,
    pub z: f64,
    pub yaw: f32,
    pub pitch: f32,
}

impl Place {
    pub fn encode(&self) -> String {
        format!(
            "{} {} {} {} {} {}",
            self.x, self.y, self.z, self.yaw, self.pitch, self.world
        )
    }

    pub fn decode(text: &str) -> Option<Place> {
        let mut parts = text.splitn(6, ' ');
        let mut number = || parts.next()?.parse::<f64>().ok().filter(|n| n.is_finite());
        let (x, y, z) = (number()?, number()?, number()?);
        #[expect(clippy::cast_possible_truncation, reason = "angles")]
        let (yaw, pitch) = (number()? as f32, number()? as f32);
        let world = parts.next().filter(|w| !w.is_empty())?.to_owned();
        Some(Place {
            world,
            x,
            y,
            z,
            yaw,
            pitch,
        })
    }
}

/// The longest name of a home, warp or kit.
pub const NAME_LENGTH: usize = 32;

/// A name of a home, warp or kit in the form it is stored: lower case, `a-z0-9_-`.
pub fn name(text: &str) -> Option<String> {
    let ok = !text.is_empty()
        && text.len() <= NAME_LENGTH
        && text
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'_' || b == b'-');
    ok.then(|| text.to_ascii_lowercase())
}

/// `home` or `player:home` as the original writes another player's home.
pub fn owner_and_home(text: &str) -> (Option<&str>, &str) {
    match text.split_once(':') {
        Some((owner, home)) => (Some(owner), home),
        None => (None, text),
    }
}

/// How many homes a player may have. Without `multiple` it is one; with it the value of
/// `default`, and every other group the player has raises it.
pub fn home_limit(groups: &[(String, u32)], has: impl Fn(Option<&str>) -> bool) -> u32 {
    if has(Some("unlimited")) {
        return u32::MAX;
    }
    let mut limit = 1;
    for (group, count) in groups {
        let granted = if group == "default" {
            has(None)
        } else {
            has(Some(group))
        };
        if granted {
            limit = limit.max(*count);
        }
    }
    limit
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn places_round_trip() {
        let place = Place {
            world: "my world".to_owned(),
            x: -12.5,
            y: 64.0,
            z: 0.3,
            yaw: -90.0,
            pitch: 12.5,
        };
        assert_eq!(Place::decode(&place.encode()), Some(place));
        for bad in [
            "",
            "1 2 3 4 5",
            "1 2 3 4 5 ",
            "a 2 3 4 5 w",
            "NaN 2 3 4 5 w",
        ] {
            assert_eq!(Place::decode(bad), None, "{bad}");
        }
    }

    #[test]
    fn places_below_a_prefix() {
        let table: Table = [
            ("warp/shop", "1 2 3 0 0 w"),
            ("warp/broken", "1 2"),
            ("warp/arena", "1 2 3 0 0 w"),
            ("warpx", "1 2 3 0 0 w"),
        ]
        .map(|(key, value)| (key.to_owned(), value.to_owned()))
        .into();
        let names: Vec<String> = below(&table, WARP).into_iter().map(|p| p.0).collect();
        assert_eq!(names, ["arena", "shop"]);
        assert_eq!(homes_of("ab"), "home/ab/");
    }

    #[test]
    fn names() {
        assert_eq!(name("My_Base-2"), Some("my_base-2".to_owned()));
        for bad in ["", "a b", "a:b", "ä", "a.b", &"x".repeat(33)] {
            assert_eq!(name(bad), None, "{bad}");
        }
        assert_eq!(owner_and_home("Steve:base"), (Some("Steve"), "base"));
        assert_eq!(owner_and_home("base"), (None, "base"));
    }

    #[test]
    fn limits_follow_the_original() {
        let groups = [("default".to_owned(), 3), ("vip".to_owned(), 5)];
        assert_eq!(home_limit(&groups, |_| false), 1);
        assert_eq!(home_limit(&groups, |group| group.is_none()), 3);
        assert_eq!(home_limit(&groups, |group| group == Some("vip")), 5);
        assert_eq!(
            home_limit(&groups, |group| group == Some("unlimited")),
            u32::MAX
        );
    }
}
