//! `/createkit`, `/delkit`, `/kitreset`.

use soulshale_plugin::{ArgType, Command, Ctx, Invocation, Owner, Player, Result, Uuid, scheduler};

use super::kits::{self, GENERATION, STORED, data_key};
use super::{Loader, add, command, player_name, usage, word};
use crate::SoulBasics;
use crate::logic::kits::{Item, Kit, generation_after};
use crate::logic::places;
use crate::messages::{fail, reply};

pub fn register(load: &mut Loader) -> Result<()> {
    add(load, &["createkit", "kitcreate"], |name| {
        command(name, "createkit")
            .executes(usage("createkit"))
            .then(
                word("name")
                    .executes(usage("createkit"))
                    .then(Command::argument("delay", ArgType::Word).executes(create)),
            )
    })?;
    add(load, &["delkit", "remkit", "rmkit", "deletekit"], |name| {
        command(name, "delkit")
            .executes(usage("delkit"))
            .then(word("name").suggests(kits::suggest).executes(delete))
    })?;
    add(load, &["kitreset", "resetkit"], |name| {
        command(name, "kitreset").executes(usage("kitreset")).then(
            word("name")
                .suggests(kits::suggest)
                .executes(|this, ctx, inv| {
                    let player = inv.player()?.uuid();
                    reset(this, ctx, inv, player)
                })
                .then(player_name("player").executes(reset_other)),
        )
    })
}

/// Everything the player carries, as a kit's entries.
fn carried(ctx: &Ctx<'_>, player: Uuid) -> Result<Vec<Item>> {
    let entity = ctx.entity(player);
    let slots = (0..36).map(|i| format!("container.{i}")).chain(
        [
            "armor.head",
            "armor.chest",
            "armor.legs",
            "armor.feet",
            "weapon.offhand",
        ]
        .map(str::to_owned),
    );
    let mut items = Vec::new();
    for slot in slots {
        let stack = entity.slot(&slot)?;
        if !stack.is_empty() {
            items.push(Item::Snbt(stack.to_snbt()?));
        }
    }
    Ok(items)
}

fn save(this: &SoulBasics, inv: &Invocation<'_>, name: &str, kit: String) -> bool {
    let key = format!("{STORED}{name}");
    let saved = this.core.store.update(|t| {
        let mut changes = vec![(key.clone(), Some(kit.clone()))];
        let before = kits::generation(t, name);
        // Deleting writes an empty kit; only a kit saved over that is a new one.
        let after = generation_after(t.get(&key).map(String::as_str), before);
        if !kit.is_empty() && after != before {
            changes.push((format!("{GENERATION}{name}"), Some(after.to_string())));
        }
        Ok::<_, ()>((changes, ()))
    });
    if let Err(e) = &saved {
        soulshale_plugin::error!("kit {name} could not be written: {e:?}");
        reply(inv, "error.save", &[]);
    }
    saved.is_ok()
}

fn create(this: &SoulBasics, ctx: &Ctx<'_>, inv: &Invocation<'_>) -> Result<i32> {
    let player = inv.player()?.uuid();
    let Some(name) = places::name(inv.string("name").unwrap_or_default()) else {
        return fail(inv, "error.name", &[]);
    };
    let Some(delay) = inv.string("delay").and_then(|d| d.parse::<i64>().ok()) else {
        return fail(inv, "error.delay", &[]);
    };
    let items = carried(ctx, player)?;
    if items.is_empty() {
        return fail(inv, "error.kit-empty", &[]);
    }
    // `/kit` needs a free slot for every stack, and armour does not give one.
    if items.len() > kits::SLOTS as usize {
        let (has, most) = (items.len().to_string(), kits::SLOTS.to_string());
        return fail(inv, "error.kit-too-big", &[&has, &most]);
    }
    let count = items.len().to_string();
    let kit = Kit {
        delay,
        items,
        message: None,
    };
    if !save(this, inv, &name, kit.write()) {
        return Ok(0);
    }
    reply(inv, "kit.created", &[&name, &count]);
    Ok(1)
}

fn delete(this: &SoulBasics, _: &Ctx<'_>, inv: &Invocation<'_>) -> Result<i32> {
    let typed = inv.string("name").unwrap_or_default();
    let Some(name) = places::name(typed).filter(|n| kits::find(this, n).is_some()) else {
        return fail(inv, "error.no-kit", &[typed]);
    };
    if !save(this, inv, &name, String::new()) {
        return Ok(0);
    }
    reply(inv, "kit.deleted", &[&name]);
    Ok(1)
}

fn reset(this: &SoulBasics, ctx: &Ctx<'_>, inv: &Invocation<'_>, player: Uuid) -> Result<i32> {
    let typed = inv.string("name").unwrap_or_default();
    let Some(name) = places::name(typed) else {
        return fail(inv, "error.no-kit", &[typed]);
    };
    ctx.entity(player).remove_data(&data_key(this, &name))?;
    reply(inv, "kit.reset", &[&name]);
    Ok(1)
}

/// The other player's data belongs to their own owner.
fn reset_other(this: &SoulBasics, _: &Ctx<'_>, inv: &Invocation<'_>) -> Result<i32> {
    let typed = inv.string("name").unwrap_or_default();
    let target = inv.string("player").unwrap_or_default();
    let Some(name) = places::name(typed) else {
        return fail(inv, "error.no-kit", &[typed]);
    };
    let Ok(player) = Player::find(target) else {
        return fail(inv, "error.no-player", &[target]);
    };
    let uuid = player.uuid();
    let key = data_key(this, &name);
    scheduler::run_on(Owner::of_entity(uuid), 0, move |ctx| {
        ctx.entity(uuid).remove_data(&key)
    })?;
    reply(inv, "kit.reset", &[typed]);
    Ok(1)
}
