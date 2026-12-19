//! Walkable corridors for grounded movement. Workers certify the floor and body
//! clearance. The ordered turn checks the actual sweep, including its halo.
use super::{Aabb, Axis, Floor, FxHashMap, SeenGrid};
use crate::{chunk::Section, chunk_map::ChunkMap, mobs::Seen};
use horizon_core::geometry::Vec3;
use horizon_world::block_collision::BlockCollisionRegistry;
use rayon::prelude::*;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Weak};

type Key = (i32, i32, i32);
type Mask = [u16; 16];

// The six sampled layers span at most two sections. Weak handles prevent
// address reuse and force Arc::make_mut to detach on a write without
// retaining the block payload of an unloaded section.
struct Dependencies {
    min_y: i32,
    lower: Weak<Section>,
    upper: Weak<Section>,
}

impl Dependencies {
    fn capture(chunks: &ChunkMap, (cx, y, cz): Key) -> Option<Self> {
        let chunk = chunks.get_chunk(cx, cz)?;
        let lower = chunk.section_index(y.checked_sub(2)?)?;
        let upper = chunk.section_index(y.checked_add(3)?)?;
        Some(Self {
            min_y: chunk.min_y(),
            lower: Arc::downgrade(&chunk.sections[lower]),
            upper: Arc::downgrade(&chunk.sections[upper]),
        })
    }

    fn current(&self, chunks: &ChunkMap, (cx, y, cz): Key) -> bool {
        let Some(chunk) = chunks.get_chunk(cx, cz) else {
            return false;
        };
        let same = |height, saved: &Weak<Section>| {
            chunk
                .section_index(height)
                .is_some_and(|i| Arc::as_ptr(&chunk.sections[i]) == saved.as_ptr())
        };
        chunk.min_y() == self.min_y && same(y - 2, &self.lower) && same(y + 3, &self.upper)
    }
}

#[derive(Default)]
struct Entry {
    mask: Mask,
    deps: Option<Dependencies>,
}

impl Entry {
    fn current(&self, chunks: &ChunkMap, key: Key) -> bool {
        self.deps.as_ref().is_some_and(|d| d.current(chunks, key))
    }
}

#[derive(Clone, Copy, PartialEq)]
pub enum TerrainMode {
    Cached,
    Verify,
    Local,
    LocalVerify,
    Rebuild,
    SerialRebuild,
}

#[derive(Default)]
pub(crate) struct Terrain {
    pub(crate) active: bool,
    cursor: (u64, u64),
    masks: FxHashMap<Key, Entry>,
    local: bool,
    pending: Vec<Key>,
    results: Vec<Mask>,
    built: usize,
    hits: AtomicUsize,
    verify: bool,
}

fn walkable(chunks: &ChunkMap, binding: &BlockCollisionRegistry<'_>, (cx, y, cz): Key) -> Mask {
    let mut mask = [0; 16];
    let Some(c) = chunks.get_chunk(cx, cz) else {
        return mask;
    };
    if y < c.min_y() + 2 || y > c.max_y() - 4 {
        return mask;
    }
    let mut cube = None;
    for z in 0..16 {
        for x in 0..16 {
            let floor = c.block(x, y - 1, z);
            if cube != Some(floor) {
                if binding.has_context_rule(floor)
                    || binding.reaches_out(floor)
                    || !matches!(binding.cached_shapes().cached_shape(floor), Ok(Some(s)) if s.is_block())
                {
                    continue;
                }
                cube = Some(floor);
            }
            if !binding.reaches_out(c.block(x, y - 2, z))
                && !binding.reaches_out(c.block(x, y + 3, z))
                && (y..y + 3).all(|h| {
                    let state = c.block(x, h, z);
                    !binding.may_collide(state) && !binding.reaches_out(state)
                })
            {
                mask[z as usize] |= 1 << x;
            }
        }
    }
    mask
}

impl SeenGrid {
    /// Keep a grid with its owning game and immutable collision registry.
    /// Local mode revalidates the two section identities after
    /// any world touch, including a column replacement or a lost change log.
    pub fn prepare_terrain(
        &mut self,
        rows: &[Seen],
        chunks: &ChunkMap,
        binding: &BlockCollisionRegistry<'_>,
        mode: TerrainMode,
    ) {
        let plan = &mut self.terrain;
        let local = matches!(mode, TerrainMode::Local | TerrainMode::LocalVerify);
        if matches!(mode, TerrainMode::Rebuild | TerrainMode::SerialRebuild)
            || plan.local != local
            || plan.masks.len() > rows.len().max(256)
        {
            plan.masks.clear();
        } else if plan.cursor != chunks.touch_cursor() {
            if local {
                plan.masks.retain(|&key, entry| entry.current(chunks, key));
            } else {
                plan.masks.clear();
            }
        }
        plan.local = local;
        plan.cursor = chunks.touch_cursor();
        plan.pending.clear();
        for row in rows {
            let feet = row.bounds.min_position();
            if !feet.is_finite() || feet.y.fract() != 0.0 {
                continue;
            }
            let key = (
                feet.x.floor_i32() >> 4,
                feet.y.floor_i32(),
                feet.z.floor_i32() >> 4,
            );
            if let std::collections::hash_map::Entry::Vacant(slot) = plan.masks.entry(key) {
                slot.insert(Entry::default());
                plan.pending.push(key);
                // Bound new work on sparse levels. A missing neighbor
                // always sends the whole sweep through the live resolver.
                if local && plan.pending.len() >= (rows.len() / 8).max(64) {
                    break;
                }
            }
        }
        if !plan.pending.is_empty() {
            let build = |&key: &Key| walkable(chunks, binding, key);
            if mode == TerrainMode::SerialRebuild {
                plan.results.clear();
                plan.results.extend(plan.pending.iter().map(build));
            } else {
                plan.pending
                    .par_iter()
                    .map(build)
                    .collect_into_vec(&mut plan.results);
            }
            for (&key, &mask) in plan.pending.iter().zip(&plan.results) {
                let deps = if local {
                    Dependencies::capture(chunks, key)
                } else {
                    None
                };
                plan.masks.insert(key, Entry { mask, deps });
            }
            plan.built += plan.pending.len();
        }
        plan.verify = matches!(mode, TerrainMode::Verify | TerrainMode::LocalVerify);
        plan.active = true;
    }

    pub fn terrain_stats(&self) -> (usize, usize) {
        (
            self.terrain.built,
            self.terrain.hits.load(Ordering::Relaxed),
        )
    }
}

impl Terrain {
    pub(crate) fn resolve(
        &self,
        chunks: &ChunkMap,
        bounds: Aabb,
        delta: Vec3,
    ) -> Option<(Vec3, bool)> {
        // A full floor clips Y first. No horizontal clipping means no step
        // retry. Tiny components have special rounding in collide_all.
        let changed = self.cursor != chunks.touch_cursor();
        if !self.active
            || (changed && !self.local)
            || !(-0.5..=-1.0e-5).contains(&delta.y)
            || (delta.x == 0.0 && delta.z == 0.0)
            || ![delta.x, delta.z]
                .into_iter()
                .all(|v| v == 0.0 || (1.0e-5..=1.0).contains(&v.abs()))
        {
            return None;
        }
        let feet = bounds.min(Axis::Y);
        let sweep = bounds.expand_towards(delta);
        let lo = sweep.min_position();
        let hi = sweep.max_position();
        if !lo.is_finite()
            || !hi.is_finite()
            || feet.fract() != 0.0
            || !(0.01..=2.99).contains(&(hi.y - feet))
            || [Axis::X, Axis::Z]
                .into_iter()
                .any(|a| !(0.01..=3.0).contains(&(bounds.max(a) - bounds.min(a))))
            || [lo.x, lo.z, hi.x, hi.z, feet]
                .into_iter()
                .any(|v| v.abs() > 30_000_000.0)
        {
            return None;
        }
        let x0 = (lo.x - 1.0e-7).floor_i32() - 1;
        let z0 = (lo.z - 1.0e-7).floor_i32() - 1;
        let x1 = (hi.x + 1.0e-7).floor_i32() + 1;
        let z1 = (hi.z + 1.0e-7).floor_i32() + 1;
        for cz in (z0 >> 4)..=(z1 >> 4) {
            for cx in (x0 >> 4)..=(x1 >> 4) {
                let key = (cx, feet as i32, cz);
                let entry = self.masks.get(&key)?;
                // A previous turn can mutate the world after preparation.
                if changed && !entry.current(chunks, key) {
                    return None;
                }
                let start = (x0 - (cx << 4)).max(0);
                let end = (x1 - (cx << 4)).min(15);
                let required = (u16::MAX << start) & (u16::MAX >> (15 - end));
                for z in z0.max(cz << 4)..=z1.min((cz << 4) + 15) {
                    if entry.mask[(z & 15) as usize] & required != required {
                        return None;
                    }
                }
            }
        }
        self.hits.fetch_add(1, Ordering::Relaxed);
        Some((Vec3::new(delta.x, 0.0, delta.z), self.verify))
    }
}
