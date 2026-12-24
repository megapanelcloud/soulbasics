//! Writing a player's data file after another plugin moved their money. The file then shows
//! the number of the newest open credit together with the inventory without the sold items.

use std::sync::Arc;
use std::time::Instant;

use soulshale_plugin::{Ctx, Error, OfflinePlayer, Owner, Player, Result, Uuid, raw, scheduler};

use crate::core::{Core, lock};
use crate::game::credits;
use crate::logic::saves::{Found, Step};

/// How long after a write for money already taken its file is looked for, in ticks.
const CHECK: u64 = 20;
/// How often the players left to the retries are seen to, in ticks.
const ROUND: u64 = 2;

/// Another plugin moved this player's money, most likely for items. The number goes on the
/// player at once, so that whatever is saved from then on carries it with the inventory. The
/// write follows on the next tick; for someone paid all the time it is paced, except
/// `at_once`: money already taken is not protected by an open credit.
pub fn soon(core: &Arc<Core>, player: Uuid, at_once: bool) {
    // A task for a player who is not here would never run.
    if Player::new(player).name().is_err() {
        return;
    }
    mark_now(core, player);
    let key = player.to_u128();
    if !lock(&core.pace).moved(key, at_once) {
        return;
    }
    let shared = Arc::clone(core);
    let task = scheduler::run_on(Owner::of_entity(player), 1, move |ctx| {
        let step = lock(&shared.pace).next_tick(key, Instant::now());
        run(&shared, ctx, player, step)
    });
    if task.is_err() {
        lock(&core.pace).not_queued(key);
    }
}

/// Puts the number on the player as soon as the caller is done, in the same tick where the
/// server can: a write of the server's own may come before the next one.
fn mark_now(core: &Arc<Core>, player: Uuid) {
    let key = player.to_u128();
    if !lock(&core.pace).wants_mark(key) {
        return;
    }
    let shared = Arc::clone(core);
    let task = scheduler::run_on(Owner::of_entity(player), 0, move |ctx| {
        lock(&shared.pace).mark_done(key);
        credits::mark(&shared, ctx, player)
    });
    if task.is_err() {
        lock(&core.pace).mark_done(key);
    }
}

fn run(core: &Arc<Core>, ctx: &Ctx<'_>, player: Uuid, step: Step) -> Result<()> {
    let marked = credits::mark(core, ctx, player);
    match step {
        // After a failure the retries write for this player, at their own pace.
        Step::Save if !lock(&core.retries).holds(player.to_u128()) => {
            return match marked.and_then(|()| write(core, ctx, player)) {
                Ok(()) => check_later(core, player),
                Err(e) => {
                    refused(core, player, &e);
                    Ok(())
                }
            };
        }
        Step::Wait(ticks) => {
            let shared = Arc::clone(core);
            scheduler::run_on(Owner::of_entity(player), ticks, move |ctx| {
                let step = lock(&shared.pace).pause_over(player.to_u128(), Instant::now());
                run(&shared, ctx, player, step)
            })?;
        }
        Step::Save | Step::Nothing => {}
    }
    marked
}

/// Money already taken is protected by nothing but the write. `save_live` may only hand the
/// data to the next joint world save, so its `Ok` does not mean that it is on disk yet.
fn check_later(core: &Arc<Core>, player: Uuid) -> Result<()> {
    if !lock(&core.pace).wants_check(player.to_u128()) {
        return Ok(());
    }
    let shared = Arc::clone(core);
    scheduler::run_on(Owner::of_entity(player), CHECK, move |_| {
        let key = player.to_u128();
        let there = on_disk(player);
        let found = lock(&shared.pace).checked(key, there, Instant::now());
        match found {
            Found::OnDisk => {
                let over = lock(&shared.retries).saved();
                tell_over(over);
            }
            Found::TooEarly => return check_later(&shared, player),
            Found::Missing => lock(&shared.retries).missing(key, Instant::now()),
        }
        Ok(())
    })?;
    Ok(())
}

fn on_disk(player: Uuid) -> bool {
    OfflinePlayer::of(player).data_on_disk().unwrap_or(false)
}

/// The server's own lines name every failed write; this warns once until it is over.
fn refused(core: &Core, player: Uuid, error: &Error) {
    if lock(&core.retries).refused(player.to_u128(), Instant::now()) {
        warn_unsaved(error);
    }
}

fn warn_unsaved(why: impl std::fmt::Display) {
    soulshale_plugin::warn!(
        "player data cannot be saved, trying again less and less often until it can: {why}"
    );
}

fn tell_over(over: bool) {
    if over {
        soulshale_plugin::info!("player data is saved again");
    }
}

/// Sees to the players left to the retries, in the background.
pub fn watch(core: &Arc<Core>) -> Result<()> {
    let shared = Arc::clone(core);
    scheduler::every(Owner::Background, ROUND, ROUND, move |_| retry(&shared))?;
    Ok(())
}

/// Lets go of the players whose data is on disk by now, and starts the next try.
fn retry(core: &Arc<Core>) -> Result<()> {
    let now = Instant::now();
    let held = lock(&core.retries).due_looks(now);
    for key in held {
        let player = Uuid::from_u128(key);
        let there = on_disk(player);
        let seen = lock(&core.retries).seen(key, there, now);
        tell_over(seen.over);
        if seen.write {
            soon(core, player, true);
        }
    }
    let Some((key, warn)) = lock(&core.retries).turn(now) else {
        return Ok(());
    };
    if warn {
        warn_unsaved("it has not reached the disk");
    }
    let shared = Arc::clone(core);
    let player = Uuid::from_u128(key);
    scheduler::run_on(Owner::of_entity(player), 0, move |ctx| {
        let done = credits::mark(&shared, ctx, player).and_then(|()| write(&shared, ctx, player));
        match done {
            Ok(()) => lock(&shared.retries).taken(key),
            Err(e) => refused(&shared, player, &e),
        }
        Ok(())
    })?;
    Ok(())
}

fn write(core: &Core, ctx: &Ctx<'_>, player: Uuid) -> Result<()> {
    raw::players::save_live(ctx, player)?;
    credits::written(core, player);
    Ok(())
}

/// A player leaves: the number goes on them for the save the server makes then. A write still
/// to come happens now, so that the money is safe without waiting for that save.
pub fn leaving(core: &Core, ctx: &Ctx<'_>, player: Uuid) {
    let unwritten = lock(&core.pace).forget(player.to_u128());
    let held = lock(&core.retries).forget(player.to_u128());
    let done = credits::mark(core, ctx, player).and_then(|()| match unwritten || held {
        true => write(core, ctx, player),
        false => Ok(()),
    });
    if let Err(e) = done
        && lock(&core.retries).warn()
    {
        warn_unsaved(e);
    }
}
