//! The richest accounts, for `/baltop` and the placeholders. Sorting them all takes a while, so
//! it is done in the background and the result kept for a few seconds.

use std::sync::Arc;
use std::time::{Duration, Instant};

use soulshale_plugin::scheduler;

use crate::core::{Core, lock};
use crate::logic::ledger;
use crate::logic::money::Cents;

/// How long an order is kept.
const KEEP: Duration = Duration::from_secs(5);

#[derive(Default)]
pub struct Board {
    pub accounts: Vec<(String, Cents)>,
    pub total: Cents,
}

/// Who waits for the next board.
type Then = Box<dyn FnOnce(&Core, &Board) + Send>;

#[derive(Default)]
pub struct Top {
    at: Option<Instant>,
    board: Arc<Board>,
    refreshing: bool,
    waiting: Vec<Then>,
}

impl Top {
    fn is_fresh(&self) -> bool {
        self.at.is_some_and(|at| at.elapsed() < KEEP)
    }
}

/// The board as it is, without waiting; an old one is renewed for the next call.
pub fn cached(core: &Arc<Core>) -> Arc<Board> {
    let (board, old) = {
        let top = lock(&core.top);
        (Arc::clone(&top.board), !top.is_fresh())
    };
    if old {
        refresh(core);
    }
    board
}

/// Calls `then` with a board of at most a few seconds ago: at once, or later from the
/// background.
pub fn fresh(core: &Arc<Core>, then: impl FnOnce(&Core, &Board) + Send + 'static) {
    let mut top = lock(&core.top);
    if top.is_fresh() {
        let board = Arc::clone(&top.board);
        drop(top);
        then(core, &board);
        return;
    }
    top.waiting.push(Box::new(then));
    drop(top);
    refresh(core);
}

fn refresh(core: &Arc<Core>) {
    if std::mem::replace(&mut lock(&core.top).refreshing, true) {
        return;
    }
    let shared = Arc::clone(core);
    if scheduler::run_async(move || compute(&shared)).is_err() {
        compute(core);
    }
}

fn compute(core: &Core) {
    let mut accounts = core.store.read(ledger::balances);
    ledger::rank(&mut accounts);
    let total = accounts
        .iter()
        .fold(0_i64, |sum, (_, cents)| sum.saturating_add(*cents));
    let board = Arc::new(Board { accounts, total });
    let waiting = {
        let mut top = lock(&core.top);
        top.board = Arc::clone(&board);
        top.at = Some(Instant::now());
        top.refreshing = false;
        std::mem::take(&mut top.waiting)
    };
    for then in waiting {
        then(core, &board);
    }
}
