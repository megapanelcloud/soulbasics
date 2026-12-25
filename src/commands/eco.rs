//! `/eco give|take|set|reset`, for operators and the console.

use soulshale_plugin::{Ctx, Invocation, Result};

use super::{Loader, Node, add, amount, command, player_name, usage};
use crate::SoulBasics;
use crate::game::accounts;
use crate::logic::ledger::{Admin, Refused};
use crate::logic::money;
use crate::messages::{fail, reply};
use crate::storage::Failed;

pub fn register(load: &mut Loader) -> Result<()> {
    add(load, &["eco", "economy"], |name| {
        let with_amount = |word_: &str, change: Admin| {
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
            run(this, ctx, inv, Admin::Set, starting)
        });
        command(name, "eco")
            .executes(usage("eco"))
            .then(with_amount("give", Admin::Give))
            .then(with_amount("take", Admin::Take))
            .then(with_amount("set", Admin::Set))
            .then(Node::literal("reset").executes(usage("eco")).then(reset))
    })
}

fn run(
    this: &SoulBasics,
    _: &Ctx<'_>,
    inv: &Invocation<'_>,
    change: Admin,
    cents: money::Cents,
) -> Result<i32> {
    let core = &this.core;
    let typed = inv.string("player").unwrap_or_default();
    let Some((player, name)) = accounts::find(core, typed) else {
        return fail(inv, "error.no-player", &[typed]);
    };
    let balance = match accounts::administer(core, player, &name, change, cents) {
        Ok(done) => done.after,
        Err(Failed::Refused(Refused::Insufficient)) => {
            return fail(inv, "error.funds-of", &[&name]);
        }
        Err(Failed::Refused(Refused::Limit)) => return fail(inv, "error.limit", &[&name]),
        Err(Failed::Refused(_)) => return fail(inv, "error.amount", &[]),
        Err(Failed::Write(e)) => {
            soulshale_plugin::error!("/eco could not be written: {e}");
            return fail(inv, "error.save", &[]);
        }
    };
    reply(inv, "eco.done", &[&name, &core.money(balance)]);
    accounts::tell_changed(core, player, balance);
    Ok(1)
}
