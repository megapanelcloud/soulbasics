//! Texts for players, in their own language (`lang/`), and for the console in English.

use soulshale_plugin::{
    Component, Invocation, Player, Result, Sender, TextColor, Uuid, translations,
};

/// Keys below this are shown as errors.
const ERRORS: &str = "error.";

fn color(key: &str) -> TextColor {
    if key.starts_with(ERRORS) {
        TextColor::RED
    } else {
        TextColor::GOLD
    }
}

pub fn component<S: AsRef<str>>(key: &str, args: &[S]) -> Component {
    let args = args
        .iter()
        .map(|a| Component::text(a.as_ref()).color(TextColor::WHITE));
    Component::translatable(format!("soulbasics.{key}"))
        .color(color(key))
        .args(args)
}

/// Sends a message to a player; one that left gets nothing.
pub fn send<S: AsRef<str>>(player: Uuid, key: &str, args: &[S]) {
    let _ = Player::new(player).send(component(key, args));
}

/// `%s` and `%1$s` filled in, as the client would.
pub fn fill(pattern: &str, args: &[&str]) -> String {
    let mut out = pattern.to_owned();
    for (i, arg) in args.iter().enumerate() {
        out = out.replace(&format!("%{}$s", i + 1), arg);
    }
    for arg in args {
        out = out.replacen("%s", arg, 1);
    }
    out.replace("%%", "%")
}

/// Answers whoever ran the command.
pub fn reply(inv: &Invocation<'_>, key: &str, args: &[&str]) {
    tell(player_of(inv), key, args);
}

/// The player who ran the command; `None` for the console.
pub fn player_of(inv: &Invocation<'_>) -> Option<Uuid> {
    match inv.sender() {
        Sender::Player(player) => Some(player),
        _ => None,
    }
}

/// Sends to a player or, with `None`, to the console; from any thread.
pub fn tell(to: Option<Uuid>, key: &str, args: &[&str]) {
    if let Some(player) = to {
        send(player, key, args);
        return;
    }
    let full = format!("soulbasics.{key}");
    let pattern = translations::pattern(&full, "en_us").unwrap_or(full);
    soulshale_plugin::info!("{}", fill(&pattern, args));
}

/// Answers with an error; the command's result is 0.
pub fn fail(inv: &Invocation<'_>, key: &str, args: &[&str]) -> Result<i32> {
    reply(inv, key, args);
    Ok(0)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn patterns_are_filled() {
        assert_eq!(fill("%s pays %s 100%%", &["a", "b"]), "a pays b 100%");
        assert_eq!(fill("%2$s before %1$s", &["a", "b"]), "b before a");
    }

    #[test]
    fn every_language_has_every_key() {
        let keys = |file: &str| {
            file.lines()
                .filter_map(|l| l.trim().strip_prefix('"')?.split_once('"'))
                .map(|(key, _)| key.to_owned())
                .collect::<std::collections::BTreeSet<_>>()
        };
        let english = keys(include_str!("../lang/en_us.json"));
        assert_eq!(english, keys(include_str!("../lang/de.json")));
        assert!(english.iter().all(|k| k.starts_with("soulbasics.")));
    }
}
