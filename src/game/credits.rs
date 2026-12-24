//! Open credits on the server: the number put on the player, and what the player's saved data
//! then says about it ([`crate::logic::credits`] decides).

use std::sync::Arc;
use std::time::{SystemTime, UNIX_EPOCH};

use soulshale_plugin::nbt::{Compound, Nbt};
use soulshale_plugin::{Ctx, DataHolder, Error, Owner, Result, Uuid, scheduler};

use crate::core::{Core, lock};
use crate::game::{accounts, saves};
use crate::logic::credits;
use crate::storage::{self, Failed};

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

/// Why the open credits of an account stay as they are.
enum Undecided {
    NoFile,
    Failed(String),
}

/// The number the player's file holds, 0 for none; `None` without a file. The file itself,
/// not the SDK's saved data: that also answers with saves not written yet (`/save-off`).
fn saved_number(core: &Core, player: Uuid) -> Result<Option<credits::PlayerFile>> {
    let folder = core
        .player_files
        .get()
        .ok_or_else(|| Error::msg("the folder of the player files was not found"))?;
    let hex = accounts::id(player);
    let file = format!(
        "{}-{}-{}-{}-{}.dat",
        &hex[..8],
        &hex[8..12],
        &hex[12..16],
        &hex[16..20],
        &hex[20..]
    );
    let data =
        storage::read_player_file(&folder.join(file)).map_err(|e| Error::msg(e.to_string()))?;
    let Some((data, written)) = data else {
        return Ok(None);
    };
    let root = Compound::from_bytes(&data)?;
    let number = match root.get("BukkitValues") {
        Some(Nbt::Compound(values)) => values.get(MARK).and_then(Nbt::as_i64),
        _ => None,
    };
    Ok(Some(credits::PlayerFile {
        number: number.and_then(|n| u64::try_from(n).ok()).unwrap_or(0),
        written,
    }))
}

/// Pays out or drops what the saved data of an account decides. Reads the player's file; says
/// what the file holds and whether anything was decided, or why nothing could be.
fn check(core: &Core, id: &str) -> std::result::Result<(credits::PlayerFile, bool), Undecided> {
    let failed = |why: String| Undecided::Failed(why);
    let player =
        accounts::uuid(id).ok_or_else(|| failed("the account has no player id".to_owned()))?;
    let file = saved_number(core, player)
        .map_err(|e| failed(format!("the player's data cannot be read: {e}")))?
        .ok_or(Undecided::NoFile)?;
    let settled = core.store.update(|t| {
        let settled = credits::settle(t, id, file.number);
        let decided = !settled.changes.is_empty();
        Ok::<_, ()>((settled.changes, (decided, settled.undone)))
    });
    match settled {
        Ok((decided, 0)) => Ok((file, decided)),
        Ok((decided, undone)) => {
            soulshale_plugin::info!(
                "{}: {} given by another plugin was dropped, the saved player data does not \
                 show it",
                accounts::name(core, player),
                core.money(undone)
            );
            Ok((file, decided))
        }
        Err(Failed::Write(e)) => Err(failed(format!("it cannot be written: {e}"))),
        Err(Failed::Refused(())) => Ok((file, false)),
    }
}

fn is_open(core: &Core, id: &str) -> bool {
    core.store.read(|t| !credits::of(t, id).is_empty())
}

fn warn_open(core: &Core, id: &str, why: Option<Undecided>) {
    let name = accounts::uuid(id).map_or_else(|| id.to_owned(), |p| accounts::name(core, p));
    let open = core.store.read(|t| credits::total(t, id));
    let why = match why {
        Some(Undecided::Failed(why)) => why,
        Some(Undecided::NoFile) => "the player has no data file".to_owned(),
        None => "the player's file does not show the sale yet (with /save-off it does after \
                 /save-all)"
            .to_owned(),
    };
    soulshale_plugin::warn!(
        "{name}: {} of the balance cannot be spent yet, {why}",
        core.money(open)
    );
}

/// At `enable`: the server has finished its recovery, so the player files say what happened.
pub fn reconcile(core: &Core) {
    for id in core.store.read(credits::accounts) {
        // Still open after a reload is normal: the save is on its way. A missing file is
        // told once, by the rounds.
        if let Err(why @ Undecided::Failed(_)) = check(core, &id)
            && is_open(core, &id)
        {
            warn_open(core, &id, Some(why));
        }
    }
}

/// One look at the accounts with open credits.
fn round(core: &Arc<Core>) {
    let open = core.store.read(credits::accounts);
    let due: Vec<(String, credits::Due)> = {
        let mut waiting = lock(&core.waiting);
        waiting.retain(|id, _| open.contains(id));
        open.into_iter()
            .map(|id| {
                let due = waiting.entry(id.clone()).or_default().round();
                (id, due)
            })
            .collect()
    };
    for (id, due) in due {
        if due.look {
            let checked = check(core, &id);
            if let Ok((file, decided)) = &checked {
                follow(core, &id, *file, *decided);
            }
            // After ten seconds, and then once a minute; a missing file only once.
            let tell = match checked {
                Err(Undecided::NoFile) => due.rounds == 100,
                _ => due.rounds % 600 == 100,
            };
            if tell && is_open(core, &id) {
                warn_open(core, &id, checked.err());
            }
        }
        // A save that failed or waited for another world is asked for again.
        if due.save
            && let Some(player) = accounts::uuid(&id)
        {
            saves::soon(core, player, false);
        }
    }
}

/// Notes what a look at the file brought, and writes it again if the server's own write
/// overtook a credit.
fn follow(core: &Arc<Core>, id: &str, file: credits::PlayerFile, decided: bool) {
    let unshown = core.store.read(|t| credits::unshown(t, id, file.number));
    let again = lock(&core.waiting).get_mut(id).is_some_and(|waiting| {
        if decided {
            waiting.progressed();
        }
        unshown.is_some_and(|unshown| waiting.overtaken(unshown, file.written, now()))
    });
    if again && let Some(player) = accounts::uuid(id) {
        saves::soon(core, player, true);
    }
}

/// The player's file was just written: look at it soon.
pub fn written(core: &Core, player: Uuid) {
    if let Some(waiting) = lock(&core.waiting).get_mut(&accounts::id(player)) {
        waiting.written();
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
