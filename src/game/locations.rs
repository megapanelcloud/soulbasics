//! Between the server's locations and stored places.

use std::path::{Path, PathBuf};

use soulshale_plugin::{Ctx, Error, Location, Result, Uuid, Vec3, World, data_dir};

use crate::logic::places::Place;

/// A world's dimension key and the folder of its chunks, relative to the server folder.
#[expect(
    unsafe_code,
    reason = "the SDK hands these out as borrowed ABI strings"
)]
fn world_texts(world: World) -> Result<(String, String)> {
    let mut texts = (String::new(), String::new());
    world.info(|info| {
        // SAFETY: the record's strings are valid while the host calls this closure, and the
        // texts are copied before it returns.
        let (key, folder) = unsafe { (info.dimension.to_str(), info.dimension_dir.to_str()) };
        texts = (
            key.unwrap_or_default().to_owned(),
            folder.unwrap_or_default().to_owned(),
        );
    })?;
    Ok(texts)
}

/// A world's dimension key, by which it is found again after a restart.
fn world_name(world: World) -> Result<String> {
    let (name, _) = world_texts(world)?;
    if name.is_empty() {
        return Err(Error::msg("a world without a dimension key"));
    }
    Ok(name)
}

/// The folder of the player files: `players/data` in the default world's folder, which holds
/// the overworld's.
pub fn player_files() -> Result<PathBuf> {
    // The plugin's folder is `<server>/plugins/<name>`.
    let data = data_dir()?;
    let server = data.parent().and_then(Path::parent).unwrap_or(&data);
    for world in World::all()? {
        let (name, folder) = world_texts(world)?;
        if name != "minecraft:overworld" || folder.is_empty() {
            continue;
        }
        let found = Path::new(&folder)
            .ancestors()
            .map(|dir| server.join(dir).join("players").join("data"))
            .find(|dir| dir.is_dir());
        if let Some(found) = found {
            return Ok(found);
        }
    }
    Err(Error::msg("the folder of the player files was not found"))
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
