//! Ice crevasses. Plan both branches before any writes. Keep columns in
//! x/z order for provider draws and neighbor-sensitive sealing.
use super::{
    DecodeError, Object,
    block_feature::FeatureBlockBindings,
    block_predicate::BlockPredicate,
    feature::FeatureWorld,
    feature_graph::FeatureExecutionError,
    int_range, number_text,
    placement::PlacementContext,
    required,
    state_provider::BlockStateProvider,
    tree::{TreeDecoder, TreeResult, read, sample_optional, write},
    tree_blocks::{self as tb, TreeBlocks},
    value_provider::IntProvider,
};
use crate::registry::BlockStateId;
use horizon_core::{jmath, random::RandomSource};
use std::{
    collections::{BTreeMap, BTreeSet},
    sync::Arc,
};

#[derive(Clone, Debug)]
pub struct Crevasse {
    width: i32,
    length: i32,
    minimum: usize,
    cursor_range: i32,
    column_range: i32,
    twist: f32,
    taper: f32,
    turn: f32,
    depth: IntProvider,
    fill_depth: IntProvider,
    surface: BlockStateProvider,
    fill: BlockStateProvider,
    carvable: BlockPredicate,
    barrier: BlockPredicate,
    blocks: Arc<TreeBlocks>,
    air: BlockStateId,
}

#[derive(Clone, Copy)]
struct Column {
    top: i32,
    bottom: i32,
    original: BlockStateId,
}
type Columns = BTreeMap<(i32, i32), Column>;

fn neighbors((x, z): (i32, i32)) -> [(i32, i32); 4] {
    [
        (x, z.wrapping_sub(1)),
        (x.wrapping_add(1), z),
        (x, z.wrapping_add(1)),
        (x.wrapping_sub(1), z),
    ]
}

fn connected(columns: &mut Columns, origin: (i32, i32)) {
    // Test steepness against the complete plan, including rejected columns.
    let mut pending = vec![origin];
    let mut seen = BTreeSet::new();
    let mut keep = BTreeSet::new();
    while let Some(key) = pending.pop() {
        if !seen.insert(key) {
            continue;
        }
        let Some(col) = columns.get(&key) else {
            continue;
        };
        let adjacent = neighbors(key);
        if adjacent
            .iter()
            .any(|k| columns.get(k).is_some_and(|c| c.top.abs_diff(col.top) > 1))
        {
            continue;
        }
        keep.insert(key);
        pending.extend(adjacent);
    }
    columns.retain(|key, _| keep.contains(key));
}

impl Crevasse {
    pub(crate) fn decode(
        json: &str,
        bindings: &FeatureBlockBindings<'_>,
        depth: usize,
        remaining: &mut usize,
    ) -> Result<Self, DecodeError> {
        let obj: Object = serde_json::from_str(json)?;
        let field = |name| required(&obj, name);
        let int = |name, lo, hi| int_range(field(name)?, name, lo, hi);
        let float = |name, hi| {
            let value: f32 = number_text(field(name)?)?
                .parse()
                .map_err(|_| DecodeError::Field(name))?;
            (0.0..=hi)
                .contains(&value)
                .then_some(value)
                .ok_or(DecodeError::Field(name))
        };
        let mut decoder = TreeDecoder {
            bindings,
            depth,
            remaining,
        };
        Ok(Self {
            width: int("max_width", 2, 8)?,
            length: int("max_length", 4, 16)?,
            minimum: int("min_footprint", 1, 32)? as usize,
            cursor_range: int("cursor_surface_search_range", 1, i32::MAX)?,
            column_range: int("column_surface_search_range", 1, i32::MAX)?,
            twist: float("twistiness", 16.0)?,
            taper: float("tapering", 1.0)?,
            turn: float("turn_factor", 1.0)?,
            depth: decoder.int_provider(field("carve_depth")?, 1, i32::MAX)?,
            fill_depth: decoder.int_provider(field("fill_depth")?, 1, i32::MAX)?,
            surface: decoder.provider(field("surface_block")?)?,
            fill: decoder.provider(field("fill_block")?)?,
            carvable: BlockPredicate::decode_with_blocks(
                field("carvable_blocks")?.get(),
                depth + 1,
                remaining,
                Some(bindings),
            )?,
            barrier: BlockPredicate::decode_with_blocks(
                field("acceptable_barrier")?.get(),
                depth + 1,
                remaining,
                Some(bindings),
            )?,
            blocks: bindings.tree_blocks()?,
            air: bindings
                .registry()
                .default_state("minecraft:air")
                .ok_or(DecodeError::Field("air"))?,
        })
    }

    fn find<W: FeatureWorld + PlacementContext>(
        &self,
        world: &mut W,
        [x, y, z]: [i32; 3],
        range: i32,
    ) -> TreeResult<Option<Column>, W::Error> {
        let top = y.wrapping_add(range / 2);
        let mut open = self
            .blocks
            .is_air(read(world, [x, top.wrapping_add(1), z])?);
        let min = world
            .min_y()
            .map_err(FeatureExecutionError::Query)?
            .max(top.wrapping_sub(range));
        for y in (min..=top).rev() {
            let state = read(world, [x, y, z])?;
            if self
                .carvable
                .test(world, [x, y, z])
                .map_err(FeatureExecutionError::Query)?
                && open
            {
                return Ok(Some(Column {
                    top: y,
                    bottom: y,
                    original: state,
                }));
            }
            open = self.blocks.is_air(state);
        }
        Ok(None)
    }

    fn carve<W: FeatureWorld + PlacementContext>(
        &self,
        world: &mut W,
        random: &mut impl RandomSource,
        columns: &Columns,
        key: (i32, i32),
        fill_y: i32,
    ) -> TreeResult<(), W::Error> {
        let (x, z) = key;
        let col = columns[&key];
        for y in (col.bottom..=col.top).rev() {
            let pos = [x, y, z];
            let fill = sample_optional(&self.fill, world, random, pos)?.filter(|_| y <= fill_y);
            if fill.is_none() {
                for (a, b) in neighbors(key) {
                    if self.blocks.has(read(world, [a, y, b])?, tb::ANY_FLUID) {
                        if y == col.top {
                            return Ok(());
                        }
                        return self.cap(world, random, [x, col.top, z]);
                    }
                }
            }
            let state = fill.unwrap_or(self.air);
            for (a, b) in neighbors(key) {
                let side = [a, y, b];
                if !self
                    .barrier
                    .test(world, side)
                    .map_err(FeatureExecutionError::Query)?
                    && !columns
                        .get(&(a, b))
                        .is_some_and(|c| (c.bottom..=c.top).contains(&y))
                    && !self.blocks.same_block(read(world, side)?, state)
                {
                    write(world, side, col.original, 2)?;
                }
            }
            write(world, pos, state, 2)?;
            if fill.is_some() && y == col.bottom {
                let below = tb::offset(pos, 0, -1, 0);
                if !self
                    .barrier
                    .test(world, below)
                    .map_err(FeatureExecutionError::Query)?
                    && !self.blocks.same_block(read(world, below)?, state)
                {
                    write(world, below, col.original, 2)?;
                }
            }
        }
        self.cap(world, random, [x, col.top, z])
    }

    fn cap<W: FeatureWorld + PlacementContext>(
        &self,
        world: &mut W,
        random: &mut impl RandomSource,
        pos: [i32; 3],
    ) -> TreeResult<(), W::Error> {
        if let Some(state) = sample_optional(&self.surface, world, random, pos)? {
            write(world, pos, state, 2)?;
        }
        Ok(())
    }

    pub(crate) fn place<W: FeatureWorld + PlacementContext>(
        &self,
        world: &mut W,
        random: &mut impl RandomSource,
        [ox, oy, oz]: [i32; 3],
    ) -> TreeResult<bool, W::Error> {
        let depth = self.depth.sample(random)?;
        if oy
            <= world
                .min_y()
                .map_err(FeatureExecutionError::Query)?
                .wrapping_add(depth)
        {
            return Ok(false);
        }
        let steps = self.length / 2;
        let angle = random.next_float() * std::f32::consts::TAU;
        let fill_depth = self.fill_depth.sample(random)?;
        let mut columns = Columns::new();
        for mut yaw in [angle, angle + std::f32::consts::PI] {
            let (mut x, mut z, mut prev, mut accel) = (ox as f64, oz as f64, oy, 0.0f32);
            for step in 0..steps {
                x += jmath::cos(yaw as f64);
                z += jmath::sin(yaw as f64);
                accel =
                    accel * 0.5 + random.next_gaussian() as f32 * random.next_float() * self.twist;
                yaw += accel * self.turn;
                let (cx, cz) = (x.floor() as i32, z.floor() as i32);
                let Some(center) = self.find(world, [cx, prev, cz], self.cursor_range)? else {
                    continue;
                };
                prev = center.top;
                let factor = 1.0 - step as f32 / steps as f32 * self.taper;
                let radius = (self.width as f32 * 0.5 * factor).max(0.5);
                let limit = radius.ceil() as i32;
                let max_depth = ((depth as f32 * factor) as i32).max(1);
                for dx in -limit..=limit {
                    for dz in -limit..=limit {
                        if (dx * dx + dz * dz) as f32 > radius * radius {
                            continue;
                        }
                        let key = (cx.wrapping_add(dx), cz.wrapping_add(dz));
                        if columns.contains_key(&key) {
                            continue;
                        }
                        let Some(mut col) =
                            self.find(world, [key.0, prev, key.1], self.column_range)?
                        else {
                            continue;
                        };
                        for _ in 1..max_depth {
                            let below = col.bottom.wrapping_sub(1);
                            if !self
                                .carvable
                                .test(world, [key.0, below, key.1])
                                .map_err(FeatureExecutionError::Query)?
                            {
                                break;
                            }
                            col.bottom = below;
                        }
                        columns.insert(key, col);
                    }
                }
            }
        }
        connected(&mut columns, (ox, oz));
        if columns.len() < self.minimum {
            return Ok(false);
        }
        let lowest = columns
            .values()
            .map(|c| c.top)
            .min()
            .expect("positive footprint");
        let fill_y = oy.wrapping_sub(fill_depth).min(lowest.wrapping_sub(1));
        for &key in columns.keys() {
            self.carve(world, random, &columns, key, fill_y)?;
        }
        Ok(true)
    }
}
