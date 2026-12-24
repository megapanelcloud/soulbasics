//! `/warp`, `/warps`, `/setwarp`, `/delwarp`, `/warpinfo`, `/spawn`, `/setspawn`.

use soulshale_plugin::{Ctx, Invocation, Player, Result, Sender, SuggestRequest, World};

use super::{Loader, add, command, matching, usage, word};
use crate::SoulBasics;
use crate::game::{locations, teleport};
use crate::logic::ledger;
use crate::logic::places::{self, Place};
use crate::messages::{self, Arg, fail, link, player_of, reply};
use crate::storage::Failed;

const WARP: &str = "warp/";
const SPAWN: &str = "spawn";

pub fn register(load: &mut Loader) -> Result<()> {
    add(load, &["warp"], |name| {
        command(name, "warp")
            .executes(list)
            .then(word("name").suggests(suggest_listed).executes(go))
    })?;
    add(load, &["warps"], |name| {
        command(name, "warp.list").executes(list)
    })?;
    add(load, &["setwarp", "createwarp"], |name| {
        command(name, "setwarp")
            .executes(usage("setwarp"))
            .then(word("name").executes(set))
    })?;
    add(load, &["delwarp", "remwarp", "rmwarp"], |name| {
        command(name, "delwarp")
            .executes(usage("delwarp"))
            .then(word("name").suggests(suggest).executes(delete))
    })?;
    add(load, &["warpinfo"], |name| {
        command(name, "warpinfo")
            .executes(usage("warpinfo"))
            .then(word("name").suggests(suggest).executes(info))
    })?;
    add(load, &["spawn"], |name| {
        command(name, "spawn").executes(spawn)
    })?;
    add(load, &["setspawn"], |name| {
        command(name, "setspawn").executes(set_spawn)
    })
}

fn names(this: &SoulBasics) -> Vec<String> {
    this.core.store.read(|t| {
        ledger::range(t, WARP)
            .map(|(name, _)| name.to_owned())
            .collect()
    })
}

fn find(this: &SoulBasics, typed: &str) -> Option<(String, Place)> {
    let name = places::name(typed)?;
    let key = format!("{WARP}{name}");
    let place = this.core.store.read(|t| Place::decode(t.get(&key)?))?;
    Some((name, place))
}

/// Whether this player may use this warp.
fn allowed(this: &SoulBasics, player: Player, name: &str) -> bool {
    !this.core.settings.per_warp_permission
        || player
            .has_permission(&format!("soulbasics.warps.{name}"))
            .unwrap_or(false)
}

/// The warps the sender may use; all of them for the console.
fn own(this: &SoulBasics, player: Option<Player>) -> Vec<String> {
    let mut warps = names(this);
    if let Some(player) = player {
        warps.retain(|name| allowed(this, player, name));
    }
    warps
}

/// Whether this player may see which warps there are; the console may.
fn may_list(player: Option<Player>) -> Result<bool> {
    player.map_or(Ok(true), |p| p.has_permission("soulbasics.warp.list"))
}

fn sender(request: &SuggestRequest<'_>) -> Option<Player> {
    match request.sender() {
        Sender::Player(player) => Some(Player::new(player)),
        _ => None,
    }
}

fn suggest(this: &SoulBasics, _: &Ctx<'_>, request: &SuggestRequest<'_>) -> Result<Vec<String>> {
    Ok(matching(own(this, sender(request)), request))
}

/// `/warp <name>` names the warps only to who may list them.
fn suggest_listed(
    this: &SoulBasics,
    ctx: &Ctx<'_>,
    request: &SuggestRequest<'_>,
) -> Result<Vec<String>> {
    if !may_list(sender(request))? {
        return Ok(Vec::new());
    }
    suggest(this, ctx, request)
}

fn list(this: &SoulBasics, _: &Ctx<'_>, inv: &Invocation<'_>) -> Result<i32> {
    if !may_list(inv.player().ok())? {
        return fail(inv, "error.no-permission", &[]);
    }
    let warps = own(this, inv.player().ok());
    if warps.is_empty() {
        return fail(inv, "error.no-warps", &[]);
    }
    let warps = warps.iter().map(|w| link(w, format!("/warp {w}")));
    let args = vec![Arg::list(warps.collect())];
    messages::post(player_of(inv), "warp.list", args);
    Ok(1)
}

fn go(this: &SoulBasics, ctx: &Ctx<'_>, inv: &Invocation<'_>) -> Result<i32> {
    let player = inv.player()?;
    let typed = inv.string("name").unwrap_or_default();
    let Some((name, place)) = find(this, typed) else {
        return fail(inv, "error.no-warp", &[typed]);
    };
    if !allowed(this, player, &name) {
        return fail(inv, "error.no-permission", &[]);
    }
    teleport::start(&this.core, ctx, player.uuid(), place)?;
    Ok(1)
}

/// Writes or removes one key; the refusal is a removal of what is not there.
fn save(this: &SoulBasics, inv: &Invocation<'_>, key: String, value: Option<String>) -> bool {
    let saved = this.core.store.update(|t| {
        if value.is_none() && !t.contains_key(&key) {
            return Err(());
        }
        Ok((vec![(key.clone(), value.clone())], ()))
    });
    if let Err(Failed::Write(e)) = &saved {
        soulshale_plugin::error!("{key} could not be written: {e}");
        reply(inv, "error.save", &[]);
    }
    saved.is_ok()
}

fn set(this: &SoulBasics, ctx: &Ctx<'_>, inv: &Invocation<'_>) -> Result<i32> {
    let player = inv.player()?.uuid();
    let Some(name) = places::name(inv.string("name").unwrap_or_default()) else {
        return fail(inv, "error.name", &[]);
    };
    let place = locations::here(ctx, player)?.encode();
    if !save(this, inv, format!("{WARP}{name}"), Some(place)) {
        return Ok(0);
    }
    reply(inv, "warp.set", &[&name]);
    Ok(1)
}

fn delete(this: &SoulBasics, _: &Ctx<'_>, inv: &Invocation<'_>) -> Result<i32> {
    let typed = inv.string("name").unwrap_or_default();
    let Some((name, _)) = find(this, typed) else {
        return fail(inv, "error.no-warp", &[typed]);
    };
    if !save(this, inv, format!("{WARP}{name}"), None) {
        return Ok(0);
    }
    reply(inv, "warp.deleted", &[&name]);
    Ok(1)
}

fn info(this: &SoulBasics, _: &Ctx<'_>, inv: &Invocation<'_>) -> Result<i32> {
    let typed = inv.string("name").unwrap_or_default();
    let Some((name, place)) = find(this, typed) else {
        return fail(inv, "error.no-warp", &[typed]);
    };
    // The block the warp is in.
    let [x, y, z] = [place.x, place.y, place.z].map(|n| Arg::value(format!("{:.0}", n.floor())));
    let args = vec![Arg::value(name), Arg::world(&place.world), x, y, z];
    messages::post(player_of(inv), "warp.info", args);
    Ok(1)
}

/// The place of `/setspawn`, else the overworld's spawn point.
pub fn spawn_place(this: &SoulBasics, ctx: &Ctx<'_>) -> Result<Place> {
    if let Some(place) = this.core.store.read(|t| Place::decode(t.get(SPAWN)?)) {
        return Ok(place);
    }
    let overworld = World::find("minecraft:overworld")?;
    locations::place(&ctx.world(overworld.0).spawn_point()?)
}

fn spawn(this: &SoulBasics, ctx: &Ctx<'_>, inv: &Invocation<'_>) -> Result<i32> {
    let player = inv.player()?.uuid();
    let place = spawn_place(this, ctx)?;
    teleport::start(&this.core, ctx, player, place)?;
    Ok(1)
}

fn set_spawn(this: &SoulBasics, ctx: &Ctx<'_>, inv: &Invocation<'_>) -> Result<i32> {
    let player = inv.player()?.uuid();
    let place = locations::here(ctx, player)?.encode();
    if !save(this, inv, SPAWN.to_owned(), Some(place)) {
        return Ok(0);
    }
    reply(inv, "spawn.set", &[]);
    Ok(1)
}
