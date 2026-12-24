//! `/deletedata <player> [confirm]`: removes everything stored about a player, for privacy
//! requests.

use std::sync::Arc;

use soulshale_plugin::{Command, Ctx, Invocation, Player, Result, Uuid, scheduler};

use super::{Loader, add, command, word};
use crate::SoulBasics;
use crate::core::lock;
use crate::game::accounts;
use crate::logic::{credits, ledger, purge};
use crate::messages::{fail, player_of, reply, tell};

pub fn register(load: &mut Loader) -> Result<()> {
    add(load, &["deletedata"], |name| {
        command(name, "deletedata").then(
            word("player")
                .executes(preview)
                .then(Command::literal("confirm").executes(delete)),
        )
    })
}

/// The player that was named, if anything is stored about them and they are not here. A
/// player who is online would go on using the account that is deleted under them.
fn target(this: &SoulBasics, inv: &Invocation<'_>) -> std::result::Result<(Uuid, String), i32> {
    let typed = inv.string("player").unwrap_or_default();
    let refuse = |key: &str, name: &str| {
        reply(inv, key, &[name]);
        Err(0)
    };
    let Some((player, name)) = accounts::find(&this.core, typed) else {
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
    reply(
        inv,
        "data.confirm",
        &[
            &name,
            &core.money(balance),
            &core.money(open),
            &homes.to_string(),
            &name,
        ],
    );
    Ok(1)
}

fn delete(this: &SoulBasics, _: &Ctx<'_>, inv: &Invocation<'_>) -> Result<i32> {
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
    let key = player.to_u128();
    lock(&this.core.requests).forget(key);
    lock(&this.core.teleports).cooldowns.forget(key);
    // The old lines are still in the file until it is written anew.
    let core = Arc::clone(&this.core);
    let to = player_of(inv);
    let task = scheduler::run_async(move || match core.store.compact() {
        Ok(()) => tell(to, "data.deleted", &[&name]),
        Err(e) => {
            soulshale_plugin::error!("the data file cannot be rewritten: {e}");
            tell(to, "error.data-rewrite", &[&name]);
        }
    });
    if task.is_err() {
        return fail(inv, "error.save", &[]);
    }
    Ok(1)
}
