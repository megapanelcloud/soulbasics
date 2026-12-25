//! `/deletedata <player|uuid> [confirm]`: removes everything stored about a player, for privacy
//! requests. Only a UUID is confirmed: a name may have passed to someone else.

use std::sync::Arc;

use soulshale_plugin::{
    Command, Ctx, Invocation, OfflinePlayer, Player, Result, TextColor, Uuid, scheduler,
};

use super::{Loader, add, command, usage, word};
use crate::SoulBasics;
use crate::core::lock;
use crate::game::accounts;
use crate::logic::{credits, ids, ledger, purge};
use crate::messages::{self, Arg, fail, player_of, reply, tell};

pub fn register(load: &mut Loader) -> Result<()> {
    add(load, &["deletedata"], |name| {
        command(name, "deletedata")
            .executes(usage("deletedata"))
            .then(
                word("player")
                    .executes(preview)
                    .then(Command::literal("confirm").executes(delete)),
            )
    })
}

/// The player that was named or whose UUID was given, if anything is stored about them and
/// they are not here. A player who is online would go on using the account that is deleted
/// under them.
fn target(this: &SoulBasics, inv: &Invocation<'_>) -> std::result::Result<(Uuid, String), i32> {
    let typed = inv.string("player").unwrap_or_default();
    let refuse = |key: &str, name: &str| {
        reply(inv, key, &[name]);
        Err(0)
    };
    let found = match ids::parse(typed) {
        Some(id) => Some(by_uuid(this, Uuid::from_u128(id))),
        None => accounts::find(&this.core, typed),
    };
    let Some((player, name)) = found else {
        return refuse("error.no-player", typed);
    };
    if Player::new(player).name().is_ok() {
        return refuse("error.data-online", &name);
    }
    let id = accounts::id(player);
    if this.core.store.read(|t| purge::changes(t, &id).is_empty()) {
        return refuse("error.data-none", &name);
    }
    Ok((player, name))
}

/// The player of a UUID with their name; the UUID stands in when no name is known, as for
/// someone whose name has passed on.
fn by_uuid(this: &SoulBasics, player: Uuid) -> (Uuid, String) {
    let id = accounts::id(player);
    let name = this
        .core
        .store
        .read(|t| ledger::name(t, &id).map(str::to_owned))
        .or_else(|| OfflinePlayer::of(player).name().ok().flatten())
        .unwrap_or_else(|| ids::format(player.to_u128()));
    (player, name)
}

/// Says what would be deleted.
fn preview(this: &SoulBasics, _: &Ctx<'_>, inv: &Invocation<'_>) -> Result<i32> {
    let (player, name) = match target(this, inv) {
        Ok(found) => found,
        Err(code) => return Ok(code),
    };
    let id = accounts::id(player);
    let (balance, open, homes) = this.core.store.read(|t| {
        let balance = ledger::balance(t, &id).unwrap_or(0);
        (balance, credits::total(t, &id), purge::homes(t, &id))
    });
    let core = &this.core;
    let uuid = ids::format(player.to_u128());
    let line = format!("/deletedata {uuid} confirm");
    let args = vec![
        Arg::value(name),
        Arg::value(uuid),
        Arg::value(core.money(balance)),
        Arg::value(core.money(open)),
        Arg::value(homes.to_string()),
        Arg::command(line.clone()),
    ];
    let to = player_of(inv);
    messages::post(to, "data.confirm", args);
    if let Some(sender) = to {
        let button = messages::suggest_button("data.confirm-button", TextColor::RED, line);
        messages::buttons(sender, vec![button]);
    }
    Ok(1)
}

fn delete(this: &SoulBasics, ctx: &Ctx<'_>, inv: &Invocation<'_>) -> Result<i32> {
    // Behind a name may be another account than the one a preview showed.
    if inv.string("player").and_then(ids::parse).is_none() {
        return preview(this, ctx, inv);
    }
    let (player, name) = match target(this, inv) {
        Ok(found) => found,
        Err(code) => return Ok(code),
    };
    let id = accounts::id(player);
    let done = this
        .core
        .store
        .update(|t| Ok::<_, ()>((purge::changes(t, &id), ())));
    if let Err(e) = done {
        soulshale_plugin::error!("player data could not be deleted: {e:?}");
        return fail(inv, "error.save", &[]);
    }
    // Someone who joined since they were seen to be offline has lost their new session's
    // account with it.
    if let Ok(joined) = Player::new(player).name()
        && let Err(e) = accounts::open(&this.core, player, Some(&joined))
    {
        soulshale_plugin::error!("no account for {joined}: {e:?}");
    }
    let key = player.to_u128();
    lock(&this.core.requests).forget(key);
    lock(&this.core.teleports).cooldowns.forget(key);
    // The old lines are still in the file until it is written anew.
    let core = Arc::clone(&this.core);
    let to = player_of(inv);
    let deleted = name.clone();
    let mark = ids::format(key);
    let rewrite = move || {
        core.store.compact()?;
        core.store.kept.forget(&mark)
    };
    let task = scheduler::run_async(move || match rewrite() {
        Ok(()) => tell(to, "data.deleted", &[&name]),
        Err(e) => {
            soulshale_plugin::error!("the data files cannot be rewritten: {e}");
            tell(to, "error.data-rewrite", &[&name]);
        }
    });
    if task.is_err() {
        return fail(inv, "error.data-rewrite", &[&deleted]);
    }
    Ok(1)
}
