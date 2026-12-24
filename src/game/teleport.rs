//! Every teleport of the plugin: cooldown, warmup, a safe landing, `/back` and the
//! protection after arriving.

use std::collections::HashMap;
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::{Duration, Instant};

use soulshale_plugin::abi::{game_mode, worlds::environment};
use soulshale_plugin::{Ctx, Owner, Player, Result, Uuid, World, scheduler};

use super::{accounts, blocks::Loaded, locations};
use crate::core::{Core, lock};
use crate::logic::places::Place;
use crate::logic::safety::{self, Border, Bounds};
use crate::logic::timing;
use crate::messages::send;

/// The warmup looks at the player this often, in ticks.
const WATCH: u64 = 5;
const NONE: &[&str] = &[];
/// How long a teleport is waited for, in ticks. Another plugin may have cancelled it.
const ARRIVAL: u64 = 40;
/// The first height on top of the Nether.
const NETHER_ROOF: i32 = 128;

#[derive(Default)]
pub struct Teleports {
    /// The warmup that counts for a player; a new teleport replaces it.
    warming: HashMap<u128, u64>,
    next: u64,
    cooldown: HashMap<u128, Instant>,
    /// Until when a player takes no damage.
    shields: HashMap<u128, Instant>,
}

/// Lets the damage handler return early while nobody is protected.
static SHIELDS: AtomicUsize = AtomicUsize::new(0);

pub fn forget(core: &Core, player: Uuid) {
    let mut state = lock(&core.teleports);
    state.warming.remove(&player.to_u128());
    state.shields.remove(&player.to_u128());
    SHIELDS.store(state.shields.len(), Ordering::Relaxed);
}

/// Whether this damage falls under the protection after a teleport.
pub fn protects(core: &Core, victim: Uuid, attacker: Uuid) -> bool {
    if SHIELDS.load(Ordering::Relaxed) == 0 {
        return false;
    }
    let shielded = |id: u128| {
        let mut state = lock(&core.teleports);
        let now = Instant::now();
        state.shields.retain(|_, until| *until > now);
        SHIELDS.store(state.shields.len(), Ordering::Relaxed);
        state.shields.contains_key(&id)
    };
    let is_player = |id: u128| Player::new(Uuid::from_u128(id)).name().is_ok();
    timing::protected(victim.to_u128(), attacker.to_u128(), shielded, is_player)
}

/// The key of a player's `/back` place.
pub fn back_key(player: Uuid) -> String {
    format!("back/{}", accounts::id(player))
}

pub fn remember(core: &Core, player: Uuid, place: &Place) {
    let change = (back_key(player), Some(place.encode()));
    let saved = core.store.update(|_| Ok::<_, ()>((vec![change], ())));
    if let Err(e) = saved {
        soulshale_plugin::warn!(
            "the /back place of {} is not saved: {e:?}",
            accounts::id(player)
        );
    }
}

/// Seconds a player still has to wait for the next teleport.
fn cooling(core: &Core, player: Uuid) -> Result<Option<u64>> {
    let cooldown = Duration::from_secs(core.settings.cooldown);
    if cooldown.is_zero()
        || Player::new(player).has_permission("soulbasics.teleport.cooldown.bypass")?
    {
        return Ok(None);
    }
    let last = lock(&core.teleports)
        .cooldown
        .get(&player.to_u128())
        .copied();
    Ok(last
        .and_then(|last| cooldown.checked_sub(last.elapsed()))
        .map(|left| left.as_secs() + 1))
}

struct Warmup {
    player: Uuid,
    ticket: u64,
    to: Place,
    from: Place,
    health: f64,
}

/// Teleports a player to a place; called on the player's owner.
pub fn start(core: &Arc<Core>, ctx: &Ctx<'_>, player: Uuid, to: Place) -> Result<()> {
    if let Some(left) = cooling(core, player)? {
        send(player, "error.cooldown", &[timing::duration(left)]);
        return Ok(());
    }
    let warmup = core.settings.warmup;
    if warmup == 0 || Player::new(player).has_permission("soulbasics.teleport.timer.bypass")? {
        // A warmup still running must not move the player again afterwards.
        lock(&core.teleports).warming.remove(&player.to_u128());
        return depart(core, ctx, player, to);
    }
    let ticket = {
        let mut state = lock(&core.teleports);
        state.next += 1;
        let ticket = state.next;
        state.warming.insert(player.to_u128(), ticket);
        ticket
    };
    let warming = Warmup {
        player,
        ticket,
        to,
        from: locations::here(ctx, player)?,
        health: health(ctx, player)?,
    };
    send(player, "teleport.warmup", &[timing::duration(warmup)]);
    watch(Arc::clone(core), warming, warmup * 20)
}

fn health(ctx: &Ctx<'_>, player: Uuid) -> Result<f64> {
    ctx.entity(player).health()
}

fn watch(core: Arc<Core>, mut warming: Warmup, left: u64) -> Result<()> {
    let step = left.min(WATCH);
    let owner = Owner::of_entity(warming.player);
    scheduler::run_on(owner, step, move |ctx| {
        let key = warming.player.to_u128();
        if lock(&core.teleports).warming.get(&key) != Some(&warming.ticket) {
            return Ok(());
        }
        let now = locations::here(ctx, warming.player)?;
        let health = health(ctx, warming.player)?;
        let stayed = now.world == warming.from.world
            && !timing::moved(
                [warming.from.x, warming.from.y, warming.from.z],
                [now.x, now.y, now.z],
            );
        if !stayed || health < warming.health {
            lock(&core.teleports).warming.remove(&key);
            send(warming.player, "error.warmup-cancelled", NONE);
            return Ok(());
        }
        // Healing and being hurt again counts too.
        warming.health = health;
        if left > step {
            return watch(core, warming, left - step);
        }
        lock(&core.teleports).warming.remove(&key);
        depart(&core, ctx, warming.player, warming.to)
    })?;
    Ok(())
}

/// Loads the chunks one after the other and calls `then` on the owner of the last.
fn with_chunks(
    world: World,
    mut chunks: Vec<(i32, i32)>,
    then: impl FnOnce(&Ctx<'_>) -> Result<()> + Send + 'static,
) -> Result<()> {
    let Some((x, z)) = chunks.first().copied() else {
        return Ok(());
    };
    chunks.remove(0);
    world.request_chunk(x, z, true, move |ctx| {
        if chunks.is_empty() {
            then(ctx)
        } else {
            with_chunks(world, chunks, then)
        }
    })
}

fn roof(world: World) -> Result<Option<i32>> {
    let mut roof = None;
    world.info(|info| {
        roof = (info.environment == environment::NETHER).then_some(NETHER_ROOF);
    })?;
    Ok(roof)
}

/// Loads the target and looks for a place there, on its owner.
fn depart(core: &Arc<Core>, ctx: &Ctx<'_>, player: Uuid, to: Place) -> Result<()> {
    let Ok(world) = World::find(&to.world) else {
        send(player, "error.no-world", &[to.world.as_str()]);
        return Ok(());
    };
    let mode = u32::try_from(game_mode_of(ctx, player)?).unwrap_or(game_mode::SURVIVAL);
    let careful =
        core.settings.safe_teleport && !matches!(mode, game_mode::CREATIVE | game_mode::SPECTATOR);
    let core = Arc::clone(core);
    let mut chunks = safety::chunks(to.x, to.z);
    if !careful {
        chunks.drain(..chunks.len().saturating_sub(1));
    }
    with_chunks(world, chunks.clone(), move |ctx| {
        // The neighbours were let go again after their request. They are generated and were
        // just used, so taking them back costs little.
        for &(x, z) in &chunks {
            ctx.world(world.0).load_chunk(x, z)?;
        }
        let border = ctx.world(world.0).border()?;
        let border = Border {
            x: border.center_x,
            z: border.center_z,
            diameter: border.diameter,
        };
        if !border.contains(to.x, to.z) {
            send(player, "error.border", NONE);
            return Ok(());
        }
        let target = [to.x, to.y, to.z];
        let spot = if careful {
            let bounds = Bounds {
                ceiling: roof(world)?,
                border: Some(border),
            };
            safety::find(&mut Loaded::new(ctx.world(world.0)), target, bounds)
        } else {
            Some(target)
        };
        let Some(spot) = spot else {
            send(player, "error.unsafe", NONE);
            return Ok(());
        };
        scheduler::run_on(Owner::of_entity(player), 0, move |ctx| {
            leave(&core, ctx, player, world, &to, spot)
        })?;
        Ok(())
    })
}

fn game_mode_of(ctx: &Ctx<'_>, player: Uuid) -> Result<i64> {
    ctx.player(player).game_mode()
}

/// A teleport the server was asked for and has not done yet.
struct Journey {
    player: Uuid,
    from: Place,
    world: String,
    spot: [f64; 3],
}

/// Asks for the teleport, on the player's own owner.
fn leave(
    core: &Arc<Core>,
    ctx: &Ctx<'_>,
    player: Uuid,
    world: World,
    to: &Place,
    spot: [f64; 3],
) -> Result<()> {
    // Died while the target was loading.
    if health(ctx, player)? <= 0.0 {
        return Ok(());
    }
    let from = locations::here(ctx, player)?;
    let entity = ctx.entity(player);
    if entity.vehicle()?.is_some() {
        entity.dismount()?;
    }
    Player::new(player).move_to(&locations::location(world, to, spot))?;
    let journey = Journey {
        player,
        from,
        world: to.world.clone(),
        spot,
    };
    confirm(Arc::clone(core), journey, ARRIVAL)
}

/// Waits until the player stands at the spot; `move_to` only queues the teleport.
fn confirm(core: Arc<Core>, journey: Journey, left: u64) -> Result<()> {
    let owner = Owner::of_entity(journey.player);
    scheduler::run_on(owner, 1, move |ctx| {
        let there = locations::here(ctx, journey.player).is_ok_and(|now| {
            now.world == journey.world && timing::arrived(journey.spot, [now.x, now.y, now.z])
        });
        if there {
            arrived(&core, &journey);
        } else if left > 1 {
            return confirm(core, journey, left - 1);
        }
        Ok(())
    })?;
    Ok(())
}

/// What follows only a teleport that happened.
fn arrived(core: &Core, journey: &Journey) {
    let player = journey.player.to_u128();
    let protection = core.settings.invulnerability;
    {
        let mut state = lock(&core.teleports);
        if protection > 0 {
            let until = Instant::now() + Duration::from_secs(protection);
            state.shields.insert(player, until);
            SHIELDS.store(state.shields.len(), Ordering::Relaxed);
        }
        state.cooldown.insert(player, Instant::now());
    }
    remember(core, journey.player, &journey.from);
    send(journey.player, "teleport.done", NONE);
}
