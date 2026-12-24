//! `/tpa`, `/tpahere`, `/tpaccept`, `/tpdeny`, `/tpacancel`, `/tptoggle`.

use std::sync::Arc;
use std::time::Instant;

use soulshale_plugin::{
    ArgType, ClickEvent, Command, Component, Ctx, Invocation, Owner, Player, Result, Uuid,
    scheduler,
};

use super::{Loader, add, command};
use crate::SoulBasics;
use crate::core::lock;
use crate::game::{accounts, locations, teleport};
use crate::logic::places::Place;
use crate::logic::requests::{Kind, Request};
use crate::messages::{self, fail, reply, send};

const OFF: &str = "tptoggle/";

fn target(name: &str) -> super::Node {
    Command::argument(name, ArgType::Player)
}

pub fn register(load: &mut Loader) -> Result<()> {
    add(load, &["tpa", "call", "tpask"], |name| {
        command(name, "tpa")
            .then(target("player").executes(|this, ctx, inv| ask(this, ctx, inv, Kind::ToTarget)))
    })?;
    add(load, &["tpahere"], |name| {
        command(name, "tpahere")
            .then(target("player").executes(|this, ctx, inv| ask(this, ctx, inv, Kind::Here)))
    })?;
    add(load, &["tpaccept", "tpyes"], |name| {
        command(name, "tpaccept")
            .executes(accept)
            .then(target("player").executes(accept))
    })?;
    add(load, &["tpdeny", "tpno"], |name| {
        command(name, "tpdeny")
            .executes(deny)
            .then(target("player").executes(deny))
    })?;
    add(load, &["tpacancel"], |name| {
        command(name, "tpacancel")
            .executes(cancel)
            .then(target("player").executes(cancel))
    })?;
    add(load, &["tptoggle"], |name| {
        command(name, "tptoggle").executes(toggle)
    })
}

fn named(inv: &Invocation<'_>) -> Option<Uuid> {
    inv.players("player").first().copied()
}

fn button(key: &str, line: String) -> Component {
    messages::component::<&str>(key, &[]).click(ClickEvent::RunCommand(line))
}

fn ask(this: &SoulBasics, ctx: &Ctx<'_>, inv: &Invocation<'_>, kind: Kind) -> Result<i32> {
    let from = inv.player()?.uuid();
    let Some(to) = named(inv) else {
        return fail(inv, "error.no-player", &[""]);
    };
    let name = accounts::name(&this.core, to);
    if to.to_u128() == from.to_u128() {
        return fail(inv, "error.tpa-self", &[]);
    }
    let off = format!("{OFF}{}", accounts::id(to));
    if this.core.store.read(|t| t.contains_key(&off)) {
        return fail(inv, "error.tpa-off", &[&name]);
    }
    let here = match kind {
        Kind::Here => Some(locations::here(ctx, from)?),
        Kind::ToTarget => None,
    };
    lock(&this.core.requests).add(from.to_u128(), to.to_u128(), kind, here, Instant::now());
    reply(inv, "tpa.sent", &[&name]);
    let sender = accounts::name(&this.core, from);
    let key = match kind {
        Kind::ToTarget => "tpa.asks",
        Kind::Here => "tpa.asks-here",
    };
    send(to, key, &[sender.as_str()]);
    let buttons = button("tpa.accept-button", format!("/tpaccept {sender}"))
        .append(Component::text(" "))
        .append(button("tpa.deny-button", format!("/tpdeny {sender}")));
    Player::new(to).send(buttons)?;
    Ok(1)
}

fn take(this: &SoulBasics, inv: &Invocation<'_>, to: Uuid) -> Option<Request<Option<Place>>> {
    let from = named(inv).map(Uuid::to_u128);
    lock(&this.core.requests).take(to.to_u128(), from, Instant::now())
}

fn accept(this: &SoulBasics, ctx: &Ctx<'_>, inv: &Invocation<'_>) -> Result<i32> {
    let player = inv.player()?.uuid();
    let Some(request) = take(this, inv, player) else {
        return fail(inv, "error.no-request", &[]);
    };
    let other = Uuid::from_u128(request.from);
    let name = accounts::name(&this.core, other);
    reply(inv, "tpa.accepted", &[&name]);
    send(
        other,
        "tpa.was-accepted",
        &[accounts::name(&this.core, player)],
    );
    match request.payload {
        // `/tpahere`: the one who accepts goes.
        Some(place) => teleport::start(&this.core, ctx, player, place)?,
        None => {
            let place = locations::here(ctx, player)?;
            let core = Arc::clone(&this.core);
            // The one who asked goes, from their own owner.
            scheduler::run_on(Owner::of_entity(other), 0, move |ctx| {
                teleport::start(&core, ctx, other, place)
            })?;
        }
    }
    Ok(1)
}

fn deny(this: &SoulBasics, _: &Ctx<'_>, inv: &Invocation<'_>) -> Result<i32> {
    let player = inv.player()?.uuid();
    let Some(request) = take(this, inv, player) else {
        return fail(inv, "error.no-request", &[]);
    };
    let other = Uuid::from_u128(request.from);
    reply(inv, "tpa.denied", &[&accounts::name(&this.core, other)]);
    send(
        other,
        "tpa.was-denied",
        &[accounts::name(&this.core, player)],
    );
    Ok(1)
}

fn cancel(this: &SoulBasics, _: &Ctx<'_>, inv: &Invocation<'_>) -> Result<i32> {
    let player = inv.player()?.uuid();
    let to = named(inv).map(Uuid::to_u128);
    let count = lock(&this.core.requests).cancel(player.to_u128(), to, Instant::now());
    if count == 0 {
        return fail(inv, "error.no-request", &[]);
    }
    reply(inv, "tpa.cancelled", &[&count.to_string()]);
    Ok(1)
}

fn toggle(this: &SoulBasics, _: &Ctx<'_>, inv: &Invocation<'_>) -> Result<i32> {
    let key = format!("{OFF}{}", accounts::id(inv.player()?.uuid()));
    let now_off = this.core.store.update(|t| {
        let off = !t.contains_key(&key);
        let value = off.then(|| "off".to_owned());
        Ok::<_, ()>((vec![(key.clone(), value)], off))
    });
    match now_off {
        Ok(true) => reply(inv, "tpa.off", &[]),
        Ok(false) => reply(inv, "tpa.on", &[]),
        Err(e) => {
            soulshale_plugin::error!("/tptoggle could not be written: {e:?}");
            return fail(inv, "error.save", &[]);
        }
    }
    Ok(1)
}
