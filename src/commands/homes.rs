//! `/sethome`, `/home`, `/homes`, `/delhome`, `/renamehome`.

use soulshale_plugin::{ArgType, Command, Ctx, Invocation, Player, Result, Uuid};

use super::{Loader, add, command, matching, usage, word};
use crate::SoulBasics;
use crate::game::{accounts, locations, teleport};
use crate::logic::journal::Table;
use crate::logic::ledger;
use crate::logic::places::{self, Place};
use crate::messages::{self, Arg, fail, link, reply};
use crate::storage::Failed;

const DEFAULT: &str = "home";

fn prefix(owner: Uuid) -> String {
    format!("home/{}/", accounts::id(owner))
}

fn names(table: &Table, owner: Uuid) -> Vec<String> {
    let prefix = prefix(owner);
    ledger::range(table, &prefix)
        .map(|(name, _)| name.to_owned())
        .collect()
}

pub fn register(load: &mut Loader) -> Result<()> {
    add(load, &["sethome", "createhome"], |name| {
        command(name, "sethome")
            .executes(|this, ctx, inv| set(this, ctx, inv, DEFAULT))
            .then(word("name").executes(|this, ctx, inv| {
                set(this, ctx, inv, inv.string("name").unwrap_or_default())
            }))
    })?;
    add(load, &["home"], |name| {
        command(name, "home").executes(go_default).then(
            text("name").suggests(suggest).executes(|this, ctx, inv| {
                go(this, ctx, inv, inv.string("name").unwrap_or_default())
            }),
        )
    })?;
    add(load, &["homes"], |name| {
        command(name, "home").executes(list)
    })?;
    add(load, &["delhome", "remhome", "rmhome"], |name| {
        command(name, "delhome")
            .executes(usage("delhome"))
            .then(word("name").suggests(suggest).executes(delete))
    })?;
    add(load, &["renamehome"], |name| {
        command(name, "renamehome")
            .executes(usage("renamehome"))
            .then(
                word("name")
                    .suggests(suggest)
                    .executes(usage("renamehome"))
                    .then(word("new").executes(rename)),
            )
    })
}

/// Takes `player:home` as well as a name.
fn text(name: &str) -> super::Node {
    Command::argument(name, ArgType::GreedyString)
}

fn suggest(
    this: &SoulBasics,
    _: &Ctx<'_>,
    request: &soulshale_plugin::SuggestRequest<'_>,
) -> Result<Vec<String>> {
    let soulshale_plugin::Sender::Player(player) = request.sender() else {
        return Ok(Vec::new());
    };
    let homes = this.core.store.read(|t| names(t, player));
    Ok(matching(homes, request))
}

/// How many homes the player may have.
fn limit(this: &SoulBasics, player: Uuid) -> u32 {
    let player = Player::new(player);
    places::home_limit(&this.core.settings.home_limits, |group| {
        let node = match group {
            Some(group) => format!("soulbasics.sethome.multiple.{group}"),
            None => "soulbasics.sethome.multiple".to_owned(),
        };
        player.has_permission(&node).unwrap_or(false)
    })
}

fn set(this: &SoulBasics, ctx: &Ctx<'_>, inv: &Invocation<'_>, typed: &str) -> Result<i32> {
    let player = inv.player()?.uuid();
    let Some(name) = places::name(typed) else {
        return fail(inv, "error.name", &[]);
    };
    let place = locations::here(ctx, player)?.encode();
    let most = limit(this, player);
    let key = format!("{}{name}", prefix(player));
    let saved = this.core.store.update(|t| {
        let count = names(t, player).len();
        if !t.contains_key(&key) && count >= usize::try_from(most).unwrap_or(usize::MAX) {
            return Err(());
        }
        Ok((vec![(key.clone(), Some(place))], ()))
    });
    match saved {
        Ok(()) => {
            reply(inv, "home.set", &[&name]);
            Ok(1)
        }
        Err(Failed::Refused(())) => fail(inv, "error.home-limit", &[&most.to_string()]),
        Err(Failed::Write(e)) => {
            soulshale_plugin::error!("a home could not be written: {e}");
            fail(inv, "error.save", &[])
        }
    }
}

fn go_default(this: &SoulBasics, ctx: &Ctx<'_>, inv: &Invocation<'_>) -> Result<i32> {
    let player = inv.player()?.uuid();
    let homes = this.core.store.read(|t| names(t, player));
    match homes.as_slice() {
        [only] => go(this, ctx, inv, only),
        [] if this.core.settings.spawn_if_no_home
            && Player::new(player).has_permission("soulbasics.spawn")? =>
        {
            let spawn = super::warps::spawn_place(this, ctx)?;
            teleport::start(&this.core, ctx, player, spawn)?;
            Ok(1)
        }
        [] => fail(inv, "error.no-homes", &[]),
        many if many.iter().any(|h| h == DEFAULT) => go(this, ctx, inv, DEFAULT),
        _ => list(this, ctx, inv),
    }
}

fn go(this: &SoulBasics, ctx: &Ctx<'_>, inv: &Invocation<'_>, typed: &str) -> Result<i32> {
    let player = inv.player()?.uuid();
    let (owner, typed) = places::owner_and_home(typed.trim());
    let owner = match owner {
        Some(other) => {
            if !Player::new(player).has_permission("soulbasics.home.others")? {
                return fail(inv, "error.no-permission", &[]);
            }
            let Some((uuid, _)) = accounts::find(&this.core, other) else {
                return fail(inv, "error.no-player", &[other]);
            };
            uuid
        }
        None => player,
    };
    let place = places::name(typed).and_then(|name| {
        let key = format!("{}{name}", prefix(owner));
        this.core.store.read(|t| Place::decode(t.get(&key)?))
    });
    let Some(place) = place else {
        return fail(inv, "error.no-home", &[typed]);
    };
    teleport::start(&this.core, ctx, player, place)?;
    Ok(1)
}

fn list(this: &SoulBasics, _: &Ctx<'_>, inv: &Invocation<'_>) -> Result<i32> {
    let player = inv.player()?.uuid();
    let homes = this.core.store.read(|t| names(t, player));
    if homes.is_empty() {
        return fail(inv, "error.no-homes", &[]);
    }
    let most = match limit(this, player) {
        u32::MAX => "∞".to_owned(),
        most => most.to_string(),
    };
    let count = homes.len().to_string();
    let homes = homes.iter().map(|h| link(h, format!("/home {h}")));
    let args = vec![
        Arg::value(count),
        Arg::value(most),
        Arg::list(homes.collect()),
    ];
    messages::post(Some(player), "home.list", args);
    Ok(1)
}

fn delete(this: &SoulBasics, _: &Ctx<'_>, inv: &Invocation<'_>) -> Result<i32> {
    let player = inv.player()?.uuid();
    let typed = inv.string("name").unwrap_or_default();
    let key = places::name(typed).map(|name| format!("{}{name}", prefix(player)));
    let removed = this.core.store.update(|t| match &key {
        Some(key) if t.contains_key(key) => Ok((vec![(key.clone(), None)], ())),
        _ => Err(()),
    });
    match removed {
        Ok(()) => {
            reply(inv, "home.deleted", &[typed]);
            Ok(1)
        }
        Err(Failed::Refused(())) => fail(inv, "error.no-home", &[typed]),
        Err(Failed::Write(e)) => {
            soulshale_plugin::error!("a home could not be removed: {e}");
            fail(inv, "error.save", &[])
        }
    }
}

fn rename(this: &SoulBasics, _: &Ctx<'_>, inv: &Invocation<'_>) -> Result<i32> {
    let player = inv.player()?.uuid();
    let old = inv.string("name").unwrap_or_default();
    let (Some(from), Some(to)) = (
        places::name(old),
        places::name(inv.string("new").unwrap_or_default()),
    ) else {
        return fail(inv, "error.name", &[]);
    };
    let prefix = prefix(player);
    let (from, new_key) = (format!("{prefix}{from}"), format!("{prefix}{to}"));
    let renamed = this.core.store.update(|t| {
        if t.contains_key(&new_key) {
            return Err("error.home-exists");
        }
        let place = t.get(&from).ok_or("error.no-home")?.clone();
        Ok((
            vec![(from.clone(), None), (new_key.clone(), Some(place))],
            (),
        ))
    });
    match renamed {
        Ok(()) => {
            reply(inv, "home.renamed", &[old, &to]);
            Ok(1)
        }
        Err(Failed::Refused(key)) => fail(inv, key, &[old]),
        Err(Failed::Write(e)) => {
            soulshale_plugin::error!("a home could not be renamed: {e}");
            fail(inv, "error.save", &[])
        }
    }
}
