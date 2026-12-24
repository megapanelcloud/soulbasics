//! Players and their accounts.

use soulshale_plugin::{OfflinePlayer, Player, Uuid};

use crate::core::Core;
use crate::logic::ledger::{self, Refused};
use crate::storage::Failed;

/// How a player is named in the data file.
pub fn id(player: Uuid) -> String {
    format!("{:032x}", player.to_u128())
}

pub fn uuid(id: &str) -> Option<Uuid> {
    u128::from_str_radix(id, 16).ok().map(Uuid::from_u128)
}

/// A player by name: online, seen by this plugin, or known to the server.
pub fn find(core: &Core, name: &str) -> Option<(Uuid, String)> {
    if let Ok(player) = Player::find(name)
        && let Ok(name) = player.name()
    {
        return Some((player.uuid(), name));
    }
    let stored = core.store.read(|t| {
        let found = ledger::find(t, name)?;
        Some((uuid(found)?, ledger::name(t, found)?.to_owned()))
    });
    stored.or_else(|| {
        let (player, name) = OfflinePlayer::find(name).ok()?;
        Some((player.uuid, name))
    })
}

/// The player's name as far as it is known.
pub fn name(core: &Core, player: Uuid) -> String {
    Player::new(player)
        .name()
        .ok()
        .or_else(|| {
            core.store
                .read(|t| ledger::name(t, &id(player)).map(str::to_owned))
        })
        .unwrap_or_else(|| id(player))
}

/// Creates the account if there is none, and keeps the name current.
pub fn open(core: &Core, player: Uuid, name: Option<&str>) -> Result<(), Failed<Refused>> {
    core.store.update(|t| {
        let starting = core.settings.starting_balance;
        Ok((ledger::open(t, &id(player), name, starting), ()))
    })
}
