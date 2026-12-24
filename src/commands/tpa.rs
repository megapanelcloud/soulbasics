//! `/tpa`, `/tpahere`, `/tpaccept`, `/tpdeny`, `/tpacancel`, `/tptoggle`.

use std::sync::Arc;
use std::time::Instant;

use soulshale_plugin::{
    ArgType, Command, Ctx, Invocation, Owner, Result, TextColor, Uuid, scheduler,
};

use super::{Loader, add, command, usage};
use crate::SoulBasics;
use crate::core::lock;
use crate::game::teleport::{self, Target};
use crate::game::{accounts, locations};
use crate::logic::requests::{Kind, Request};
use crate::logic::timing;
use crate::messages::{self, Arg, fail, reply, send};
use crate::sounds::{self, Sound};

const OFF: &str = "tptoggle/";

fn target(name: &str) -> super::Node {
    Command::argument(name, ArgType::Player)
}

pub fn register(load: &mut Loader) -> Result<()> {
    add(load, &["tpa", "call", "tpask"], |name| {
        command(name, "tpa")
            .executes(usage("tpa"))
            .then(target("player").executes(|this, ctx, inv| ask(this, ctx, inv, Kind::ToTarget)))
    })?;
    add(load, &["tpahere"], |name| {
        command(name, "tpahere")
            .executes(usage("tpahere"))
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

fn ask(this: &SoulBasics, _: &Ctx<'_>, inv: &Invocation<'_>, kind: Kind) -> Result<i32> {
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
    lock(&this.core.requests).add(from.to_u128(), to.to_u128(), kind, Instant::now());
    let sender = accounts::name(&this.core, from);
    announce(this, from, to, &sender, &name, kind);
    Ok(1)
}

/// Tells both sides about a new request, with the buttons to answer or to take it back.
fn announce(this: &SoulBasics, from: Uuid, to: Uuid, sender: &str, name: &str, kind: Kind) {
    let cancel = messages::button(
        "tpa.cancel-button",
        TextColor::GRAY,
        format!("/tpacancel {name}"),
    );
    let args = vec![Arg::value(name), Arg::styled(cancel, "")];
    messages::post(Some(from), "tpa.sent", args);
    let key = match kind {
        Kind::ToTarget => "tpa.asks",
        Kind::Here => "tpa.asks-here",
    };
    send(to, key, &[sender]);
    let accept = format!("/tpaccept {sender}");
    let deny = format!("/tpdeny {sender}");
    let lifetime = timing::duration(this.core.settings.request_lifetime);
    let expires = messages::line("tpa.expires", vec![Arg::value(lifetime)]);
    messages::buttons(
        to,
        vec![
            messages::button("tpa.accept-button", TextColor::GREEN, accept),
            messages::button("tpa.deny-button", TextColor::RED, deny),
            expires,
        ],
    );
    sounds::play(to, Sound::Request);
}

fn take(this: &SoulBasics, inv: &Invocation<'_>, to: Uuid) -> Option<Request> {
    let from = named(inv).map(Uuid::to_u128);
    lock(&this.core.requests).take(to.to_u128(), from, Instant::now())
}

/// The request this player would accept, if the one who would move may teleport now.
/// Otherwise they are told, and the request keeps waiting.
fn ready(this: &SoulBasics, inv: &Invocation<'_>, player: Uuid) -> Result<Option<Request>> {
    let from = named(inv).map(Uuid::to_u128);
    let found = lock(&this.core.requests).find(player.to_u128(), from, Instant::now());
    let Some(request) = found else {
        reply(inv, "error.no-request", &[]);
        return Ok(None);
    };
    let other = Uuid::from_u128(request.from);
    let mover = match request.kind {
        Kind::Here => player,
        Kind::ToTarget => other,
    };
    let Some(left) = teleport::wait(&this.core, mover)? else {
        return Ok(Some(request));
    };
    let left = timing::duration(left);
    match request.kind {
        Kind::Here => reply(inv, "error.tpa-wait", &[&left]),
        Kind::ToTarget => {
            let name = accounts::name(&this.core, other);
            reply(inv, "error.tpa-wait-other", &[&name, &left]);
        }
    }
    Ok(None)
}

fn accept(this: &SoulBasics, ctx: &Ctx<'_>, inv: &Invocation<'_>) -> Result<i32> {
    let player = inv.player()?.uuid();
    let Some(waiting) = ready(this, inv, player)? else {
        return Ok(0);
    };
    // The one looked at, even if another came in meanwhile.
    let taken =
        lock(&this.core.requests).take(player.to_u128(), Some(waiting.from), Instant::now());
    let Some(request) = taken else {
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
    match request.kind {
        // `/tpahere`: the one who accepts goes, to where the sender is then.
        Kind::Here => teleport::start(&this.core, ctx, player, Target::Player(other))?,
        Kind::ToTarget => {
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
