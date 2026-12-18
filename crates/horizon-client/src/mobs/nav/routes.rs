//! Speculate only on ground searches for a known mob target. The AI cursor
//! still requests a path and applies all navigation side effects in order.
use super::*;
use crate::fast_hash::FxHashMap;
use crate::mobs::{Seen, Who, path::Terrain, seen_grid::SeenGrid};
use rayon::prelude::*;
use std::sync::atomic::{AtomicUsize, Ordering};

#[derive(Clone, Copy, PartialEq)]
pub enum PathMode {
    Serial,
    Parallel,
    Verify,
}

#[derive(Clone, Copy)]
pub struct PathInputs<'a> {
    terrain: Terrain<'a>,
    catalog: &'a std::sync::Arc<horizon_world::attributes::entity::Catalog>,
    difficulty: u8,
    now: i64,
    cursor: (u64, u64),
}

impl<'a> MobWorld<'a> {
    pub fn path_inputs(&self) -> Option<PathInputs<'a>> {
        // MeleeAttack cannot start before its first 20-tick cooldown.
        (self.mob_hooks.is_none() && self.game_time >= 20).then(|| PathInputs {
            terrain: self.into(),
            catalog: self.attributes,
            difficulty: self.difficulty.id,
            now: self.game_time,
            cursor: self.world.chunks.touch_cursor(),
        })
    }
}

struct Request {
    body: PathMob,
    goal: [i32; 3],
    limit: f32,
    budget: i32,
    horizontal: bool,
    path: Option<Path>,
}

#[derive(Default)]
pub(crate) struct Routes {
    requests: Vec<Request>,
    slots: FxHashMap<u32, usize>,
    cursor: (u64, u64),
    verify: bool,
    hits: AtomicUsize,
}

impl Routes {
    pub(crate) fn clear(&mut self) {
        self.requests.clear();
        self.slots.clear();
    }

    pub(crate) fn lookup(
        &self,
        m: &Mob,
        w: &MobWorld,
        body: &PathMob,
        targets: &[[i32; 3]],
        limit: f32,
        budget: i32,
    ) -> Option<(Option<Path>, bool)> {
        if self.requests.is_empty()
            || w.mob_hooks.is_some()
            || self.cursor != w.world.chunks.touch_cursor()
        {
            return None;
        }
        let r = &self.requests[*self.slots.get(&m.id)?];
        if targets != [r.goal]
            || limit != r.limit
            || budget != r.budget
            || m.ai.nav.horizontal_step_cost != r.horizontal
            || body != &r.body
        {
            return None;
        }
        self.hits.fetch_add(1, Ordering::Relaxed);
        Some((r.path.clone(), self.verify))
    }
}

impl SeenGrid {
    pub fn path_stats(&self) -> (usize, usize) {
        (
            self.routes.requests.len(),
            self.routes.hits.swap(0, Ordering::Relaxed),
        )
    }

    pub fn prepare_paths(
        &mut self,
        mobs: &[Mob],
        rows: &[Seen],
        input: PathInputs<'_>,
        mode: PathMode,
    ) {
        let routes = &mut self.routes;
        routes.clear();
        routes.cursor = input.cursor;
        routes.verify = mode == PathMode::Verify;
        // Limit wasted work when just a few selectors may start pursuit.
        let candidates: Vec<_> = mobs
            .iter()
            .filter_map(|m| {
                let Who::Mob(id) = m.ai.target? else {
                    return None;
                };
                if !m.on_ground
                    || !m.ai.nav.is_done()
                    || m.ai.nav.evaluator() != Evaluator::Walk
                    || m.extra.mount.is_some()
                    || m.ai.navigation_redirect.is_some()
                    || (super::super::dab::selector_tick(m) + 1 + i64::from(m.id)) % 2 != 0
                    || !m.ai.goals.may_start_pursuit(input.now)
                {
                    return None;
                }
                Some((m, id))
            })
            .take(1024)
            .collect();
        if candidates.len() < 32 {
            return;
        }
        let positions: FxHashMap<_, _> = rows
            .iter()
            .filter(|s| s.alive)
            .map(|s| (s.id, s.position))
            .collect();
        for (m, id) in candidates {
            let Some(p) = positions.get(&id) else {
                continue;
            };
            let nav = &m.ai.nav;
            let budget = (nav.max_visited_nodes as f32 * nav.max_visited_multiplier) as i32;
            if !(1..=1024).contains(&budget) {
                continue;
            }
            routes.slots.insert(m.id, routes.requests.len());
            routes.requests.push(Request {
                body: m.path_mob(input.catalog, input.difficulty),
                goal: [p.x.floor() as i32, p.y.floor() as i32, p.z.floor() as i32],
                budget,
                limit: m.max_path_length(),
                horizontal: nav.horizontal_step_cost,
                path: None,
            });
        }
        let solve = |r: &mut Request| {
            r.path = Finder::walking(input.terrain, &r.body)
                .horizontal_step_cost(r.horizontal)
                .find(&[r.goal], r.limit, 0, r.budget);
        };
        if mode == PathMode::Serial {
            routes.requests.iter_mut().for_each(solve);
        } else {
            routes
                .requests
                .par_iter_mut()
                .with_min_len(8)
                .for_each(solve);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Arc;

    #[test]
    fn pursuit_crosses_chunk_boundary_and_rejects_changed_inputs() {
        crate::mobs::world::with_test_world(&[], |w, types| {
            let block = |name| w.registry.default_state(name).unwrap();
            let mut world = crate::world::World::new(block("minecraft:air"), 0);
            for x in [-1, 0] {
                world
                    .chunks
                    .insert((x, 0), Arc::new(crate::chunk::Chunk::empty(x, 0)));
            }
            for x in -3..=3 {
                world.set(x, 63, 1, block("minecraft:stone")).unwrap();
            }
            let kind = Arc::new(types.types["minecraft:zombie"].clone());
            let mut mobs: Vec<_> = (1..=128)
                .map(|id| {
                    let mut m = Mob::new(id, kind.clone(), Vec3::new(-1.5, 64.0, 1.5), 0.0);
                    m.on_ground = true;
                    m.ai.target = Some(Who::Mob(200));
                    m
                })
                .collect();
            let target = Mob::new(200, kind, Vec3::new(2.5, 64.0, 1.5), 0.0);
            let rows = [target.seen(None, &crate::items::Items::empty())];
            let mut grid = SeenGrid::default();
            let goal = [2, 64, 1];
            for mode in [PathMode::Serial, PathMode::Verify] {
                let view = MobWorld {
                    world: &world,
                    game_time: 21,
                    ..w.clone()
                };
                grid.prepare_paths(&mobs, &rows, view.path_inputs().unwrap(), mode);
                let live = MobWorld {
                    others_grid: Some(&grid),
                    ..view
                };
                let m = &mut mobs[0];
                let path = m.create_path_to(&live, goal, 0).unwrap();
                assert!(path.reached);
                assert_eq!(path.nodes.last().map(|n| n.x), Some(2));
                assert_eq!(grid.path_stats().1, 1);
                m.create_path_to(&live, [1, 64, 1], 0);
                m.create_path_to(&live, goal, 1);
                m.position.x += 0.25;
                m.create_path_to(&live, goal, 0);
                m.position.x -= 0.25;
                assert_eq!(grid.path_stats().1, 0);
            }
            for y in 64..=66 {
                world.set(0, y, 1, block("minecraft:stone")).unwrap();
            }
            let view = MobWorld {
                world: &world,
                others_grid: Some(&grid),
                ..w.clone()
            };
            let path = mobs[0].create_path_to(&view, goal, 0);
            assert!(!path.is_some_and(|p| p.reached));
            assert_eq!(grid.path_stats().1, 0);
        });
    }
}
