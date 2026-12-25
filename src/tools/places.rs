//! The functions for warps, the spawn and homes.

use soulshale_plugin::calls::Data;
use soulshale_plugin::{Location, Result, Vec3, World, data};

use super::{Before, Done, No, Request, count, not_written};
use crate::core::Core;
use crate::game::{accounts, locations};
use crate::logic::places::{self, Place};
use crate::logic::tools::{PLACES, rounded};
use crate::storage::{self, Failed};

impl Request<'_> {
    /// The place the request names, in a world of this server.
    fn place(&self) -> std::result::Result<Place, No> {
        let typed = self.data.get::<String>("world")?;
        let world = World::find(&typed)
            .map_err(|_| No::Refused("not-found", "There is no such world.".to_owned()))?;
        let pos = Vec3 {
            x: self.number("x")?,
            y: self.number("y")?,
            z: self.number("z")?,
        };
        let location = Location {
            world: world.0,
            pos,
            yaw: self.number("yaw")? as f32,
            pitch: self.number("pitch")? as f32,
        };
        Ok(locations::place(&location)?)
    }
}

/// Writes or removes one key; what was there before. Removing what is not there is refused.
fn write(core: &Core, key: &str, value: Option<String>) -> std::result::Result<Option<Place>, No> {
    let done = core.store.update(|t| {
        let before = t.get(key).and_then(|place| Place::decode(place));
        if value.is_none() && !t.contains_key(key) {
            return Err(());
        }
        Ok((vec![(key.to_owned(), value)], before))
    });
    done.map_err(|why| match why {
        Failed::Refused(()) => No::Refused("not-found", "There is nothing of that name.".into()),
        Failed::Write(e) => {
            if !storage::stopped(&e) {
                soulshale_plugin::error!("{key} could not be written: {e}");
            }
            not_written()
        }
    })
}

fn place_data(place: &Place) -> Data {
    data!({
        "world": &place.world,
        "x": rounded(place.x, 2),
        "y": rounded(place.y, 2),
        "z": rounded(place.z, 2),
        "yaw": rounded(f64::from(place.yaw), 1),
        "pitch": rounded(f64::from(place.pitch), 1),
    })
}

/// The part of a list of places that is asked for.
fn places_data(request: &Request<'_>, all: &[(String, Place)]) -> Result<Vec<Data>> {
    let shown = all
        .get(request.page(all.len(), PLACES)?)
        .unwrap_or_default();
    Ok(shown
        .iter()
        .map(|(name, place)| data!({ "name": name, "place": place_data(place) }))
        .collect())
}

pub(super) fn warps(core: &Core, request: &Request<'_>) -> Done {
    let (all, spawn) = core.store.read(|t| {
        let spawn = t.get(places::SPAWN).and_then(|place| Place::decode(place));
        (places::below(t, places::WARP), spawn)
    });
    Ok(data!({
        "warps": places_data(request, &all)?,
        "total": count(all.len()),
        "spawn": spawn.as_ref().map(place_data),
    }))
}

pub(super) fn warp_set(core: &Core, request: &Request<'_>, note: &mut Option<Before>) -> Done {
    let name = request.name()?;
    let place = request.place()?;
    let key = format!("{}{name}", places::WARP);
    let before = write(core, &key, Some(place.encode()))?;
    *note = before.as_ref().map(|place| Before::Open(place.encode()));
    Ok(data!({
        "name": name,
        "place": place_data(&place),
        "before": before.as_ref().map(place_data),
    }))
}

pub(super) fn warp_delete(core: &Core, request: &Request<'_>, note: &mut Option<Before>) -> Done {
    let name = request.name()?;
    let before = write(core, &format!("{}{name}", places::WARP), None)?;
    *note = before.as_ref().map(|place| Before::Open(place.encode()));
    Ok(data!({ "name": name, "place": before.as_ref().map(place_data) }))
}

pub(super) fn spawn_set(core: &Core, request: &Request<'_>, note: &mut Option<Before>) -> Done {
    let place = request.place()?;
    let before = write(core, places::SPAWN, Some(place.encode()))?;
    *note = before.as_ref().map(|place| Before::Open(place.encode()));
    Ok(data!({ "place": place_data(&place), "before": before.as_ref().map(place_data) }))
}

pub(super) fn homes(core: &Core, request: &Request<'_>) -> Done {
    let (player, name) = request.player(core)?;
    let prefix = places::homes_of(&accounts::id(player));
    let all = core.store.read(|t| places::below(t, &prefix));
    Ok(data!({
        "player": name,
        "uuid": player,
        "homes": places_data(request, &all)?,
        "total": count(all.len()),
    }))
}

pub(super) fn home_delete(core: &Core, request: &Request<'_>, note: &mut Option<Before>) -> Done {
    let (player, owner) = request.player(core)?;
    let name = request.name()?;
    let key = format!("{}{name}", places::homes_of(&accounts::id(player)));
    let before = write(core, &key, None)?;
    *note = before.map(|place| Before::Private(player, place.encode()));
    Ok(data!({ "player": owner, "uuid": player, "name": name }))
}
