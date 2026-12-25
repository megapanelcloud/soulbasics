//! Players and their accounts.

use soulshale_plugin::{OfflinePlayer, Player, Uuid};

use crate::core::Core;
use crate::logic::ledger::{self, Admin, Refused};
use crate::logic::money::Cents;
use crate::messages::send;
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

/// A balance before and after a change.
pub struct Balances {
    pub before: Cents,
    pub after: Cents,
}

/// Gives, takes or sets money as `/eco` does: creates the account if there is none and changes
/// it in one write. [`tell_changed`] then tells the player.
pub fn administer(
    core: &Core,
    player: Uuid,
    name: &str,
    what: Admin,
    cents: Cents,
) -> Result<Balances, Failed<Refused>> {
    open(core, player, Some(name))?;
    let id = id(player);
    let max = core.settings.max_balance;
    let done = core.store.update(|t| {
        let before = ledger::balance(t, &id).ok_or(Refused::NoAccount)?;
        let changes = ledger::administer(t, &id, what, cents, max)?;
        Ok((changes, before))
    });
    let before = done?;
    let after = core
        .store
        .read(|t| ledger::balance(t, &id))
        .unwrap_or_default();
    Ok(Balances { before, after })
}

/// Tells an online player what an administrator left them with.
pub fn tell_changed(core: &Core, player: Uuid, balance: Cents) {
    if Player::new(player).name().is_ok() {
        send(player, "eco.changed", &[core.money(balance)]);
    }
}
