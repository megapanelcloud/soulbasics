//! `/back`: to where the last teleport or death was.

use soulshale_plugin::{Ctx, Invocation, Result};

use super::{Loader, add, command};
use crate::SoulBasics;
use crate::game::teleport;
use crate::logic::places::Place;
use crate::messages::fail;

pub fn register(load: &mut Loader) -> Result<()> {
    add(load, &["back"], |name| command(name, "back").executes(back))
}

fn back(this: &SoulBasics, ctx: &Ctx<'_>, inv: &Invocation<'_>) -> Result<i32> {
    let player = inv.player()?.uuid();
    let key = teleport::back_key(player);
    let Some(place) = this.core.store.read(|t| Place::decode(t.get(&key)?)) else {
        return fail(inv, "error.no-back", &[]);
    };
    teleport::start(&this.core, ctx, player, place)?;
    Ok(1)
}
