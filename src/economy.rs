//! Soulshale's standard economy: what other plugins see of the accounts. Called from any
//! thread, so it answers from memory and reads no world.

use std::sync::Arc;

use soulshale_plugin::services::{EconomyProvider, Outcome, Refusal};
use soulshale_plugin::{Error, ErrorCode, Player, Result, Uuid};

use crate::core::{Core, lock};
use crate::game::{self, accounts, saves};
use crate::logic::credits::{self, Presence};
use crate::logic::ledger::{self, Refused};
use crate::logic::money::{self, Cents, Round};
use crate::storage::{self, Failed};

pub struct Economy(pub Arc<Core>);

fn refusal(why: Refused) -> Refusal {
    match why {
        Refused::NoAccount => Refusal::NoAccount,
        // Open money cannot pay yet; to the other plugin that is too little for now.
        Refused::Insufficient | Refused::Pending => Refusal::InsufficientFunds,
        Refused::Limit => Refusal::Limit,
        Refused::Invalid => Refusal::InvalidAmount,
    }
}

impl Economy {
    fn balance_of(&self, account: Uuid) -> Option<Cents> {
        self.0
            .store
            .read(|t| ledger::balance(t, &accounts::id(account)))
    }

    /// The single currency is the default one.
    fn check(currency: &str) -> Result<()> {
        if currency.is_empty() {
            return Ok(());
        }
        Err(Error::new(ErrorCode::NotFound, "no such currency"))
    }

    fn answer(&self, account: Uuid, done: std::result::Result<(), Failed<Refused>>) -> Outcome {
        let balance = self.balance_of(account).map(money::to_f64);
        match done {
            Ok(()) => Outcome {
                refused: None,
                balance,
            },
            Err(Failed::Refused(why)) => Outcome::refused(refusal(why), balance),
            Err(Failed::Write(e)) => {
                if !storage::stopped(&e) {
                    soulshale_plugin::error!("money could not be written: {e}");
                }
                Outcome::refused(Refusal::Failed, balance)
            }
        }
    }
}

impl EconomyProvider for Economy {
    fn name(&self) -> String {
        "SoulBasics".to_owned()
    }

    fn fractional_digits(&self) -> i32 {
        2
    }

    fn currency_name(&self, _currency: &str, plural: bool) -> String {
        let settings = &self.0.settings;
        if plural {
            settings.currency_name_plural.clone()
        } else {
            settings.currency_name.clone()
        }
    }

    fn format(&self, _currency: &str, amount: f64) -> String {
        let cents = money::from_f64(amount.abs(), Round::Down).unwrap_or(0);
        self.0.money(if amount < 0.0 { -cents } else { cents })
    }

    fn has_account(&self, account: Uuid) -> bool {
        self.balance_of(account).is_some()
    }

    fn create_account(&self, account: Uuid) -> Result<()> {
        accounts::open(&self.0, account, None)
            .map_err(|e| Error::msg(format!("the account cannot be written: {e:?}")))
    }

    fn balance(&self, account: Uuid, currency: &str) -> Result<f64> {
        Economy::check(currency)?;
        self.balance_of(account)
            .map(money::to_f64)
            .ok_or_else(|| Error::new(ErrorCode::NotFound, "no account"))
    }

    fn deposit(&self, account: Uuid, currency: &str, amount: f64) -> Result<Outcome> {
        Economy::check(currency)?;
        let Some(cents) = money::given(amount) else {
            return Ok(Outcome::refused(Refusal::InvalidAmount, None));
        };
        let max = self.0.settings.max_balance;
        let id = accounts::id(account);
        // What a playing player is given for may still be in the saved inventory, so the
        // money is open until the player's file shows otherwise. See `logic::credits`.
        let online = Player::new(account).name().is_ok();
        let done = self.0.store.update(|t| {
            // Asked under the store's lock: a leave starting now marks after this change.
            let presence = match online {
                false => Presence::Away,
                true if lock(&self.0.leaving).contains(&account.to_u128()) => Presence::Leaving,
                true => Presence::Playing,
            };
            let changes = credits::receive(t, &id, cents, max, game::credits::now(), presence)?;
            Ok((changes, ()))
        });
        if done.is_ok() {
            saves::soon(&self.0, account, false);
        }
        Ok(self.answer(account, done))
    }

    fn withdraw(&self, account: Uuid, currency: &str, amount: f64) -> Result<Outcome> {
        Economy::check(currency)?;
        let Some(cents) = money::from_f64(amount, Round::Up) else {
            return Ok(Outcome::refused(Refusal::InvalidAmount, None));
        };
        let done = self.0.store.update(|t| {
            let change = ledger::withdraw(t, &accounts::id(account), cents)?;
            Ok((vec![change], ()))
        });
        if done.is_ok() {
            saves::soon(&self.0, account, true);
        }
        Ok(self.answer(account, done))
    }

    fn transfer(
        &self,
        from: Uuid,
        to: Uuid,
        currency: &str,
        amount: f64,
    ) -> Option<Result<Outcome>> {
        if let Err(e) = Economy::check(currency) {
            return Some(Err(e));
        }
        let Some(cents) = money::given(amount) else {
            return Some(Ok(Outcome::refused(Refusal::InvalidAmount, None)));
        };
        let max = self.0.settings.max_balance;
        let done = self.0.store.update(|t| {
            let changes = ledger::transfer(t, &accounts::id(from), &accounts::id(to), cents, max)?;
            Ok((changes, ()))
        });
        if done.is_ok() {
            // Both are covered money from now on, so neither write waits.
            saves::soon(&self.0, from, true);
            saves::soon(&self.0, to, true);
        }
        Some(Ok(self.answer(from, done)))
    }
}
