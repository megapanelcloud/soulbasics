//! What every part of the plugin works with.

use std::collections::{BTreeMap, HashSet};
use std::path::PathBuf;
use std::sync::{Arc, Mutex, MutexGuard, OnceLock, PoisonError};
use std::time::Duration;

use crate::game::teleport::Teleports;
use crate::game::top::Top;
use crate::logic::kits::Kit;
use crate::logic::money::{self, Cents};
use crate::logic::places::Place;
use crate::logic::requests::Requests;
use crate::logic::settings::Settings;
use crate::storage::Store;

pub struct Core {
    pub settings: Settings,
    pub store: Arc<Store>,
    /// The kits of `kits.toml`.
    pub kits: BTreeMap<String, Kit>,
    /// Requests; the place is where `/tpahere` was asked from.
    pub requests: Mutex<Requests<Option<Place>>>,
    pub teleports: Mutex<Teleports>,
    /// Players whose data file waits to be saved after another plugin moved their money.
    pub saves: Mutex<HashSet<u128>>,
    /// Players who left and have not joined again.
    pub leaving: Mutex<HashSet<u128>>,
    /// The folder of the server's player files, found at `enable`.
    pub player_files: OnceLock<PathBuf>,
    /// Accounts with open credits and for how many rounds they have been.
    pub waiting: Mutex<BTreeMap<String, u32>>,
    pub top: Mutex<Top>,
}

/// A lock that a panic elsewhere does not make unusable.
pub fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

impl Core {
    pub fn new(settings: Settings, store: Arc<Store>, kits: BTreeMap<String, Kit>) -> Core {
        let lifetime = Duration::from_secs(settings.request_lifetime);
        let requests = Requests::new(lifetime, settings.request_limit);
        Core {
            settings,
            store,
            kits,
            requests: Mutex::new(requests),
            teleports: Mutex::default(),
            saves: Mutex::default(),
            leaving: Mutex::default(),
            player_files: OnceLock::new(),
            waiting: Mutex::default(),
            top: Mutex::default(),
        }
    }

    /// An amount as players read it.
    pub fn money(&self, cents: Cents) -> String {
        money::format(
            cents,
            &self.settings.currency_symbol,
            self.settings.symbol_suffix,
        )
    }
}
