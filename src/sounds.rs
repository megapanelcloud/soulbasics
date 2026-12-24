//! The few sounds of SoulBasics, heard only by the player they are for.

use soulshale_plugin::abi::players::sound_source;
use soulshale_plugin::{Owner, Player, Uuid, scheduler};

use crate::messages;

#[derive(Clone, Copy)]
pub enum Sound {
    /// Money or a kit arrived.
    Gain,
    /// Somebody asks to teleport.
    Request,
    /// A teleport happened.
    Arrived,
    /// Something was refused.
    Refused,
}

impl Sound {
    /// Name, volume and pitch.
    fn parts(self) -> (&'static str, f32, f32) {
        match self {
            Sound::Gain => ("minecraft:entity.experience_orb.pickup", 0.5, 1.0),
            Sound::Request => ("minecraft:block.note_block.pling", 0.7, 1.4),
            Sound::Arrived => ("minecraft:entity.enderman.teleport", 0.4, 1.2),
            Sound::Refused => ("minecraft:block.note_block.bass", 0.5, 0.7),
        }
    }
}

/// Plays a sound where the player is, unless sounds are off; from any thread.
pub fn play(player: Uuid, sound: Sound) {
    if !messages::look().sounds {
        return;
    }
    // Where a player is can only be asked on their owner.
    let task = scheduler::run_on(Owner::of_entity(player), 0, move |ctx| {
        let (name, volume, pitch) = sound.parts();
        let at = ctx.entity(player).location()?.pos;
        Player::new(player).sound(name, sound_source::PLAYER, at, volume, pitch)
    });
    if let Err(e) = task {
        soulshale_plugin::warn!("a sound could not be played: {e}");
    }
}
