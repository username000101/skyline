//! Speculate only on ground pursuits and navigation refreshes. The AI cursor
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
    Refresh,
    RefreshSerial,
    RefreshVerify,
    Melee,
    MeleeSerial,
    MeleeVerify,
    Starts,
    StartsVerify,
    Filtered,
    FilteredVerify,
}

impl PathMode {
    fn scope(self) -> (bool, bool) {
        let melee = matches!(
            self,
            PathMode::Melee
                | PathMode::MeleeSerial
                | PathMode::MeleeVerify
                | PathMode::Filtered
                | PathMode::FilteredVerify
                | PathMode::Starts
                | PathMode::StartsVerify
        );
        let refresh = melee
            || matches!(
                self,
                PathMode::Refresh | PathMode::RefreshSerial | PathMode::RefreshVerify
            );
        (melee, refresh)
    }
}

type BlockWrite = ((i32, i32, i32), u32, u32);

#[derive(Clone, Copy)]
pub struct PathInputs<'a> {
    terrain: Terrain<'a>,
    catalog: &'a std::sync::Arc<horizon_world::attributes::entity::Catalog>,
    difficulty: u8,
    now: i64,
    player: Option<Vec3>,
    writes: &'a [BlockWrite],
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
            player: self
                .selected_player()
                .filter(|p| p.alive)
                .map(|p| p.position),
            writes: self.world.path_writes.as_deref().unwrap_or_default(),
            cursor: self.world.chunks.touch_cursor(),
        })
    }
}

enum Destination {
    Pursue(Who, bool),
    Refresh([i32; 3]),
}

impl PathInputs<'_> {
    fn predict(
        &self,
        m: &Mob,
        mode: PathMode,
        position: &impl Fn(Who) -> Option<Vec3>,
    ) -> Option<Destination> {
        let (melee, refresh) = mode.scope();
        let nav = &m.ai.nav;
        if m.extra.mount.is_some()
            || m.ai.navigation_redirect.is_some()
            || nav.evaluator() != Evaluator::Walk
            || !m.can_update_path()
        {
            return None;
        }
        // Selectors run before navigation, and may replace even an active path.
        if let Some(who) = m.ai.target
            && (who != Who::Player || (melee && self.player.is_some()))
            && (refresh || (m.on_ground && nav.is_done()))
        {
            let start = (super::super::dab::selector_tick(m) + 1 + i64::from(m.id)) % 2 == 0
                && m.ai.goals.may_start_pursuit(self.now);
            if start {
                return Some(Destination::Pursue(who, false));
            }
            // The occasional random retry stays on the server. If this
            // prediction is skipped, a pending nav refresh can still qualify.
            if melee
                && !matches!(mode, PathMode::Starts | PathMode::StartsVerify)
                && let Some(origin) = m.ai.goals.pursuit_origin_due()
                && (!matches!(mode, PathMode::Filtered | PathMode::FilteredVerify)
                    || position(who).is_some_and(|p| {
                        crate::mobs::goals::MeleeAttack::needs_new_target(origin, p)
                    }))
            {
                return Some(Destination::Pursue(who, true));
            }
        }
        if !refresh
            || nav.reach_range != 0
            || self.now.saturating_sub(nav.time_last_recompute) <= 20
        {
            return None;
        }
        let goal = nav.target_pos?;
        // Raw writes are only a prediction. The server still tests collision
        // changes, including writes made while the tick is in progress.
        let changed = || {
            !nav.is_done()
                && self
                    .writes
                    .iter()
                    .take(512)
                    .any(|&((x, y, z), _, _)| m.should_recompute_path([x, y, z]))
        };
        (nav.pending_recompute || nav.delayed_recompute || changed())
            .then_some(Destination::Refresh(goal))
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
    /// Observe reuse without draining the benchmark's per-tick counters.
    pub fn path_usage(&self) -> (usize, usize) {
        (
            self.routes.requests.len(),
            self.routes.hits.load(Ordering::Relaxed),
        )
    }

    pub fn path_stats(&self) -> (usize, usize) {
        (
            self.routes.requests.len(),
            self.routes.hits.swap(0, Ordering::Relaxed),
        )
    }

    #[cfg(test)]
    pub(crate) fn prepare_paths(
        &mut self,
        mobs: &[Mob],
        rows: &[Seen],
        input: PathInputs<'_>,
        mode: PathMode,
    ) {
        let mut index = FxHashMap::default();
        for (i, row) in rows.iter().enumerate() {
            index.entry(row.id).or_insert(i as u32);
        }
        self.prepare_indexed_paths(mobs, rows, &index, input, mode);
    }

    pub fn prepare_indexed_paths(
        &mut self,
        mobs: &[Mob],
        rows: &[Seen],
        index: &FxHashMap<u32, u32>,
        input: PathInputs<'_>,
        mode: PathMode,
    ) {
        let position = |who| match who {
            Who::Player => input.player,
            Who::Mob(id) => {
                let row = rows.get(*index.get(&id)? as usize)?;
                (row.alive && row.id == id).then_some(row.position)
            }
        };
        let routes = &mut self.routes;
        routes.clear();
        routes.cursor = input.cursor;
        routes.verify = matches!(
            mode,
            PathMode::Verify
                | PathMode::RefreshVerify
                | PathMode::MeleeVerify
                | PathMode::FilteredVerify
                | PathMode::StartsVerify
        );
        let serial = matches!(
            mode,
            PathMode::Serial | PathMode::RefreshSerial | PathMode::MeleeSerial
        );
        let (melee, refresh) = mode.scope();
        let predict = |m: &Mob| input.predict(m, mode, &position);
        let candidates: Vec<_> = if refresh && !serial {
            mobs.par_iter()
                .with_min_len(256)
                .enumerate()
                .filter_map(|(i, m)| predict(m).map(|d| (i, d)))
                .collect()
        } else {
            mobs.iter()
                .enumerate()
                .filter_map(|(i, m)| predict(m).map(|d| (i, d)))
                .take(1024)
                .collect()
        };
        if candidates.len() < 32 {
            return;
        }
        for (i, destination) in candidates.into_iter().take(1024) {
            let m = &mobs[i];
            let nav = &m.ai.nav;
            let goal = match destination {
                Destination::Pursue(who, running) => {
                    let Some(p) = position(who) else { continue };
                    let mut goal = [p.x.floor() as i32, p.y.floor() as i32, p.z.floor() as i32];
                    if melee && !nav.below_surface {
                        if !input.terrain.world.loaded(goal[0], goal[2])
                            || matches!(goal[1], i32::MIN | i32::MAX)
                        {
                            continue;
                        }
                        goal = Mob::ground_goal(input.terrain, goal);
                    }
                    // A running goal will reuse the current path before A*.
                    if running
                        && !nav.is_done()
                        && nav.target_pos == Some(goal)
                        && !nav.pending_recompute
                        && !nav.delayed_recompute
                    {
                        continue;
                    }
                    goal
                }
                Destination::Refresh(p) => p,
            };
            let budget = (nav.max_visited_nodes as f32 * nav.max_visited_multiplier) as i32;
            if !(1..=1024).contains(&budget) {
                continue;
            }
            routes.slots.insert(m.id, routes.requests.len());
            routes.requests.push(Request {
                body: m.path_mob(input.catalog, input.difficulty),
                goal,
                budget,
                limit: m.max_path_length(),
                horizontal: nav.horizontal_step_cost,
                path: None,
            });
        }
        if matches!(
            mode,
            PathMode::Filtered
                | PathMode::FilteredVerify
                | PathMode::Starts
                | PathMode::StartsVerify
        ) && routes.requests.len() < 32
        {
            routes.clear();
            return;
        }
        let solve = |r: &mut Request| {
            r.path = Finder::walking(input.terrain, &r.body)
                .horizontal_step_cost(r.horizontal)
                .find(&[r.goal], r.limit, 0, r.budget);
        };
        if serial {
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
    fn delayed_navigation_refresh_waits_and_crosses_chunk_boundary() {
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
            let kind = Arc::new(types.types["minecraft:pig"].clone());
            let goal = [2, 64, 1];
            let mut mobs: Vec<_> = (1..=64)
                .map(|id| {
                    let mut m = Mob::new(id, kind.clone(), Vec3::new(-1.5, 64.0, 1.5), 0.0);
                    m.on_ground = true;
                    m.ai.nav.delayed_recompute = true;
                    m.ai.nav.target_pos = Some(goal);
                    m
                })
                .collect();
            let mut grid = SeenGrid::default();
            for tick in [20, 21] {
                let view = MobWorld {
                    world: &world,
                    game_time: tick,
                    ..w.clone()
                };
                grid.prepare_paths(
                    &mobs,
                    &[],
                    view.path_inputs().unwrap(),
                    PathMode::RefreshVerify,
                );
                let live = MobWorld {
                    others_grid: Some(&grid),
                    ..view
                };
                mobs[0].nav_tick(&live);
                let nav = &mobs[0].ai.nav;
                if tick == 20 {
                    assert!(nav.path.is_none() && nav.delayed_recompute);
                    assert_eq!(grid.path_stats(), (0, 0));
                } else {
                    let path = nav.path.as_ref().unwrap();
                    assert!(path.reached && !nav.delayed_recompute);
                    assert_eq!(path.nodes.last().map(|n| n.x), Some(2));
                    assert_eq!(grid.path_stats().1, 1);
                }
            }
        });
    }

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
