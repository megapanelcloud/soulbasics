//! The commands, one file per feature, and the permission nodes with their defaults.

mod back;
mod data;
mod eco;
mod homes;
mod kit_admin;
mod kits;
mod money;
mod tpa;
mod warps;

use std::collections::HashSet;

use soulshale_plugin::{
    ArgType, Command, Concurrent, Ctx, Invocation, Load, PermissionDefault, Player, Result, Sender,
    SuggestRequest, Uuid,
};

use crate::SoulBasics;
use crate::messages::{self, Arg};

type Node = Command<SoulBasics, Concurrent>;
type Loader = Load<SoulBasics, Concurrent>;

pub use kits::STORED as STORED_KITS;

/// What every player may do, as the original's `player-commands`.
const EVERYONE: &[&str] = &[
    "back",
    "back.ondeath",
    "balance",
    "balance.others",
    "balancetop",
    "pay",
    "paytoggle",
    "home",
    "sethome",
    "delhome",
    "renamehome",
    "spawn",
    "warp",
    "warp.list",
    "tpa",
    "tpahere",
    "tpaccept",
    "tpdeny",
    "tpacancel",
    "tptoggle",
    "kit",
    "kits.tools",
];

const OPERATORS: &[&str] = &[
    "eco",
    "home.others",
    "setwarp",
    "delwarp",
    "warpinfo",
    "setspawn",
    "createkit",
    "delkit",
    "kitreset",
    "kit.exemptdelay",
    "teleport.cooldown.bypass",
    "teleport.timer.bypass",
    "sethome.multiple.unlimited",
    "deletedata",
];

fn permissions(load: &mut Loader, kits: &[String], homes: &[String]) -> Result<()> {
    let mut nodes: Vec<(String, PermissionDefault)> = Vec::new();
    for node in EVERYONE {
        nodes.push(((*node).to_owned(), PermissionDefault::True));
    }
    for node in OPERATORS {
        nodes.push(((*node).to_owned(), PermissionDefault::Op));
    }
    nodes.push(("sethome.multiple".to_owned(), PermissionDefault::False));
    for group in homes.iter().filter(|g| *g != "default") {
        nodes.push((
            format!("sethome.multiple.{group}"),
            PermissionDefault::False,
        ));
    }
    for kit in kits.iter().filter(|k| *k != "tools") {
        nodes.push((format!("kits.{kit}"), PermissionDefault::Op));
    }
    // A kit of `/createkit` may share its name with one of the file: the first one counts.
    let mut registered = HashSet::new();
    for (node, default) in nodes {
        if registered.insert(node.clone()) {
            load.permission(&format!("soulbasics.{node}"), default)?;
        }
    }
    Ok(())
}

pub fn register(load: &mut Loader, kits: &[String], homes: &[String]) -> Result<()> {
    permissions(load, kits, homes)?;
    money::register(load)?;
    eco::register(load)?;
    homes::register(load)?;
    warps::register(load)?;
    back::register(load)?;
    tpa::register(load)?;
    kits::register(load)?;
    kit_admin::register(load)?;
    data::register(load)
}

/// Registers a command under its name and its aliases.
fn add(load: &mut Loader, names: &[&str], build: impl Fn(&str) -> Node) -> Result<()> {
    for name in names {
        load.command(build(name))?;
    }
    Ok(())
}

fn command(name: &str, permission: &str) -> Node {
    Command::literal(name).requires(&format!("soulbasics.{permission}"))
}

fn word(name: &str) -> Node {
    Command::argument(name, ArgType::Word)
}

/// The last argument of a command: a word could not hold `$3` or `1,000`.
fn amount() -> Node {
    Command::argument("amount", ArgType::GreedyString)
}

/// The entries that begin with what was typed.
fn matching(all: impl IntoIterator<Item = String>, request: &SuggestRequest<'_>) -> Vec<String> {
    let typed = request.remaining().to_ascii_lowercase();
    all.into_iter()
        .filter(|entry| entry.to_ascii_lowercase().starts_with(&typed))
        .take(100)
        .collect()
}

/// Says how a command is written, for one that lacks an argument.
fn usage(
    command: &'static str,
) -> impl Fn(&SoulBasics, &Ctx<'_>, &Invocation<'_>) -> Result<i32> + Send + Sync + 'static {
    move |_, _, inv| {
        let args = vec![Arg::usage(command)];
        messages::post(messages::player_of(inv), "error.usage", args);
        Ok(0)
    }
}

/// A word argument that suggests the online players the sender may see.
fn player_name(name: &str) -> Node {
    word(name).suggests(|_, _, request| {
        let hidden = match request.sender() {
            Sender::Player(viewer) => Player::new(viewer).hidden()?,
            _ => Vec::new(),
        };
        let hidden: HashSet<u128> = hidden.into_iter().map(Uuid::to_u128).collect();
        let names = Player::online()?
            .into_iter()
            .filter(|p| !hidden.contains(&p.uuid().to_u128()))
            .filter_map(|p| p.name().ok());
        Ok(matching(names, request))
    })
}
