//! The functions for balances. Money changes the way `/eco` does.

use std::sync::Arc;

use soulshale_plugin::calls::{Answer, Data};
use soulshale_plugin::{Result, data};

use super::{Before, Done, No, Request, count, not_written};
use crate::core::Core;
use crate::game::{accounts, top};
use crate::logic::ledger::{self, Admin, Refused};
use crate::logic::{money, tools};
use crate::storage::{self, Failed};

pub(super) fn balance(core: &Core, request: &Request<'_>) -> Done {
    let (player, name) = request.player(core)?;
    let cents = core
        .store
        .read(|t| ledger::balance(t, &accounts::id(player)))
        .ok_or_else(|| No::Refused("not-found", format!("{name} has no account.")))?;
    Ok(data!({
        "player": name,
        "uuid": player,
        "balance": money::plain(cents),
        "shown": core.money(cents),
    }))
}

/// Gives, takes or sets money, once: what `/eco` does.
pub(super) fn change_money(
    core: &Core,
    request: &Request<'_>,
    what: Admin,
    note: &mut Option<Before>,
) -> Done {
    let typed = request.text("amount")?;
    let cents = money::parse(typed.trim())
        .ok_or_else(|| No::Refused("invalid", "That is no amount.".to_owned()))?;
    let (player, name) = request.player(core)?;
    let done = accounts::administer(core, player, &name, what, cents).map_err(|why| match why {
        Failed::Refused(Refused::Insufficient) => {
            No::Refused("insufficient", format!("{name} has less than that."))
        }
        Failed::Refused(Refused::Limit) => No::Refused(
            "limit",
            "That would pass the highest balance allowed.".to_owned(),
        ),
        Failed::Refused(_) => No::Refused("invalid", "That is no amount.".to_owned()),
        Failed::Write(e) => {
            if !storage::stopped(&e) {
                soulshale_plugin::error!("money could not be written: {e}");
            }
            not_written()
        }
    })?;
    accounts::tell_changed(core, player, done.after);
    *note = Some(Before::Private(player, money::plain(done.before)));
    Ok(data!({ "player": name, "uuid": player, "amount": money::plain(cents) }))
}

/// Sorting all accounts takes a while, so this one answers later.
pub(super) fn balances(core: &Arc<Core>, request: &Request<'_>, answer: Answer) -> Result<()> {
    let from = request.data.get("from")?;
    let limit = request.data.get("limit")?;
    top::fresh(core, move |core, board| {
        let shown = tools::page(board.accounts.len(), from, limit, tools::PAGE);
        let accounts: Vec<Data> = board
            .accounts
            .get(shown)
            .unwrap_or_default()
            .iter()
            .map(|(name, cents)| {
                data!({
                    "player": name,
                    "balance": money::plain(*cents),
                    "shown": core.money(*cents),
                })
            })
            .collect();
        // Nobody waits any more when this fails.
        let _ = answer.send(Ok(data!({
            "accounts": accounts,
            "total": count(board.accounts.len()),
            "sum": money::plain(board.total),
        })));
    });
    Ok(())
}
