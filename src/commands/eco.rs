//! `/eco give|take|set|reset`, for operators and the console.

use soulshale_plugin::{Ctx, Invocation, Player, Result};

use super::{Loader, Node, add, amount, command, player_name, usage};
use crate::SoulBasics;
use crate::game::accounts;
use crate::logic::ledger::{self, Refused};
use crate::logic::money;
use crate::messages::{fail, reply, send};
use crate::storage::Failed;

#[derive(Clone, Copy, PartialEq)]
enum Change {
    Give,
    Take,
    Set,
}

pub fn register(load: &mut Loader) -> Result<()> {
    add(load, &["eco", "economy"], |name| {
        let with_amount = |word_: &str, change: Change| {
            let amount = amount().executes(
                move |this: &SoulBasics, ctx: &Ctx<'_>, inv: &Invocation<'_>| {
                    let typed = inv.string("amount").unwrap_or_default().trim();
                    let Some(cents) = money::parse(typed) else {
                        return fail(inv, "error.amount", &[]);
                    };
                    run(this, ctx, inv, change, cents)
                },
            );
            Node::literal(word_)
                .executes(usage("eco"))
                .then(player_name("player").executes(usage("eco")).then(amount))
        };
        let reset = player_name("player").executes(|this, ctx, inv| {
            let starting = this.core.settings.starting_balance;
            run(this, ctx, inv, Change::Set, starting)
        });
        command(name, "eco")
            .executes(usage("eco"))
            .then(with_amount("give", Change::Give))
            .then(with_amount("take", Change::Take))
            .then(with_amount("set", Change::Set))
            .then(Node::literal("reset").executes(usage("eco")).then(reset))
    })
}

fn run(
    this: &SoulBasics,
    _: &Ctx<'_>,
    inv: &Invocation<'_>,
    change: Change,
    cents: money::Cents,
) -> Result<i32> {
    let core = &this.core;
    let typed = inv.string("player").unwrap_or_default();
    let Some((player, name)) = accounts::find(core, typed) else {
        return fail(inv, "error.no-player", &[typed]);
    };
    if let Err(e) = accounts::open(core, player, Some(&name)) {
        soulshale_plugin::error!("no account for {name}: {e:?}");
        return fail(inv, "error.save", &[]);
    }
    let id = accounts::id(player);
    let max = core.settings.max_balance;
    let done = core.store.update(|t| {
        let changes = match change {
            Change::Give => vec![ledger::deposit(t, &id, cents, max)?],
            Change::Take => ledger::take(t, &id, cents)?,
            Change::Set => ledger::set(t, &id, cents, max)?,
        };
        Ok((changes, ()))
    });
    match done {
        Ok(()) => {}
        Err(Failed::Refused(Refused::Insufficient)) => {
            return fail(inv, "error.funds-of", &[&name]);
        }
        Err(Failed::Refused(Refused::Limit)) => return fail(inv, "error.limit", &[&name]),
        Err(Failed::Refused(_)) => return fail(inv, "error.amount", &[]),
        Err(Failed::Write(e)) => {
            soulshale_plugin::error!("/eco could not be written: {e}");
            return fail(inv, "error.save", &[]);
        }
    }
    let balance = core
        .store
        .read(|t| ledger::balance(t, &id))
        .unwrap_or_default();
    let balance = core.money(balance);
    reply(inv, "eco.done", &[&name, &balance]);
    if Player::new(player).name().is_ok() {
        send(player, "eco.changed", &[balance.as_str()]);
    }
    Ok(1)
}
