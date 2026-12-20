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
        nearby_write: Option<bool>,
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
            !self.writes.is_empty()
                && m.recompute_area().is_some_and(|area| {
                    self.writes
                        .iter()
                        .take(512)
                        .any(|&((x, y, z), _, _)| area.contains([x, y, z]))
                })
        };
        (nav.pending_recompute || nav.delayed_recompute || nearby_write.unwrap_or_else(changed))
            .then_some(Destination::Refresh(goal))
    }
}

struct Request {
    id: u32,
    body: PathMob,
    goal: [i32; 3],
    limit: f32,
    budget: i32,
    horizontal: bool,
    path: Option<Path>,
}

type Check = Option<(RecomputeArea, bool)>;

/// Bound to the exact, collision-filtered list for this turn pass.
/// A callback that rebuilds the grid also drops outstanding predictions.
pub struct PathChanges<'a> {
    live: &'a [[i32; 3]],
    checks: Vec<Check>,
    verify: bool,
}

impl PathChanges<'_> {
    pub fn recycle(mut self, grid: &mut SeenGrid) {
        self.checks.clear();
        if self.checks.capacity() > grid.routes.checks.capacity() {
            grid.routes.checks = self.checks;
        }
    }

    pub fn apply(&self, slot: usize, m: &mut Mob) -> bool {
        // The route area is invariant throughout this read-only scan. In
        // particular a delayed refresh rejects *every* block immediately.
        if self.live.is_empty() {
            return false;
        }
        let Some(current) = m.recompute_area() else {
            return false;
        };
        if let Some(&Some((area, changed))) = self.checks.get(slot)
            && current == area
        {
            if self.verify {
                assert_eq!(
                    changed,
                    self.live.iter().any(|&p| m.should_recompute_path(p)),
                    "navigation invalidation mismatch for mob {}",
                    m.id
                );
            }
            if changed {
                m.queue_path_recompute();
            }
            return true;
        }
        if self.live.iter().any(|&p| current.contains(p)) {
            m.queue_path_recompute();
        }
        false
    }
}

#[derive(Default)]
pub(crate) struct Routes {
    #[cfg(feature = "mob-sweeps")]
    phases: [u64; 4],
    writes: Vec<[i32; 3]>,
    checks: Vec<Check>,
    requests: Vec<Request>,
    slots: FxHashMap<u32, usize>,
    cursor: (u64, u64),
    verify: bool,
    hits: AtomicUsize,
}

impl Routes {
    pub(crate) fn clear(&mut self) {
        #[cfg(feature = "mob-sweeps")]
        {
            self.phases = [0; 4];
        }
        self.writes.clear();
        self.checks.clear();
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
    pub fn bind_path_changes<'a>(&mut self, live: &'a [[i32; 3]]) -> PathChanges<'a> {
        // Raw writes may include unchanged collision shapes. Reject the
        // whole batch if the server excluded or appended even one edit.
        let routes = &mut self.routes;
        let checks = if routes.writes == live {
            std::mem::take(&mut routes.checks)
        } else {
            Vec::new()
        };
        PathChanges {
            live,
            checks,
            verify: routes.verify,
        }
    }

    /// Observe reuse without draining the benchmark's per-tick counters.
    pub fn path_usage(&self) -> (usize, usize) {
        (
            self.routes.requests.len(),
            self.routes.hits.load(Ordering::Relaxed),
        )
    }

    #[cfg(feature = "mob-sweeps")]
    pub fn navigation_phases(&self) -> [u64; 4] {
        self.routes.phases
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
        self.prepare_indexed_paths(mobs, rows, &index, input, mode, (true, true));
    }

    pub fn prepare_indexed_paths(
        &mut self,
        mobs: &[Mob],
        rows: &[Seen],
        index: &FxHashMap<u32, u32>,
        input: PathInputs<'_>,
        mode: PathMode,
        (requests, checks): (bool, bool),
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
        let predict = |m: &Mob| input.predict(m, mode, &position, None);
        #[cfg(feature = "mob-sweeps")]
        let start = std::time::Instant::now();
        let candidates: Vec<_> =
            if checks && refresh && !serial && (32..=512).contains(&input.writes.len()) {
                routes
                    .writes
                    .extend(input.writes.iter().map(|&((x, y, z), _, _)| [x, y, z]));
                let mut sorted = routes.writes.clone();
                sorted.sort_unstable_by_key(|p| p[0]);
                routes.checks.resize(mobs.len(), None);
                mobs.par_iter()
                    .zip(routes.checks.par_iter_mut())
                    .with_min_len(256)
                    .enumerate()
                    .filter_map(|(i, (m, check))| {
                        *check = m
                            .recompute_area()
                            .map(|area| (area, area.intersects_sorted(&sorted)));
                        let changed = check.is_some_and(|(_, changed)| changed);
                        input
                            .predict(m, mode, &position, Some(changed))
                            .map(|d| (i, d))
                    })
                    .collect()
            } else if refresh && !serial {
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
        #[cfg(feature = "mob-sweeps")]
        {
            routes.phases[0] = start.elapsed().as_nanos() as u64;
            routes.phases[3] = candidates.len() as u64;
        }
        if candidates.len() < 32 {
            return;
        }
        let request = |(i, destination): (usize, Destination)| {
            let m = &mobs[i];
            let nav = &m.ai.nav;
            let goal = match destination {
                Destination::Pursue(who, running) => {
                    let p = position(who)?;
                    let mut goal = [p.x.floor() as i32, p.y.floor() as i32, p.z.floor() as i32];
                    if melee && !nav.below_surface {
                        if !input.terrain.world.loaded(goal[0], goal[2])
                            || matches!(goal[1], i32::MIN | i32::MAX)
                        {
                            return None;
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
                        return None;
                    }
                    goal
                }
                Destination::Refresh(p) => p,
            };
            let budget = (nav.max_visited_nodes as f32 * nav.max_visited_multiplier) as i32;
            if !(1..=1024).contains(&budget) {
                return None;
            }
            Some(Request {
                id: m.id,
                body: m.path_mob(input.catalog, input.difficulty),
                goal,
                budget,
                limit: m.max_path_length(),
                horizontal: nav.horizontal_step_cost,
                path: None,
            })
        };
        // Keep the original prefix and input order even if many destinations
        // are rejected. Only the identity table needs a serial writer.
        let mut candidates = candidates;
        candidates.truncate(1024);
        #[cfg(feature = "mob-sweeps")]
        let start = std::time::Instant::now();
        if requests && !serial && candidates.len() >= 128 {
            routes.requests.par_extend(
                candidates
                    .into_par_iter()
                    .with_min_len(32)
                    .filter_map(request),
            );
        } else {
            routes
                .requests
                .extend(candidates.into_iter().filter_map(request));
        }
        #[cfg(feature = "mob-sweeps")]
        {
            routes.phases[1] = start.elapsed().as_nanos() as u64;
        }
        for (slot, r) in routes.requests.iter().enumerate() {
            routes.slots.insert(r.id, slot);
        }
        if matches!(
            mode,
            PathMode::Filtered
                | PathMode::FilteredVerify
                | PathMode::Starts
                | PathMode::StartsVerify
        ) && routes.requests.len() < 32
        {
            // Invalidation decisions remain useful even without an A* batch.
            routes.requests.clear();
            routes.slots.clear();
            return;
        }
        let solve = |r: &mut Request| {
            r.path = Finder::walking(input.terrain, &r.body)
                .horizontal_step_cost(r.horizontal)
                .find(&[r.goal], r.limit, 0, r.budget);
        };
        #[cfg(feature = "mob-sweeps")]
        let start = std::time::Instant::now();
        if serial {
            routes.requests.iter_mut().for_each(solve);
        } else {
            // Search costs vary by destination. Keep enough stealable
            // work even for the common 32–127 request batches.
            routes
                .requests
                .par_iter_mut()
                .with_min_len(2)
                .for_each(solve);
        }
        #[cfg(feature = "mob-sweeps")]
        {
            routes.phases[2] = start.elapsed().as_nanos() as u64;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Arc;

    #[test]
    fn block_checks_reject_stale_edits_and_moving_paths_at_a_negative_seam() {
        crate::mobs::world::with_test_world(&[], |w, types| {
            let view = MobWorld {
                game_time: 21,
                ..w.clone()
            };
            let mut m = Mob::new(
                1,
                Arc::new(types.types["minecraft:pig"].clone()),
                Vec3::new(-17.0, 65.0, 1.0),
                0.0,
            );
            m.ai.nav.path = Some(Path {
                nodes: [-17, -16]
                    .map(|x| PathNode {
                        x,
                        y: 64,
                        z: 0,
                        kind: PathType::Walkable,
                    })
                    .to_vec(),
                next: 0,
                target: [-16, 64, 0],
                dist_to_target: 0.0,
                reached: true,
            });
            let writes = vec![((-16, 64, 0), 0, 1); 32];
            let edits = [[-16, 64, 0]; 32];
            let mut grid = SeenGrid::default();
            let prepare = |grid: &mut SeenGrid, m: &Mob| {
                let mut input = view.path_inputs().unwrap();
                input.writes = &writes;
                grid.prepare_paths(std::slice::from_ref(m), &[], input, PathMode::StartsVerify);
            };
            prepare(&mut grid, &m);
            assert!(grid.bind_path_changes(&edits).apply(0, &mut m));
            assert!(m.ai.nav.pending_recompute);
            m.ai.nav.pending_recompute = false;
            prepare(&mut grid, &m);
            assert!(!grid.bind_path_changes(&[]).apply(0, &mut m));
            assert!(!m.ai.nav.pending_recompute);
            prepare(&mut grid, &m);
            m.ai.nav.delayed_recompute = true;
            assert!(!grid.bind_path_changes(&edits).apply(0, &mut m));
            assert!(!m.ai.nav.pending_recompute);
            m.ai.nav.delayed_recompute = false;
            assert!(!grid.bind_path_changes(&edits).apply(0, &mut m));
            assert!(m.ai.nav.pending_recompute);
            m.ai.nav.pending_recompute = false;
            prepare(&mut grid, &m);
            m.position.x -= 2.0; // center now exactly two blocks away
            assert!(!grid.bind_path_changes(&edits).apply(0, &mut m));
            assert!(!m.ai.nav.pending_recompute);
            prepare(&mut grid, &m);
            assert!(grid.bind_path_changes(&edits).apply(0, &mut m));
            assert!(!m.ai.nav.pending_recompute);
        });
    }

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
            let mut mobs: Vec<_> = (1..=128)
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
