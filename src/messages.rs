//! How SoulBasics talks: one prefix, few colours, texts in each player's language (`lang/`),
//! and English for the console.

use std::sync::OnceLock;

use soulshale_plugin::{
    ClickEvent, Component, HoverEvent, Invocation, Player, Result, Sender, TextColor, Uuid,
    translations,
};

use crate::sounds::{self, Sound};

/// Keys below this are shown as errors.
const ERRORS: &str = "error.";

/// The colour of errors.
const ERROR: &str = "#ff6b6b";

/// The `[messages]` section of `config.toml`.
#[derive(Debug, PartialEq)]
pub struct Look {
    pub prefix: String,
    pub color: TextColor,
    pub sounds: bool,
}

impl Default for Look {
    fn default() -> Self {
        Look {
            prefix: "Basics".to_owned(),
            color: TextColor::parse("#5ec8ff").unwrap_or(TextColor::AQUA),
            sounds: true,
        }
    }
}

impl Look {
    /// Reads the section; a wrong value keeps its default and is reported.
    pub fn read(file: &str) -> (Look, Vec<String>) {
        let mut look = Look::default();
        let mut problems = Vec::new();
        // A file that is no TOML is reported by the settings.
        let table: toml::Table = file.parse().unwrap_or_default();
        let Some(section) = table.get("messages") else {
            return (look, problems);
        };
        let mut wrong = |key: &str| problems.push(format!("[messages] {key} is not usable"));
        if let Some(value) = section.get("prefix") {
            match value.as_str().filter(|p| p.chars().count() <= 32) {
                Some(prefix) => prefix.clone_into(&mut look.prefix),
                None => wrong("prefix"),
            }
        }
        if let Some(value) = section.get("color") {
            match value.as_str().and_then(TextColor::parse) {
                Some(color) => look.color = color,
                None => wrong("color"),
            }
        }
        if let Some(value) = section.get("sounds") {
            match value.as_bool() {
                Some(sounds) => look.sounds = sounds,
                None => wrong("sounds"),
            }
        }
        (look, problems)
    }
}

static LOOK: OnceLock<Look> = OnceLock::new();

/// Takes over the configured look and returns what could not be used.
pub fn configure(config: &str) -> Vec<String> {
    let (look, problems) = Look::read(config);
    // Only the first call counts; a reload loads the library anew.
    let _ = LOOK.set(look);
    problems
}

pub fn look() -> &'static Look {
    LOOK.get_or_init(Look::default)
}

/// One value of a text: what a player sees, and what the console prints.
pub struct Arg {
    shown: Component,
    plain: String,
}

impl Arg {
    pub fn value(text: impl Into<String>) -> Arg {
        let plain = text.into();
        Arg {
            shown: Component::text(plain.clone()).color(TextColor::WHITE),
            plain,
        }
    }

    /// A command to click into the chat field.
    pub fn command(line: impl Into<String>) -> Arg {
        let plain: String = line.into();
        let shown = Component::text(plain.clone())
            .color(look().color)
            .click(ClickEvent::SuggestCommand(plain.clone()))
            .hover(HoverEvent::text(translatable("hover.type")));
        Arg { shown, plain }
    }

    /// How a command is written; clicking puts its start into the chat field.
    pub fn usage(command: &str) -> Arg {
        let key = format!("usage.{command}");
        let shown = translatable(&key)
            .color(look().color)
            .click(ClickEvent::SuggestCommand(format!("/{command} ")))
            .hover(HoverEvent::text(translatable("hover.type")));
        Arg {
            shown,
            plain: english(&key),
        }
    }

    /// A word that is itself translated.
    pub fn term(key: &str) -> Arg {
        Arg {
            shown: translatable(key).color(TextColor::WHITE),
            plain: english(key),
        }
    }

    /// A world by its dimension key; the three of Vanilla by their name.
    pub fn world(key: &str) -> Arg {
        match key {
            "minecraft:overworld" => Arg::term("world.overworld"),
            "minecraft:the_nether" => Arg::term("world.the_nether"),
            "minecraft:the_end" => Arg::term("world.the_end"),
            other => Arg::value(other.strip_prefix("minecraft:").unwrap_or(other)),
        }
    }

    /// A value with its own look.
    pub fn styled(shown: Component, plain: impl Into<String>) -> Arg {
        Arg {
            shown,
            plain: plain.into(),
        }
    }

    /// Several values with commas between them.
    pub fn list(entries: Vec<Arg>) -> Arg {
        let mut shown = Component::empty();
        let mut plain = String::new();
        for (i, entry) in entries.into_iter().enumerate() {
            if i > 0 {
                shown = shown.append(Component::text(", ").color(TextColor::DARK_GRAY));
                plain.push_str(", ");
            }
            shown = shown.append(entry.shown);
            plain.push_str(&entry.plain);
        }
        Arg { shown, plain }
    }
}

/// A name that runs a command when clicked.
pub fn link(name: &str, line: String) -> Arg {
    let shown = Component::text(name)
        .color(TextColor::WHITE)
        .click(ClickEvent::RunCommand(line.clone()))
        .hover(HoverEvent::text(
            translatable("hover.run").args([Component::text(line).color(look().color)]),
        ));
    Arg::styled(shown, name)
}

/// `[Accept]`, `[Next]` and the like.
pub fn button(key: &str, color: TextColor, line: String) -> Component {
    translatable(key)
        .color(color)
        .click(ClickEvent::RunCommand(line.clone()))
        .hover(HoverEvent::text(
            translatable("hover.run").args([Component::text(line).color(look().color)]),
        ))
}

/// A button that only puts the command into the chat field, for what cannot be undone.
pub fn suggest_button(key: &str, color: TextColor, line: String) -> Component {
    translatable(key)
        .color(color)
        .click(ClickEvent::SuggestCommand(line))
        .hover(HoverEvent::text(translatable("hover.type")))
}

fn translatable(key: &str) -> Component {
    Component::translatable(format!("soulbasics.{key}")).color(TextColor::GRAY)
}

/// The English text of a key, for the console.
fn english(key: &str) -> String {
    let full = format!("soulbasics.{key}");
    translations::pattern(&full, "en_us").unwrap_or(full)
}

/// The commands a text ends on, so that whoever reads it knows what to do next.
pub fn hints(key: &str) -> &'static [&'static str] {
    match key {
        "money.pay-off" => &["/paytoggle"],
        "tpa.off" => &["/tptoggle"],
        "error.no-homes" => &["/sethome"],
        "error.no-home" => &["/homes"],
        "error.home-limit" => &["/delhome"],
        "error.no-warp" => &["/warps"],
        "error.no-kit" => &["/kits"],
        _ => &[],
    }
}

/// A text without the prefix: a further line or the action bar.
pub fn line(key: &str, args: Vec<Arg>) -> Component {
    let color = if key.starts_with(ERRORS) {
        TextColor::parse(ERROR).unwrap_or(TextColor::RED)
    } else {
        TextColor::GRAY
    };
    translatable(key)
        .color(color)
        .args(args.into_iter().map(|a| a.shown))
}

/// A chat message with the prefix.
fn chat(key: &str, args: Vec<Arg>) -> Component {
    let look = look();
    let mut message = Component::empty();
    if !look.prefix.is_empty() {
        message = message
            .append(Component::text(look.prefix.as_str()).color(look.color))
            .append(Component::text(" › ").color(TextColor::DARK_GRAY));
    }
    message.append(line(key, args))
}

fn with_hints(key: &str, mut args: Vec<Arg>) -> Vec<Arg> {
    args.extend(hints(key).iter().map(|c| Arg::command(*c)));
    args
}

fn values<S: AsRef<str>>(args: &[S]) -> Vec<Arg> {
    args.iter().map(|a| Arg::value(a.as_ref())).collect()
}

/// Sends to a player or, with `None`, to the console; from any thread. A player who left gets
/// nothing.
pub fn post(to: Option<Uuid>, key: &str, args: Vec<Arg>) {
    let args = with_hints(key, args);
    let Some(player) = to else {
        log(key, &args);
        return;
    };
    // Nobody to play a sound to when the message could not be sent.
    let sent = Player::new(player).send(chat(key, args)).is_ok();
    if sent && key.starts_with(ERRORS) {
        sounds::play(player, Sound::Refused);
    }
}

/// A further line of a message: no prefix, no hints.
pub fn post_line(to: Option<Uuid>, key: &str, args: Vec<Arg>) {
    let Some(player) = to else {
        log(key, &args);
        return;
    };
    let _ = Player::new(player).send(line(key, args));
}

fn log(key: &str, args: &[Arg]) {
    let plain: Vec<&str> = args.iter().map(|a| a.plain.as_str()).collect();
    soulshale_plugin::info!("{}", fill(&english(key), &plain));
}

/// A line of buttons side by side; nothing without any.
pub fn buttons(player: Uuid, buttons: Vec<Component>) {
    if buttons.is_empty() {
        return;
    }
    let mut row = Component::empty();
    for (i, button) in buttons.into_iter().enumerate() {
        if i > 0 {
            row = row.append(Component::text("  "));
        }
        row = row.append(button);
    }
    let _ = Player::new(player).send(row);
}

/// Sends a message to a player.
pub fn send<S: AsRef<str>>(player: Uuid, key: &str, args: &[S]) {
    post(Some(player), key, values(args));
}

/// Shows a text above the hotbar.
pub fn action_bar(player: Uuid, key: &str, args: &[&str]) {
    let _ = Player::new(player).action_bar(line(key, values(args)));
}

/// Takes the text above the hotbar away.
pub fn clear_action_bar(player: Uuid) {
    let _ = Player::new(player).action_bar(Component::empty());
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
    post(player_of(inv), key, values(args));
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
    post(to, key, values(args));
}

/// Answers with an error; the command's result is 0.
pub fn fail(inv: &Invocation<'_>, key: &str, args: &[&str]) -> Result<i32> {
    reply(inv, key, args);
    Ok(0)
}

#[cfg(test)]
mod tests;
