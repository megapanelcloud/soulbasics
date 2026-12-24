//! Writing a player's data file after another plugin moved their money. The file then shows
//! the number of the newest open credit together with the inventory without the sold items.

use std::sync::Arc;
use std::time::Instant;

use soulshale_plugin::{Ctx, OfflinePlayer, Owner, Player, Result, Uuid, raw, scheduler};

use crate::core::{Core, lock};
use crate::game::credits;
use crate::logic::saves::Step;

/// How long after a write for money already taken its file is looked for, in ticks.
const CHECK: u64 = 20;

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
        Step::Save => {
            let written = marked.and_then(|()| write(core, ctx, player));
            if written.is_err() {
                lock(&core.pace).failed(player.to_u128());
            }
            return written.and(check_later(core, player));
        }
        Step::Wait(ticks) => {
            let shared = Arc::clone(core);
            scheduler::run_on(Owner::of_entity(player), ticks, move |ctx| {
                let step = lock(&shared.pace).pause_over(player.to_u128(), Instant::now());
                run(&shared, ctx, player, step)
            })?;
        }
        Step::Nothing => {}
    }
    marked
}

/// Money already taken is protected by nothing but the write. The server may accept one and
/// fail to finish it, so the data is looked for on disk and written again until it is there.
fn check_later(core: &Arc<Core>, player: Uuid) -> Result<()> {
    if !lock(&core.pace).wants_check(player.to_u128()) {
        return Ok(());
    }
    let shared = Arc::clone(core);
    scheduler::run_on(Owner::of_entity(player), CHECK, move |ctx| {
        let on_disk = OfflinePlayer::of(player).data_on_disk().unwrap_or(false);
        let step = lock(&shared.pace).checked(player.to_u128(), on_disk, Instant::now());
        run(&shared, ctx, player, step)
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
    let done = credits::mark(core, ctx, player).and_then(|()| match unwritten {
        true => write(core, ctx, player),
        false => Ok(()),
    });
    if let Err(e) = done {
        soulshale_plugin::warn!("the open money of a leaving player is not saved: {e}");
    }
}
