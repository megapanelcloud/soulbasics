//! `/kit`, `/kits`, `/showkit`. When a kit was taken is kept in the player's own data, saved
//! together with the inventory it was put into: a crash loses or keeps both.

use std::time::{SystemTime, UNIX_EPOCH};

use soulshale_plugin::abi::block_state;
use soulshale_plugin::{
    Component, Ctx, DataHolder, Invocation, ItemStack, Key, Player, Result, Sender, SuggestRequest,
    TextColor, Uuid, item_type, services,
};

use super::{Loader, add, command, matching, usage, word};
use crate::SoulBasics;
use crate::logic::journal::Table;
use crate::logic::kits::{self, Item, Kit};
use crate::logic::ledger;
use crate::logic::places;
use crate::logic::timing::{self, Kit as State};
use crate::messages::{self, Arg, fail, link, player_of, reply};
use crate::sounds::{self, Sound};

/// Kits of `/createkit` and `/delkit`; an empty one hides the kit of the file.
pub const STORED: &str = "kit/";

/// The slots a kit can fill: hotbar and main inventory.
pub const SLOTS: u32 = 36;

/// How often the kit of this name was deleted and created again.
pub const GENERATION: &str = "kitgen/";

pub fn generation(table: &Table, name: &str) -> u64 {
    let stored = table.get(&format!("{GENERATION}{name}"));
    stored.and_then(|g| g.parse().ok()).unwrap_or(0)
}

/// The key in a player's data for when they took this kit.
pub fn data_key(this: &SoulBasics, name: &str) -> String {
    let generation = this.core.store.read(|t| generation(t, name));
    kits::data_key(name, generation)
}

pub fn register(load: &mut Loader) -> Result<()> {
    add(load, &["kit"], |name| {
        command(name, "kit")
            .executes(list)
            .then(word("name").suggests(suggest).executes(take))
    })?;
    add(load, &["kits"], |name| command(name, "kit").executes(list))?;
    add(
        load,
        &["showkit", "kitshow", "kitpreview", "preview"],
        |name| {
            command(name, "kit")
                .executes(usage("showkit"))
                .then(word("name").suggests(suggest_any).executes(show))
        },
    )
}

pub fn find(this: &SoulBasics, name: &str) -> Option<Kit> {
    let key = format!("{STORED}{name}");
    match this.core.store.read(|t| t.get(&key).cloned()) {
        Some(stored) if stored.is_empty() => None,
        Some(stored) => Kit::parse(&stored)
            .map_err(|e| soulshale_plugin::error!("kit {name} cannot be read: {e}"))
            .ok(),
        None => this.core.kits.get(name).cloned(),
    }
}

/// Every kit's name.
pub fn names(this: &SoulBasics) -> Vec<String> {
    let mut names: std::collections::BTreeSet<String> = this.core.kits.keys().cloned().collect();
    this.core.store.read(|t| {
        for (name, kit) in ledger::range(t, STORED) {
            if kit.is_empty() {
                names.remove(name);
            } else {
                names.insert(name.to_owned());
            }
        }
    });
    names.into_iter().collect()
}

fn allowed(player: Player, name: &str) -> bool {
    player
        .has_permission(&format!("soulbasics.kits.{name}"))
        .unwrap_or(false)
}

/// The kits the sender may take.
fn own(this: &SoulBasics, player: Option<Player>) -> Vec<String> {
    let mut all = names(this);
    if let Some(player) = player {
        all.retain(|name| allowed(player, name));
    }
    all
}

pub fn suggest(
    this: &SoulBasics,
    _: &Ctx<'_>,
    request: &SuggestRequest<'_>,
) -> Result<Vec<String>> {
    let player = match request.sender() {
        Sender::Player(player) => Some(Player::new(player)),
        _ => None,
    };
    Ok(matching(own(this, player), request))
}

/// `/showkit` shows every kit, as in the original.
fn suggest_any(
    this: &SoulBasics,
    _: &Ctx<'_>,
    request: &SuggestRequest<'_>,
) -> Result<Vec<String>> {
    Ok(matching(names(this), request))
}

fn list(this: &SoulBasics, _: &Ctx<'_>, inv: &Invocation<'_>) -> Result<i32> {
    let kits = own(this, inv.player().ok());
    if kits.is_empty() {
        return fail(inv, "error.no-kits", &[]);
    }
    let kits = kits.iter().map(|k| link(k, format!("/kit {k}")));
    let args = vec![Arg::list(kits.collect())];
    messages::post(player_of(inv), "kit.list", args);
    Ok(1)
}

/// The stacks a kit is made of; made before anything is given.
fn stacks(kit: &Kit) -> Result<Vec<ItemStack>> {
    let mut out = Vec::new();
    for item in &kit.items {
        match item {
            Item::Snbt(snbt) => out.push(ItemStack::from_snbt(snbt)?),
            Item::Plain { id, count } => {
                let key = Key::of(id)?;
                let max = item_type(key)?.max_stack_size;
                for part in kits::stacks(*count, max) {
                    out.push(ItemStack::new(key, part)?);
                }
            }
        }
    }
    Ok(out)
}

fn free_slots(ctx: &Ctx<'_>, player: Uuid) -> Result<usize> {
    let entity = ctx.entity(player);
    let mut free = 0;
    for slot in 0..SLOTS {
        if entity.slot(&format!("container.{slot}"))?.is_empty() {
            free += 1;
        }
    }
    Ok(free)
}

pub fn now() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .ok()
        .and_then(|d| i64::try_from(d.as_secs()).ok())
        .unwrap_or(0)
}

fn take(this: &SoulBasics, ctx: &Ctx<'_>, inv: &Invocation<'_>) -> Result<i32> {
    let player = inv.player()?;
    let typed = inv.string("name").unwrap_or_default();
    let Some((name, kit)) = places::name(typed).and_then(|n| {
        let kit = find(this, &n)?;
        Some((n, kit))
    }) else {
        return fail(inv, "error.no-kit", &[typed]);
    };
    if !allowed(player, &name) {
        return fail(inv, "error.no-permission", &[]);
    }
    let uuid = player.uuid();
    let entity = ctx.entity(uuid);
    let exempt = player.has_permission("soulbasics.kit.exemptdelay")?;
    let key = data_key(this, &name);
    let last = entity.get_data::<i64>(&key)?;
    match timing::kit(kit.delay, last, now()) {
        State::Wait(left) if !exempt => {
            return fail(inv, "error.kit-wait", &[&timing::duration(left)]);
        }
        State::Used if !exempt => return fail(inv, "error.kit-used", &[]),
        _ => {}
    }
    let stacks = stacks(&kit).map_err(|e| {
        soulshale_plugin::error!("kit {name} cannot be made: {e}");
        e
    })?;
    if free_slots(ctx, uuid)? < stacks.len() {
        return fail(inv, "error.inventory-full", &[&stacks.len().to_string()]);
    }
    // The wait starts first: a kit that cannot be marked as taken is not given.
    if kit.delay != 0 {
        entity.put_data(&key, now())?;
    }
    for stack in &stacks {
        ctx.player(uuid).give(stack)?;
    }
    reply(inv, "kit.given", &[&name]);
    sounds::play(uuid, Sound::Gain);
    if let Some(message) = &kit.message {
        let message =
            services::resolve_placeholders(Some(uuid), message).unwrap_or_else(|_| message.clone());
        player.send(soulshale_plugin::Text::legacy(&message))?;
    }
    Ok(1)
}

/// `stone_sword` as `Stone Sword`.
fn readable(id: &str) -> String {
    let words = id.split('_').map(|word| {
        let mut letters = word.chars();
        match letters.next() {
            Some(first) => first.to_uppercase().chain(letters).collect(),
            None => String::new(),
        }
    });
    words.collect::<Vec<_>>().join(" ")
}

/// `3 × Bread`, the item's name in the reader's language.
fn entry(stack: &ItemStack) -> Result<Arg> {
    let key = stack.kind()?;
    let id = key.name()?;
    let id = id.strip_prefix("minecraft:").unwrap_or(&id);
    let block = item_type(key)?.block_state != block_state::NONE;
    let kind = if block { "block" } else { "item" };
    let english = readable(id);
    // Some items place a block and still have an item's name; the English one then stands in.
    let name = Component::translatable(format!("{kind}.minecraft.{id}"))
        .fallback(english.clone())
        .color(TextColor::WHITE);
    let count = stack.count()?.to_string();
    let shown = messages::line(
        "kit.item",
        vec![Arg::value(count.clone()), Arg::styled(name, "")],
    );
    Ok(Arg::styled(shown, format!("{count} × {english}")))
}

fn show(this: &SoulBasics, _: &Ctx<'_>, inv: &Invocation<'_>) -> Result<i32> {
    let typed = inv.string("name").unwrap_or_default();
    let Some(kit) = places::name(typed).and_then(|n| find(this, &n)) else {
        return fail(inv, "error.no-kit", &[typed]);
    };
    let entries: Result<Vec<Arg>> = stacks(&kit)?.iter().map(entry).collect();
    let args = vec![Arg::value(typed), Arg::list(entries?)];
    messages::post(player_of(inv), "kit.show", args);
    Ok(1)
}

#[cfg(test)]
mod tests {
    #[test]
    fn item_ids_read_as_names() {
        assert_eq!(super::readable("stone_sword"), "Stone Sword");
        assert_eq!(super::readable("bread"), "Bread");
    }
}
