//! What players do: joining, leaving, dying and being hurt.

use soulshale_plugin::{Concurrent, Event, Load, Player, Priority, Result, event};

use crate::SoulBasics;
use crate::core::lock;
use crate::game::{accounts, credits, locations, teleport};

pub fn register(load: &mut Load<SoulBasics, Concurrent>) -> Result<()> {
    // Before other plugins: what they give a joining player is open again.
    load.on::<event::PlayerJoin>()
        .priority(Priority::LOWEST)
        .handle(|this, _, e| {
            lock(&this.core.leaving).remove(&e.player().to_u128());
            // A save asked for while the player was away never ran.
            lock(&this.core.saves).remove(&e.player().to_u128());
            if let Err(failed) = accounts::open(&this.core, e.player(), Some(e.name())) {
                soulshale_plugin::error!("no account for {}: {failed:?}", e.name());
            }
            Ok(())
        })?;
    // After other plugins: the number then covers what they gave while the player left.
    load.on::<event::PlayerLeave>()
        .priority(Priority::MONITOR)
        .handle(|this, ctx, e| {
            let player = e.player();
            lock(&this.core.requests).forget(player.to_u128());
            // Before the mark: what is given from here on counts at once.
            lock(&this.core.leaving).insert(player.to_u128());
            // A save still waiting for this player will not run. The server saves a leaving
            // player after this, with the number of the open credits.
            lock(&this.core.saves).remove(&player.to_u128());
            if let Err(e) = credits::mark(&this.core, ctx, player) {
                soulshale_plugin::warn!("the open money of a leaving player is not marked: {e}");
            }
            teleport::forget(&this.core, player);
            Ok(())
        })?;
    load.on::<event::PlayerDeath>().handle(|this, ctx, e| {
        let player = e.player();
        if Player::new(player).has_permission("soulbasics.back.ondeath")? {
            let place = locations::here(ctx, player)?;
            teleport::remember(&this.core, player, &place);
        }
        Ok(())
    })?;
    load.on::<event::EntityDamage>()
        .ignore_cancelled()
        .handle(|this, _, e| {
            // The attacker of a projectile is its shooter.
            if teleport::protects(&this.core, e.entity(), e.attacker()) {
                e.cancel();
            }
            Ok(())
        })?;
    Ok(())
}
