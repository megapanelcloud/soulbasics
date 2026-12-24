//! Writing a player's data file after another plugin moved their money. The file then shows
//! the number of the newest open credit together with the inventory without the sold items.

use std::sync::Arc;
use std::time::Instant;

use soulshale_plugin::{Ctx, Owner, Player, Result, Uuid, raw, scheduler};

use crate::core::{Core, lock};
use crate::game::credits;
use crate::logic::saves::Step;

/// Another plugin moved this player's money, most likely for items. The number goes on the
/// player on the next tick, so that any save from then on carries it. The write itself is
/// paced, except `at_once`: money already taken is not protected by an open credit.
pub fn soon(core: &Arc<Core>, player: Uuid, at_once: bool) {
    let key = player.to_u128();
    // A task for a player who is not here would never run.
    if Player::new(player).name().is_err() || !lock(&core.pace).moved(key, at_once) {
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

fn run(core: &Arc<Core>, ctx: &Ctx<'_>, player: Uuid, step: Step) -> Result<()> {
    credits::mark(core, ctx, player)?;
    match step {
        Step::Save => write(core, ctx, player)?,
        Step::Wait(ticks) => {
            let shared = Arc::clone(core);
            scheduler::run_on(Owner::of_entity(player), ticks, move |ctx| {
                let step = lock(&shared.pace).pause_over(player.to_u128(), Instant::now());
                run(&shared, ctx, player, step)
            })?;
        }
        Step::Nothing => {}
    }
    Ok(())
}

fn write(core: &Core, ctx: &Ctx<'_>, player: Uuid) -> Result<()> {
    raw::players::save_live(ctx, player)?;
    credits::written(core, player);
    Ok(())
}

/// A player leaves: the number goes on them for the save the server makes then. A write still
/// to come happens now, as with `/save-off` the server writes nothing for them.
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
