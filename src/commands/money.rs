//! `/balance`, `/pay`, `/paytoggle`, `/baltop`.

use soulshale_plugin::{ArgType, Command, Ctx, Invocation, Player, Result, Uuid};

use super::{Loader, add, amount, command, player_name, usage};
use crate::SoulBasics;
use crate::core::Core;
use crate::game::accounts;
use crate::game::top::{self, Board};
use crate::logic::ledger::{self, Refused};
use crate::logic::money::{self, Cents};
use crate::messages::{self, Arg, fail, look, player_of, reply, send};
use crate::sounds::{self, Sound};
use crate::storage::Failed;

const PAY_OFF: &str = "paytoggle/";

pub fn register(load: &mut Loader) -> Result<()> {
    add(load, &["balance", "bal", "money"], |name| {
        command(name, "balance").executes(own).then(
            player_name("player")
                .requires("soulbasics.balance.others")
                .executes(other),
        )
    })?;
    add(load, &["pay"], |name| {
        command(name, "pay").executes(usage("pay")).then(
            player_name("player")
                .executes(usage("pay"))
                .then(amount().executes(pay)),
        )
    })?;
    add(load, &["paytoggle"], |name| {
        command(name, "paytoggle").executes(toggle)
    })?;
    add(load, &["balancetop", "baltop"], |name| {
        command(name, "balancetop")
            .executes(|this, _, inv| top(this, inv, 1))
            .then(
                Command::argument("page", ArgType::Word).executes(|this, _, inv| {
                    let page = inv.string("page").and_then(|p| p.parse().ok());
                    top(this, inv, page.unwrap_or(1))
                }),
            )
    })
}

fn balance(this: &SoulBasics, player: Uuid) -> Option<Cents> {
    this.core
        .store
        .read(|t| ledger::balance(t, &accounts::id(player)))
}

fn own(this: &SoulBasics, _: &Ctx<'_>, inv: &Invocation<'_>) -> Result<i32> {
    let player = inv.player()?.uuid();
    let Some(cents) = balance(this, player) else {
        return fail(inv, "error.no-account", &[]);
    };
    reply(inv, "money.balance", &[&this.core.money(cents)]);
    Ok(1)
}

fn other(this: &SoulBasics, _: &Ctx<'_>, inv: &Invocation<'_>) -> Result<i32> {
    let typed = inv.string("player").unwrap_or_default();
    let Some((player, name)) = accounts::find(&this.core, typed) else {
        return fail(inv, "error.no-player", &[typed]);
    };
    let Some(cents) = balance(this, player) else {
        return fail(inv, "error.no-account", &[]);
    };
    reply(inv, "money.balance-of", &[&name, &this.core.money(cents)]);
    Ok(1)
}

fn pay(this: &SoulBasics, _: &Ctx<'_>, inv: &Invocation<'_>) -> Result<i32> {
    let core = &this.core;
    let from = inv.player()?.uuid();
    let typed = inv.string("player").unwrap_or_default();
    let Some(cents) = money::parse(inv.string("amount").unwrap_or_default().trim()) else {
        return fail(inv, "error.amount", &[]);
    };
    if cents < core.settings.minimum_pay.max(1) {
        let least = core.money(core.settings.minimum_pay.max(1));
        return fail(inv, "error.minimum-pay", &[&least]);
    }
    let Some((to, name)) = accounts::find(core, typed) else {
        return fail(inv, "error.no-player", &[typed]);
    };
    if to.to_u128() == from.to_u128() {
        return fail(inv, "error.pay-self", &[]);
    }
    // A player the server knows but this plugin has not seen gets an account now.
    if let Err(e) = accounts::open(core, to, Some(&name)) {
        soulshale_plugin::error!("no account for {name}: {e:?}");
        return fail(inv, "error.save", &[]);
    }
    let (payer, payee) = (accounts::id(from), accounts::id(to));
    let max = core.settings.max_balance;
    let paid = core.store.update(|t| {
        if t.contains_key(&format!("{PAY_OFF}{payee}")) {
            return Err(None);
        }
        let changes = ledger::transfer(t, &payer, &payee, cents, max).map_err(Some)?;
        Ok((changes, ()))
    });
    let amount = core.money(cents);
    match paid {
        Ok(()) => {
            reply(inv, "money.paid", &[&amount, &name]);
            if Player::new(to).name().is_ok() {
                let payer = accounts::name(core, from);
                send(to, "money.received", &[amount.as_str(), payer.as_str()]);
                sounds::play(to, Sound::Gain);
            }
            Ok(1)
        }
        Err(Failed::Refused(None)) => fail(inv, "error.pay-off", &[&name]),
        Err(Failed::Refused(Some(Refused::Insufficient))) => {
            let has = core.money(balance(this, from).unwrap_or(0));
            fail(inv, "error.funds", &[&has])
        }
        Err(Failed::Refused(Some(Refused::Pending))) => fail(inv, "error.pending", &[]),
        Err(Failed::Refused(Some(Refused::Limit))) => fail(inv, "error.limit", &[&name]),
        Err(Failed::Refused(Some(_))) => fail(inv, "error.no-account", &[]),
        Err(Failed::Write(e)) => {
            soulshale_plugin::error!("a payment could not be written: {e}");
            fail(inv, "error.save", &[])
        }
    }
}

fn toggle(this: &SoulBasics, _: &Ctx<'_>, inv: &Invocation<'_>) -> Result<i32> {
    let key = format!("{PAY_OFF}{}", accounts::id(inv.player()?.uuid()));
    let now_off = this.core.store.update(|t| {
        let off = !t.contains_key(&key);
        let value = off.then(|| "off".to_owned());
        Ok::<_, ()>((vec![(key.clone(), value)], off))
    });
    match now_off {
        Ok(true) => reply(inv, "money.pay-off", &[]),
        Ok(false) => reply(inv, "money.pay-on", &[]),
        Err(e) => {
            soulshale_plugin::error!("/paytoggle could not be written: {e:?}");
            return fail(inv, "error.save", &[]);
        }
    }
    Ok(1)
}

fn top(this: &SoulBasics, inv: &Invocation<'_>, page: usize) -> Result<i32> {
    let to = player_of(inv);
    top::fresh(&this.core, move |core, board| {
        show_top(core, board, to, page)
    });
    Ok(1)
}

fn show_top(core: &Core, board: &Board, to: Option<Uuid>, page: usize) {
    let size = core.settings.baltop_size;
    let pages = board.accounts.len().div_ceil(size).max(1);
    let page = page.clamp(1, pages);
    let header = [page.to_string(), pages.to_string(), core.money(board.total)];
    messages::post(to, "money.top-header", header.map(Arg::value).into());
    let start = (page - 1) * size;
    for (rank, (name, cents)) in board.accounts.iter().enumerate().skip(start).take(size) {
        let rank = (rank + 1).to_string();
        let args = [rank.as_str(), name, &core.money(*cents)];
        messages::post_line(to, "money.top-line", args.map(Arg::value).into());
    }
    if let Some(player) = to {
        pager(player, page, pages);
    }
}

/// The buttons to the pages before and after this one.
fn pager(player: Uuid, page: usize, pages: usize) {
    let mut buttons = Vec::new();
    let to_page =
        |key, page: usize| messages::button(key, look().color, format!("/balancetop {page}"));
    if page > 1 {
        buttons.push(to_page("money.previous-button", page - 1));
    }
    if page < pages {
        buttons.push(to_page("money.next-button", page + 1));
    }
    messages::buttons(player, buttons);
}
