//! Where a player can be put without getting hurt: the original's safe teleport, on the
//! blocks' collision boxes.

/// A collision box inside its block: lowest and highest corner.
pub type Box3 = [f64; 6];

/// What a block does to a player.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Harm {
    #[default]
    None,
    /// Hurts whoever is inside it (lava, fire).
    Inside,
    /// Hurts whoever stands on it (magma, campfire).
    On,
}

#[derive(Clone, Debug, Default)]
pub struct Cell {
    pub boxes: Vec<Box3>,
    pub harm: Harm,
    /// Water: nothing to stand on, but nothing to fall through either.
    pub water: bool,
}

/// The blocks around a target. `None`: unknown (not loaded, outside the world).
pub trait Blocks {
    fn cell(&mut self, x: i32, y: i32, z: i32) -> Option<Cell>;
}

/// The world border: a square around a centre.
#[derive(Clone, Copy, Debug)]
pub struct Border {
    pub x: f64,
    pub z: f64,
    pub diameter: f64,
}

impl Border {
    pub fn contains(&self, x: f64, z: f64) -> bool {
        let half = self.diameter / 2.0;
        (x - self.x).abs() < half && (z - self.z).abs() < half
    }
}

/// Where the search may put a player, apart from what the blocks say.
#[derive(Clone, Copy, Debug, Default)]
pub struct Bounds {
    /// The Nether's roof: a target below it is never moved to this height or above.
    pub ceiling: Option<i32>,
    pub border: Option<Border>,
}

impl Bounds {
    fn allow(&self, target_y: f64, [x, y, z]: [f64; 3]) -> bool {
        let under = self
            .ceiling
            .is_none_or(|roof| floor(target_y + EPSILON) >= roof || floor(y + EPSILON) < roof);
        under && self.border.is_none_or(|border| border.contains(x, z))
    }
}

const HALF_WIDTH: f64 = 0.3;
const HEIGHT: f64 = 1.8;
const EPSILON: f64 = 1e-6;
/// The furthest fall without damage.
const FALL: i32 = 3;
/// How far down the ground is searched under a place without any.
const DROP: i32 = 64;
const RADIUS: i32 = 3;

#[expect(clippy::cast_possible_truncation, reason = "block positions")]
fn floor(n: f64) -> i32 {
    n.floor() as i32
}

/// Whether the box of `cell` at `block` cuts into the space between `min` and `max`.
fn cuts(part: &Box3, block: [i32; 3], min: [f64; 3], max: [f64; 3]) -> bool {
    let [ax, ay, az, bx, by, bz] = *part;
    let [x, y, z] = block.map(f64::from);
    let low = [x + ax, y + ay, z + az];
    let high = [x + bx, y + by, z + bz];
    low.iter()
        .zip(high)
        .zip(min.iter().zip(max))
        .all(|((&low, high), (&min, max))| low < max - EPSILON && high > min + EPSILON)
}

/// Nothing is in the body and nothing in it hurts.
fn free(blocks: &mut impl Blocks, x: f64, y: f64, z: f64) -> bool {
    let min = [x - HALF_WIDTH, y, z - HALF_WIDTH];
    let max = [x + HALF_WIDTH, y + HEIGHT, z + HALF_WIDTH];
    // One block below too: fences and walls stick out of their block.
    for by in floor(min[1]) - 1..=floor(max[1] - EPSILON) {
        for bx in floor(min[0])..=floor(max[0] - EPSILON) {
            for bz in floor(min[2])..=floor(max[2] - EPSILON) {
                let Some(cell) = blocks.cell(bx, by, bz) else {
                    return false;
                };
                if cell.harm == Harm::Inside && by >= floor(min[1]) {
                    return false;
                }
                if cell.boxes.iter().any(|b| cuts(b, [bx, by, bz], min, max)) {
                    return false;
                }
            }
        }
    }
    true
}

/// Whether falling from `y` ends on something harmless within `depth` blocks.
fn lands(blocks: &mut impl Blocks, x: f64, y: f64, z: f64, depth: i32) -> bool {
    let feet = floor(y + EPSILON);
    for by in (feet - depth - 1..=feet).rev() {
        let mut solid = false;
        let mut water = false;
        for bx in floor(x - HALF_WIDTH)..=floor(x + HALF_WIDTH - EPSILON) {
            for bz in floor(z - HALF_WIDTH)..=floor(z + HALF_WIDTH - EPSILON) {
                let Some(cell) = blocks.cell(bx, by, bz) else {
                    return false;
                };
                let below = cell.boxes.iter().any(|b| {
                    let min = [x - HALF_WIDTH, f64::from(by) - 1.0, z - HALF_WIDTH];
                    let max = [x + HALF_WIDTH, y + EPSILON * 2.0, z + HALF_WIDTH];
                    cuts(b, [bx, by, bz], min, max)
                });
                if cell.harm == Harm::Inside || (below && cell.harm == Harm::On) {
                    return false;
                }
                solid |= below;
                water |= cell.water;
            }
        }
        if solid || water {
            return true;
        }
    }
    false
}

fn safe(blocks: &mut impl Blocks, x: f64, y: f64, z: f64, depth: i32) -> bool {
    free(blocks, x, y, z) && lands(blocks, x, y, z, depth)
}

/// Offsets around the target, the nearest first; higher before lower.
fn around() -> Vec<(i32, i32, i32)> {
    let mut offsets = Vec::new();
    for dx in -RADIUS..=RADIUS {
        for dy in -RADIUS..=RADIUS {
            for dz in -RADIUS..=RADIUS {
                offsets.push((dx, dy, dz));
            }
        }
    }
    offsets.sort_by_key(|&(dx, dy, dz)| (dx * dx + dy * dy + dz * dz, -dy, dx, dz));
    offsets
}

/// The chunks the search around a target reads, the target's own last.
pub fn chunks(x: f64, z: f64) -> Vec<(i32, i32)> {
    let own = (floor(x) >> 4, floor(z) >> 4);
    let reach = |n: f64| (floor(n) - RADIUS - 1) >> 4..=(floor(n) + RADIUS + 1) >> 4;
    let mut all: Vec<(i32, i32)> = reach(x)
        .flat_map(|cx| reach(z).map(move |cz| (cx, cz)))
        .filter(|&chunk| chunk != own)
        .collect();
    all.push(own);
    all
}

/// The target itself when it is safe, else the nearest safe place; `None` when there is none.
pub fn find(blocks: &mut impl Blocks, target: [f64; 3], bounds: Bounds) -> Option<[f64; 3]> {
    let [x, y, z] = target;
    let allowed = |place| bounds.allow(y, place);
    if allowed(target) && safe(blocks, x, y, z, FALL) {
        return Some(target);
    }
    let base = floor(y + EPSILON);
    let centre = |bx: i32, bz: i32| (f64::from(bx) + 0.5, f64::from(bz) + 0.5);
    for (dx, dy, dz) in around() {
        let (cx, cz) = centre(floor(x) + dx, floor(z) + dz);
        let cy = f64::from(base + dy);
        // Standing on something, not hanging above it.
        if allowed([cx, cy, cz]) && safe(blocks, cx, cy, cz, 0) {
            return Some([cx, cy, cz]);
        }
    }
    // Nothing near: the place hangs in the air, so look for the ground below it.
    let (cx, cz) = centre(floor(x), floor(z));
    for down in 1..=DROP {
        // Never past something that hurts: lava above the place found would follow.
        let cell = blocks.cell(floor(x), base - down, floor(z))?;
        if cell.harm != Harm::None {
            return None;
        }
        let cy = f64::from(base - down);
        if allowed([cx, cy, cz]) && safe(blocks, cx, cy, cz, 0) {
            return Some([cx, cy, cz]);
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashMap;

    const FULL: Box3 = [0.0, 0.0, 0.0, 1.0, 1.0, 1.0];
    const SLAB: Box3 = [0.0, 0.0, 0.0, 1.0, 0.5, 1.0];

    /// Air everywhere except the given blocks; unknown below -10.
    #[derive(Default)]
    struct Map(HashMap<(i32, i32, i32), Cell>);

    impl Blocks for Map {
        fn cell(&mut self, x: i32, y: i32, z: i32) -> Option<Cell> {
            (y >= -10).then(|| self.0.get(&(x, y, z)).cloned().unwrap_or_default())
        }
    }

    impl Map {
        fn layer(mut self, y: i32, part: Box3, harm: Harm) -> Map {
            for x in -8..8 {
                for z in -8..8 {
                    let cell = Cell {
                        boxes: if harm == Harm::Inside {
                            Vec::new()
                        } else {
                            vec![part]
                        },
                        harm,
                        water: false,
                    };
                    self.0.insert((x, y, z), cell);
                }
            }
            self
        }

        fn put(mut self, x: i32, y: i32, z: i32, part: Box3) -> Map {
            let cell = Cell {
                boxes: vec![part],
                ..Cell::default()
            };
            self.0.insert((x, y, z), cell);
            self
        }
    }

    #[test]
    fn a_safe_target_stays_exactly() {
        let mut map = Map::default().layer(0, FULL, Harm::None);
        assert_eq!(
            find(&mut map, [1.2, 1.0, 1.7], Bounds::default()),
            Some([1.2, 1.0, 1.7])
        );
        let mut slab = Map::default().layer(0, SLAB, Harm::None);
        assert_eq!(
            find(&mut slab, [1.2, 0.5, 1.7], Bounds::default()),
            Some([1.2, 0.5, 1.7])
        );
    }

    #[test]
    fn a_built_over_target_moves_next_to_it() {
        let mut map = Map::default()
            .layer(0, FULL, Harm::None)
            .put(1, 1, 1, FULL)
            .put(1, 2, 1, FULL);
        let found = find(&mut map, [1.5, 1.0, 1.5], Bounds::default()).unwrap();
        assert_ne!(found, [1.5, 1.0, 1.5]);
        assert!(free(&mut map, found[0], found[1], found[2]));
    }

    #[test]
    fn harm_is_never_a_target() {
        let mut lava = Map::default().layer(0, FULL, Harm::Inside);
        assert_eq!(find(&mut lava, [1.5, 1.0, 1.5], Bounds::default()), None);
        let mut magma = Map::default().layer(0, FULL, Harm::On);
        assert_eq!(find(&mut magma, [1.5, 1.0, 1.5], Bounds::default()), None);
        // Lava under a removed floor.
        let mut pit = Map::default().layer(-2, FULL, Harm::Inside);
        assert_eq!(find(&mut pit, [1.5, 1.0, 1.5], Bounds::default()), None);
    }

    #[test]
    fn no_drop_through_lava() {
        let mut map = Map::default()
            .layer(-9, FULL, Harm::None)
            .layer(0, FULL, Harm::Inside);
        assert_eq!(find(&mut map, [1.5, 1.0, 1.5], Bounds::default()), None);
    }

    #[test]
    fn a_target_in_the_air_drops_to_the_ground() {
        let mut map = Map::default().layer(-9, FULL, Harm::None);
        assert_eq!(
            find(&mut map, [1.2, 30.0, 1.2], Bounds::default()),
            Some([1.5, -8.0, 1.5])
        );
        let mut void = Map::default();
        assert_eq!(find(&mut void, [1.2, 30.0, 1.2], Bounds::default()), None);
    }

    #[test]
    fn a_fence_below_is_not_walked_into() {
        let fence = [0.375, 0.0, 0.375, 0.625, 1.5, 0.625];
        let mut map = Map::default()
            .layer(0, FULL, Harm::None)
            .put(1, 1, 1, fence);
        assert!(!free(&mut map, 1.5, 2.0, 1.5));
        assert!(free(&mut map, 1.5, 2.5, 1.5));
    }

    #[test]
    fn the_nether_roof_is_not_reached_from_below() {
        // Netherrack up to the roof, built shut around the home at y 125.
        let mut map = Map::default();
        for y in 120..128 {
            map = map.layer(y, FULL, Harm::None);
        }
        let target = [1.5, 125.0, 1.5];
        let open = find(&mut map, target, Bounds::default());
        assert_eq!(open, Some([1.5, 128.0, 1.5]));
        let roof = Bounds {
            ceiling: Some(128),
            border: None,
        };
        assert_eq!(find(&mut map, target, roof), None);
        // Who set a home on the roof still gets there.
        let above = [1.5, 128.0, 1.5];
        assert_eq!(find(&mut map, above, roof), Some(above));
    }

    #[test]
    fn nothing_outside_the_border_is_a_place() {
        let border = Border {
            x: 0.0,
            z: 0.0,
            diameter: 4.0,
        };
        assert!(border.contains(1.9, -1.9));
        assert!(!border.contains(2.1, 0.0));
        let mut map = Map::default()
            .layer(0, FULL, Harm::None)
            .put(1, 1, 0, FULL)
            .put(1, 2, 0, FULL);
        let bounds = Bounds {
            ceiling: None,
            border: Some(border),
        };
        // The nearest free place would be beyond the edge at x 2.
        let found = find(&mut map, [1.5, 1.0, 0.5], bounds).unwrap();
        assert!(border.contains(found[0], found[2]), "{found:?}");
    }

    #[test]
    fn the_chunks_under_the_search_are_loaded() {
        assert_eq!(chunks(8.0, 8.0), [(0, 0)]);
        assert_eq!(chunks(2015.9, 8.0), [(126, 0), (125, 0)]);
        assert_eq!(chunks(-0.5, -0.5).last(), Some(&(-1, -1)));
        assert_eq!(chunks(-0.5, -0.5).len(), 4);
    }
}
