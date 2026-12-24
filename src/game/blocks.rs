//! A loaded world's blocks, as the search for a safe place sees them.

use std::collections::HashMap;

use soulshale_plugin::{BlockPos, BlockState, Result, WorldMut, raw};

use crate::logic::safety::{Blocks, Cell, Harm};

/// The blocks of a world, each kind of state looked up once.
pub struct Loaded<'c> {
    world: WorldMut<'c>,
    seen: HashMap<BlockState, Cell>,
}

impl<'c> Loaded<'c> {
    pub fn new(world: WorldMut<'c>) -> Loaded<'c> {
        Loaded {
            world,
            seen: HashMap::new(),
        }
    }
}

impl Blocks for Loaded<'_> {
    fn cell(&mut self, x: i32, y: i32, z: i32) -> Option<Cell> {
        let pos = BlockPos { x, y, z };
        let state = self.world.block(pos).ok()?;
        if state == BlockState::NONE {
            return None;
        }
        if let Some(cell) = self.seen.get(&state) {
            return Some(cell.clone());
        }
        let cell = describe(state, pos).ok()?;
        self.seen.insert(state, cell.clone());
        Some(cell)
    }
}

fn describe(state: BlockState, pos: BlockPos) -> Result<Cell> {
    let mut boxes = Vec::new();
    raw::blocks::state_shape(state.0, pos, &mut |b| {
        boxes.push([b.min.x, b.min.y, b.min.z, b.max.x, b.max.y, b.max.z]);
    })?;
    let text = state.text()?;
    let id = text.split('[').next().unwrap_or_default();
    let harm = match id.strip_prefix("minecraft:").unwrap_or(id) {
        "lava" | "fire" | "soul_fire" | "powder_snow" | "sweet_berry_bush" | "wither_rose"
        | "nether_portal" | "end_portal" | "cobweb" => Harm::Inside,
        "magma_block" | "cactus" | "campfire" | "soul_campfire" => Harm::On,
        _ => Harm::None,
    };
    let water = matches!(
        id,
        "minecraft:water" | "minecraft:bubble_column" | "minecraft:kelp_plant" | "minecraft:kelp"
    ) || text.contains("waterlogged=true");
    Ok(Cell { boxes, harm, water })
}
