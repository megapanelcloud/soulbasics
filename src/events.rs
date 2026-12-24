//! What players do: joining, leaving, dying and being hurt.

use soulshale_plugin::{Concurrent, Event, Load, Player, Result, event};

use crate::SoulBasics;
use crate::core::lock;
use crate::game::{accounts, credits, locations, teleport};

pub fn register(load: &mut Load<SoulBasics, Concurrent>) -> Result<()> {
    load.on::<event::PlayerJoin>().handle(|this, _, e| {
        // A save asked for while the player was away never ran.
        lock(&this.core.saves).remove(&e.player().to_u128());
        if let Err(failed) = accounts::open(&this.core, e.player(), Some(e.name())) {
            soulshale_plugin::error!("no account for {}: {failed:?}", e.name());
        }
        Ok(())
    })?;
    load.on::<event::PlayerLeave>().handle(|this, ctx, e| {
        let player = e.player();
        lock(&this.core.requests).forget(player.to_u128());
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
