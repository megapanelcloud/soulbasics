//! `%soulbasics_...%` for other plugins. Answered from memory on any thread.

use std::sync::{Arc, Weak};

use soulshale_plugin::services::{ServicePriority, register_placeholders};
use soulshale_plugin::{Result, Uuid};

use crate::core::Core;
use crate::game::{accounts, top};
use crate::logic::ledger;
use crate::logic::money;

pub fn register(core: &Arc<Core>) -> Result<()> {
    let core: Weak<Core> = Arc::downgrade(core);
    register_placeholders(
        "soulbasics",
        ServicePriority::Normal,
        move |player, params| resolve(&core.upgrade()?, player, params),
    )
}

fn resolve(core: &Arc<Core>, player: Option<Uuid>, params: &str) -> Option<String> {
    // `baltop_name_1` and `baltop_balance_1`.
    if let Some(rest) = params.strip_prefix("baltop_") {
        let (what, rank) = rest.split_once('_')?;
        let rank: usize = rank.parse().ok().filter(|&n| n > 0)?;
        let board = top::cached(core);
        let entry = board.accounts.get(rank - 1);
        return match what {
            "name" => Some(entry.map_or_else(|| "-".to_owned(), |(name, _)| name.clone())),
            "balance" => Some(entry.map_or_else(|| "-".to_owned(), |(_, c)| core.money(*c))),
            _ => None,
        };
    }
    let id = accounts::id(player?);
    let balance = || core.store.read(|t| ledger::balance(t, &id)).unwrap_or(0);
    match params {
        "balance" => Some(money::plain(balance())),
        "balance_formatted" => Some(core.money(balance())),
        "homes" => {
            let prefix = format!("home/{id}/");
            let homes = core.store.read(|t| ledger::range(t, &prefix).count());
            Some(homes.to_string())
        }
        _ => None,
    }
}
