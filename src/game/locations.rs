//! Between the server's locations and stored places.

use soulshale_plugin::{Ctx, Error, Location, Result, Uuid, Vec3, World};

use crate::logic::places::Place;

/// A world's dimension key, by which it is found again after a restart.
#[expect(
    unsafe_code,
    reason = "the SDK hands the key out as a borrowed ABI string"
)]
fn world_name(world: World) -> Result<String> {
    let mut name = String::new();
    world.info(|info| {
        // SAFETY: the record's strings are valid while the host calls this closure, and the
        // text is copied before it returns.
        let key = unsafe { info.dimension.to_str() };
        key.unwrap_or_default().clone_into(&mut name);
    })?;
    if name.is_empty() {
        return Err(Error::msg("a world without a dimension key"));
    }
    Ok(name)
}

pub fn place(location: &Location) -> Result<Place> {
    Ok(Place {
        world: world_name(World(location.world))?,
        x: location.pos.x,
        y: location.pos.y,
        z: location.pos.z,
        yaw: location.yaw,
        pitch: location.pitch,
    })
}

/// Where a player of this context's owner is.
pub fn here(ctx: &Ctx<'_>, player: Uuid) -> Result<Place> {
    place(&ctx.entity(player).location()?)
}

pub fn location(world: World, place: &Place, pos: [f64; 3]) -> Location {
    let [x, y, z] = pos;
    Location {
        world: world.0,
        pos: Vec3 { x, y, z },
        yaw: place.yaw,
        pitch: place.pitch,
    }
}
