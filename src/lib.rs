//! SoulBasics: money, homes, warps, teleport requests and kits for Soulshale, rebuilt after
//! EssentialsX. This file only starts the plugin and registers it.

mod commands;
mod core;
mod economy;
mod events;
mod game;
mod logic;
mod messages;
mod placeholders;
mod sounds;
mod storage;

use std::sync::Arc;

use soulshale_plugin::services::{ServicePriority, register_economy};
use soulshale_plugin::{
    Concurrent, ConcurrentPlugin, Ctx, Error, Load, Player, Result, data_dir, translations,
};

use crate::core::Core;
use crate::logic::{kits, settings};
use crate::storage::Store;

pub struct SoulBasics {
    core: Arc<Core>,
}

/// Reads config and kits, writing the defaults first, and opens the data.
fn start() -> Result<Core> {
    let dir = data_dir()?;
    let failed = |what: &str, e: String| Error::msg(format!("{what}: {e}"));
    let read = |name: &str, default: &str| {
        let path = dir.join(name);
        storage::write_default(&path, default)
            .and_then(|()| storage::read_text(&path))
            .map_err(|e| failed(name, e.to_string()))
    };
    let config = read("config.toml", include_str!("../config.toml"))?;
    let (settings, mut problems) = settings::read(&config).map_err(|e| failed("config.toml", e))?;
    problems.extend(messages::configure(&config));
    let (kits, kit_problems) = kits::read_file(&read("kits.toml", include_str!("../kits.toml"))?)
        .map_err(|e| failed("kits.toml", e))?;
    problems.extend(kit_problems);
    own_texts(&dir.join("lang"));
    for problem in problems {
        soulshale_plugin::warn!("{problem}");
    }
    // Without its data the plugin does not start: empty accounts would look like lost money.
    let (store, damaged) =
        Store::open(&dir).map_err(|e| failed(storage::DATA_FILE, e.to_string()))?;
    if !damaged.is_empty() {
        soulshale_plugin::warn!(
            "{} damaged lines of {} were left out (the first is line {}); a copy of the file \
             is kept beside it",
            damaged.len(),
            storage::DATA_FILE,
            damaged.first().copied().unwrap_or_default()
        );
    }
    // Before anything is given: what is open now is from before this server process.
    store
        .update(|t| Ok::<_, ()>((logic::credits::started(t, &storage::process()), ())))
        .map_err(|e| failed(storage::DATA_FILE, format!("{e:?}")))?;
    Ok(Core::new(settings, store, kits))
}

/// Puts the operator's texts over the ones of the package.
fn own_texts(folder: &std::path::Path) {
    for (locale, text) in storage::read_texts(folder) {
        let registered = text
            .map_err(|e| e.to_string())
            .and_then(|t| translations::register(&locale, &t).map_err(|e| e.to_string()));
        if let Err(e) = registered {
            soulshale_plugin::warn!("lang/{locale}.json is not used: {e}");
        }
    }
}

impl ConcurrentPlugin for SoulBasics {
    fn load(load: &mut Load<Self, Concurrent>) -> Result<Self> {
        let core = Arc::new(start()?);
        let kits: Vec<String> = core
            .kits
            .keys()
            .cloned()
            .chain(stored_kits(&core))
            .collect();
        let homes: Vec<String> = core
            .settings
            .home_limits
            .iter()
            .map(|(group, _)| group.clone())
            .collect();
        commands::register(load, &kits, &homes)?;
        events::register(load)?;
        register_economy(ServicePriority::Normal, economy::Economy(Arc::clone(&core)))?;
        placeholders::register(&core)?;
        Ok(SoulBasics { core })
    }

    /// Decides the open credits, and gives players already online after a development reload
    /// their accounts.
    fn enable(&self, _ctx: &Ctx<'_>) -> Result<()> {
        match game::locations::player_files() {
            Ok(folder) => drop(self.core.player_files.set(folder)),
            Err(e) => soulshale_plugin::error!("money from other plugins stays open: {e}"),
        }
        game::credits::reconcile(&self.core);
        game::credits::watch(&self.core)?;
        for player in Player::online()? {
            let name = player.name()?;
            if let Err(e) = game::accounts::open(&self.core, player.uuid(), Some(&name)) {
                soulshale_plugin::error!("no account for {name}: {e:?}");
            }
        }
        // The placeholders answer from the last order, so work one out ahead.
        game::top::cached(&self.core);
        Ok(())
    }

    fn disable(&self, ctx: &Ctx<'_>) -> Result<()> {
        // The server saves its players after this, so a number put on them now is saved too.
        for player in Player::online()? {
            if let Err(e) = game::credits::mark(&self.core, ctx, player.uuid()) {
                soulshale_plugin::warn!("open money is paid out without a mark: {e}");
                game::credits::pay_out(&self.core, player.uuid());
            }
        }
        self.core
            .store
            .compact()
            .map_err(|e| Error::msg(format!("{}: {e}", storage::DATA_FILE)))
    }
}

fn stored_kits(core: &Core) -> Vec<String> {
    core.store.read(|t| {
        logic::ledger::range(t, commands::STORED_KITS)
            .filter(|(_, kit)| !kit.is_empty())
            .map(|(name, _)| name.to_owned())
            .collect()
    })
}

soulshale_plugin::export_plugin!(concurrent SoulBasics);
