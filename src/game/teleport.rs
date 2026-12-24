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
use crate::logic::cooldown::Cooldowns;
use crate::logic::places::Place;
use crate::logic::safety::{self, Border, Bounds};
use crate::logic::timing;
use crate::messages::{Arg, action_bar, clear_action_bar, post, send};
use crate::sounds::{self, Sound};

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
    /// The number of the newest accepted teleport.
    next: u64,
    pub cooldowns: Cooldowns,
    /// Until when a player takes no damage.
    shields: HashMap<u128, Instant>,
}

/// Where a teleport goes.
pub enum Target {
    Place(Place),
    /// To wherever this player is when the teleport happens.
    Player(Uuid),
}

impl From<Place> for Target {
    fn from(place: Place) -> Self {
        Target::Place(place)
    }
}

/// An accepted teleport. However it ends without arriving, a refusal, an error or a task that
/// never runs, it is dropped, and that takes its cooldown back.
struct Trip {
    core: Arc<Core>,
    player: Uuid,
    ticket: u64,
}

impl Drop for Trip {
    fn drop(&mut self) {
        let mut state = lock(&self.core.teleports);
        state.cooldowns.failed(self.player.to_u128(), self.ticket);
    }
}

/// Lets the damage handler return early while nobody is protected.
static SHIELDS: AtomicUsize = AtomicUsize::new(0);

pub fn forget(core: &Core, player: Uuid) {
    let mut state = lock(&core.teleports);
    state.warming.remove(&player.to_u128());
    state.cooldowns.left_server(player.to_u128());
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

/// The seconds this player still has to wait before the next teleport.
pub fn wait(core: &Core, player: Uuid) -> Result<Option<u64>> {
    let cooldown = Duration::from_secs(core.settings.cooldown);
    if cooldown.is_zero()
        || Player::new(player).has_permission("soulbasics.teleport.cooldown.bypass")?
    {
        return Ok(None);
    }
    let state = lock(&core.teleports);
    let key = player.to_u128();
    Ok(state.cooldowns.left(key, cooldown, Instant::now()))
}

/// Takes the teleport on and starts the cooldown; the seconds still to wait otherwise. Only
/// the player's owner does this, so no other teleport of theirs comes in between.
fn accept(core: &Arc<Core>, player: Uuid) -> Result<std::result::Result<Trip, u64>> {
    if let Some(left) = wait(core, player)? {
        return Ok(Err(left));
    }
    let key = player.to_u128();
    let now = Instant::now();
    let mut state = lock(&core.teleports);
    // A warmup still running must not move the player again afterwards.
    state.warming.remove(&key);
    state.next += 1;
    let ticket = state.next;
    state.cooldowns.accept(key, ticket, now);
    Ok(Ok(Trip {
        core: Arc::clone(core),
        player,
        ticket,
    }))
}

struct Warmup {
    trip: Trip,
    to: Target,
    from: Place,
    health: f64,
}

/// Teleports a player; called on the player's owner.
pub fn start(core: &Arc<Core>, ctx: &Ctx<'_>, player: Uuid, to: impl Into<Target>) -> Result<()> {
    let trip = match accept(core, player)? {
        Ok(trip) => trip,
        Err(left) => {
            send(player, "error.cooldown", &[timing::duration(left)]);
            return Ok(());
        }
    };
    let to = to.into();
    let warmup = core.settings.warmup;
    if warmup == 0 || Player::new(player).has_permission("soulbasics.teleport.timer.bypass")? {
        return depart(ctx, trip, to);
    }
    let warming = Warmup {
        to,
        from: locations::here(ctx, player)?,
        health: health(ctx, player)?,
        trip,
    };
    lock(&core.teleports)
        .warming
        .insert(player.to_u128(), warming.trip.ticket);
    send(player, "teleport.warmup", &[timing::duration(warmup)]);
    countdown(player, warmup * 20);
    watch(warming, warmup * 20)
}

/// Shows the seconds left above the hotbar, once a second.
fn countdown(player: Uuid, ticks: u64) {
    if ticks > 0 && ticks.is_multiple_of(20) {
        let left = timing::duration(ticks / 20);
        action_bar(player, "teleport.countdown", &[&left]);
    }
}

fn health(ctx: &Ctx<'_>, player: Uuid) -> Result<f64> {
    ctx.entity(player).health()
}

fn watch(mut warming: Warmup, left: u64) -> Result<()> {
    let step = left.min(WATCH);
    let player = warming.trip.player;
    scheduler::run_on(Owner::of_entity(player), step, move |ctx| {
        let key = player.to_u128();
        let core = Arc::clone(&warming.trip.core);
        if lock(&core.teleports).warming.get(&key) != Some(&warming.trip.ticket) {
            return Ok(());
        }
        let now = locations::here(ctx, player)?;
        let health = health(ctx, player)?;
        let stayed = now.world == warming.from.world
            && !timing::moved(
                [warming.from.x, warming.from.y, warming.from.z],
                [now.x, now.y, now.z],
            );
        if !stayed || health < warming.health {
            lock(&core.teleports).warming.remove(&key);
            clear_action_bar(player);
            send(player, "error.warmup-cancelled", NONE);
            return Ok(());
        }
        // Healing and being hurt again counts too.
        warming.health = health;
        countdown(player, left - step);
        if left > step {
            return watch(warming, left - step);
        }
        lock(&core.teleports).warming.remove(&key);
        depart(ctx, warming.trip, warming.to)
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

/// Finds where the target is now, on the player's owner.
fn depart(ctx: &Ctx<'_>, trip: Trip, to: Target) -> Result<()> {
    let other = match to {
        Target::Place(place) => return load(ctx, trip, place),
        Target::Player(other) => other,
    };
    let player = trip.player;
    let gone = lock(&trip.core.leaving).contains(&other.to_u128());
    if gone || Player::new(other).name().is_err() {
        let name = accounts::name(&trip.core, other);
        send(player, "error.tpa-gone", &[name]);
        return Ok(());
    }
    scheduler::run_on(Owner::of_entity(other), 0, move |ctx| {
        let place = locations::here(ctx, other)?;
        scheduler::run_on(Owner::of_entity(player), 0, move |ctx| {
            load(ctx, trip, place)
        })?;
        Ok(())
    })?;
    Ok(())
}

/// Loads the place and looks for a safe spot there, on its owner.
fn load(ctx: &Ctx<'_>, trip: Trip, to: Place) -> Result<()> {
    let player = trip.player;
    let Ok(world) = World::find(&to.world) else {
        let args = vec![Arg::world(&to.world)];
        post(Some(player), "error.no-world", args);
        return Ok(());
    };
    let mode = u32::try_from(game_mode_of(ctx, player)?).unwrap_or(game_mode::SURVIVAL);
    let careful = trip.core.settings.safe_teleport
        && !matches!(mode, game_mode::CREATIVE | game_mode::SPECTATOR);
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
            leave(ctx, trip, world, &to, spot)
        })?;
        Ok(())
    })
}

fn game_mode_of(ctx: &Ctx<'_>, player: Uuid) -> Result<i64> {
    ctx.player(player).game_mode()
}

/// A teleport the server was asked for and has not done yet.
struct Journey {
    trip: Trip,
    from: Place,
    world: String,
    spot: [f64; 3],
}

/// Asks for the teleport, on the player's own owner.
fn leave(ctx: &Ctx<'_>, trip: Trip, world: World, to: &Place, spot: [f64; 3]) -> Result<()> {
    let player = trip.player;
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
        trip,
        from,
        world: to.world.clone(),
        spot,
    };
    confirm(journey, ARRIVAL)
}

/// Waits until the player stands at the spot; `move_to` only queues the teleport.
fn confirm(journey: Journey, left: u64) -> Result<()> {
    let player = journey.trip.player;
    scheduler::run_on(Owner::of_entity(player), 1, move |ctx| {
        let there = locations::here(ctx, player).is_ok_and(|now| {
            now.world == journey.world && timing::arrived(journey.spot, [now.x, now.y, now.z])
        });
        if there {
            arrived(&journey);
        } else if left > 1 {
            return confirm(journey, left - 1);
        }
        Ok(())
    })?;
    Ok(())
}

/// What follows only a teleport that happened.
fn arrived(journey: &Journey) {
    let Trip {
        core,
        player,
        ticket,
    } = &journey.trip;
    let key = player.to_u128();
    let protection = core.settings.invulnerability;
    {
        let mut state = lock(&core.teleports);
        if protection > 0 {
            let until = Instant::now() + Duration::from_secs(protection);
            state.shields.insert(key, until);
            SHIELDS.store(state.shields.len(), Ordering::Relaxed);
        }
        state.cooldowns.arrived(key, *ticket);
    }
    remember(core, *player, &journey.from);
    action_bar(*player, "teleport.done", &[]);
    sounds::play(*player, Sound::Arrived);
}
