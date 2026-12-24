//! Open credits on the server: the number put on the player, and what the player's saved data
//! then says about it ([`crate::logic::credits`] decides).

use std::sync::Arc;
use std::time::{SystemTime, UNIX_EPOCH};

use soulshale_plugin::nbt::{Compound, Nbt};
use soulshale_plugin::{Ctx, DataHolder, OfflinePlayer, Owner, Result, Uuid, scheduler};

use crate::core::{Core, lock};
use crate::game::accounts;
use crate::logic::credits;
use crate::storage::Failed;

/// The number in the player's persistent data.
const MARK: &str = "soulbasics:credit";

/// Milliseconds since 1970: the floor of the credit numbers.
pub fn now() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| u64::try_from(d.as_millis()).unwrap_or(u64::MAX))
}

/// Puts the number of the newest open credit on the player, to be saved with the inventory.
pub fn mark(core: &Core, ctx: &Ctx<'_>, player: Uuid) -> Result<()> {
    let id = accounts::id(player);
    if let Some(number) = core.store.read(|t| credits::markable(t, &id)) {
        let number = i64::try_from(number).unwrap_or(i64::MAX);
        ctx.entity(player).put_data(MARK, number)?;
    }
    Ok(())
}

/// The number the player's saved data holds, 0 for none; `None` without saved data.
fn saved_number(player: Uuid) -> Result<Option<u64>> {
    let Some(data) = OfflinePlayer::of(player).saved_data()? else {
        return Ok(None);
    };
    let root = Compound::from_bytes(&data)?;
    let number = match root.get("BukkitValues") {
        Some(Nbt::Compound(values)) => values.get(MARK).and_then(Nbt::as_i64),
        _ => None,
    };
    Ok(Some(
        number.and_then(|n| u64::try_from(n).ok()).unwrap_or(0),
    ))
}

/// Pays out or drops what the saved data of an account decides. Reads the player's file; the
/// error says why nothing could be decided.
fn check(core: &Core, id: &str) -> std::result::Result<(), String> {
    let player = accounts::uuid(id).ok_or("the account has no player id")?;
    let saved = saved_number(player)
        .map_err(|e| format!("the player's data cannot be read: {e}"))?
        .ok_or("the player has no saved data")?;
    let settled = core.store.update(|t| {
        let settled = credits::settle(t, id, saved);
        Ok::<_, ()>((settled.changes, settled.undone))
    });
    match settled {
        Ok(0) => Ok(()),
        Ok(undone) => {
            soulshale_plugin::info!(
                "{}: a sale of {} was undone by the restart, the items are back",
                accounts::name(core, player),
                core.money(undone)
            );
            Ok(())
        }
        Err(Failed::Write(e)) => Err(format!("it cannot be written: {e}")),
        Err(Failed::Refused(())) => Ok(()),
    }
}

fn is_open(core: &Core, id: &str) -> bool {
    core.store.read(|t| !credits::of(t, id).is_empty())
}

fn warn_open(core: &Core, id: &str, why: Option<String>) {
    let name = accounts::uuid(id).map_or_else(|| id.to_owned(), |p| accounts::name(core, p));
    let open = core.store.read(|t| credits::total(t, id));
    let why = why.unwrap_or_else(|| "the player's data does not show the sale yet".to_owned());
    soulshale_plugin::warn!(
        "{name}: {} of the balance cannot be spent yet, {why}",
        core.money(open)
    );
}

/// At `enable`: the server has finished its recovery, so the player files say what happened.
pub fn reconcile(core: &Core) {
    for id in core.store.read(credits::accounts) {
        // Still open after a reload is normal: the save is on its way.
        if let Err(why) = check(core, &id)
            && is_open(core, &id)
        {
            warn_open(core, &id, Some(why));
        }
    }
}

/// One look at the accounts with open credits.
fn round(core: &Arc<Core>) {
    let open = core.store.read(credits::accounts);
    let due: Vec<(String, u32)> = {
        let mut waiting = lock(&core.waiting);
        waiting.retain(|id, _| open.contains(id));
        open.into_iter()
            .map(|id| {
                let rounds = waiting.entry(id.clone()).or_default();
                *rounds = rounds.wrapping_add(1);
                (id, *rounds - 1)
            })
            .collect()
    };
    for (id, rounds) in due {
        let (look, save) = credits::due(rounds);
        if look {
            let checked = check(core, &id);
            // After ten seconds, and then once a minute.
            if rounds % 600 == 100 && is_open(core, &id) {
                warn_open(core, &id, checked.err());
            }
        }
        // A save that failed or waited for another world is asked for again.
        if save && let Some(player) = accounts::uuid(&id) {
            accounts::save_soon(core, player);
        }
    }
}

/// Looks at the open credits every two ticks, in the background.
pub fn watch(core: &Arc<Core>) -> Result<()> {
    let shared = Arc::clone(core);
    scheduler::every(Owner::Background, 2, 2, move |_| {
        round(&shared);
        Ok(())
    })?;
    Ok(())
}

/// Where the number cannot be put on a player as the server stops: the server saves every
/// player afterwards, so the money is paid out.
pub fn pay_out(core: &Core, player: Uuid) {
    let id = accounts::id(player);
    let done = core.store.update(|t| {
        let changes = credits::settle(t, &id, u64::MAX).changes;
        Ok::<_, ()>((changes, ()))
    });
    if let Err(e) = done {
        soulshale_plugin::error!("the open money of {id} could not be written: {e:?}");
    }
}
