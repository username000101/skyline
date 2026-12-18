//! Batch the read-only part of living base ticks. The ordered cursor owns
//! currents, damage, teleports, particles, timers and random draws.
use super::SeenGrid;
use crate::mobs::{
    Mob, MobWorld,
    living::{Environment, Fluids},
};
use horizon_core::geometry::{Aabb, Vec3};
use rayon::prelude::*;
use std::sync::atomic::{AtomicUsize, Ordering};

#[derive(Clone, Copy, PartialEq)]
pub enum BodyMode {
    Serial,
    Parallel,
    Verify,
}

pub(crate) struct Probe {
    id: u32,
    bounds: Aabb,
    position: Vec3,
    width: f32,
    eye: f64,
    cursor: (u64, u64),
    verify: bool,
    fluids: Fluids,
    fire: f32,
    clear: bool,
}

#[derive(Default)]
pub(crate) struct Bodies {
    rows: Vec<Probe>,
    applied: AtomicUsize,
}

impl SeenGrid {
    pub fn prepare_bodies(&mut self, mobs: &[Mob], view: Environment<'_>, mode: BodyMode) {
        let cursor = view.world.chunks.touch_cursor();
        let measure = |m: &Mob| {
            let bounds = m.bounds();
            let eye = m.eye_y();
            let width = m.width();
            let clear = !crate::mobs::ai::in_wall(
                width,
                [m.position.x, eye, m.position.z],
                |x, y, z, _| view.world.block(x, y, z) != view.world.air,
            );
            Probe {
                id: m.id,
                bounds,
                position: m.position,
                width,
                eye,
                cursor,
                verify: mode == BodyMode::Verify,
                fluids: view.fluids_from(bounds, bounds.min_position().y, eye),
                fire: crate::motion::environment::fire_contact(view.world, view.registry, bounds),
                clear,
            }
        };
        let out = &mut self.bodies.rows;
        if mode == BodyMode::Serial {
            out.clear();
            out.extend(mobs.iter().map(measure));
        } else {
            mobs.par_iter()
                .with_min_len(128)
                .map(measure)
                .collect_into_vec(out);
        }
    }

    pub fn body_hits(&self) -> usize {
        self.bodies.applied.load(Ordering::Relaxed)
    }
}

impl Bodies {
    pub(super) fn clear(&mut self) {
        self.rows.clear();
    }

    pub(crate) fn lookup(&self, m: &Mob, w: &MobWorld) -> Option<&Probe> {
        if self.rows.is_empty() || m.extra.mount.is_some() || w.mob_hooks.is_some() {
            return None;
        }
        let probe = self.rows.get(*w.others_index?.get(&m.id)? as usize)?;
        if probe.id != m.id
            || probe.cursor != w.world.chunks.touch_cursor()
            || probe.bounds != m.bounds()
            || probe.eye != m.eye_y()
        {
            return None;
        }
        self.applied.fetch_add(1, Ordering::Relaxed);
        Some(probe)
    }
}

impl Probe {
    pub(crate) fn fluids(&self, w: &MobWorld) -> Fluids {
        if self.verify {
            let live = w.fluids(self.bounds, self.eye);
            let values = |f: Fluids| {
                (
                    f.water.to_bits(),
                    f.lava.to_bits(),
                    f.in_water,
                    f.in_lava,
                    f.eye_in_water,
                    f.eye_in_lava,
                )
            };
            assert_eq!(values(self.fluids), values(live));
        }
        self.fluids
    }

    pub(crate) fn fire(&self, m: &Mob, w: &MobWorld) -> Option<f32> {
        if self.cursor != w.world.chunks.touch_cursor() || self.bounds != m.bounds() {
            return None;
        }
        if self.verify {
            assert_eq!(
                self.fire,
                crate::motion::environment::fire_contact(w.world, w.registry, self.bounds)
            );
        }
        Some(self.fire)
    }

    pub(crate) fn clear_eye(&self, m: &Mob, w: &MobWorld) -> bool {
        // Fire damage can teleport an entity before the eye test.
        let clear = self.clear
            && self.cursor == w.world.chunks.touch_cursor()
            && self.position == m.position
            && self.width == m.width()
            && self.eye == m.eye_y();
        if self.verify && clear {
            assert!(!crate::mobs::ai::mob_in_wall(m, w));
        }
        clear
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Arc;

    #[test]
    fn body_batch_tracks_fire_water_and_rejects_moved_or_stale_rows() {
        crate::mobs::world::with_test_world(&[], |w, types| {
            let state = |name| w.registry.default_state(name).unwrap();
            let mut world = crate::world::World::new(state("minecraft:air"), 0);
            for cx in [-1, 0] {
                world
                    .chunks
                    .insert((cx, 0), Arc::new(crate::chunk::Chunk::empty(cx, 0)));
            }
            world.set(-1, 64, 0, state("minecraft:water")).unwrap();
            world.set(0, 64, 0, state("minecraft:fire")).unwrap();
            let kind = Arc::new(types.types["minecraft:pig"].clone());
            let mut mob = Mob::new(1, kind, Vec3::new(-0.1, 64.0, 0.5), 0.0);
            let index = [(mob.id, 0)].into_iter().collect();
            let mut grid = SeenGrid::default();
            for mode in [BodyMode::Serial, BodyMode::Verify] {
                let view = MobWorld {
                    others_index: Some(&index),
                    world: &world,
                    ..w.clone()
                };
                grid.prepare_bodies(std::slice::from_ref(&mob), view.environment(), mode);
                let probe = grid.bodies.lookup(&mob, &view).unwrap();
                assert!(probe.fluids(&view).in_water);
                assert_eq!(probe.fire(&mob, &view), Some(1.0));
                mob.position.x = 2.5;
                assert!(grid.bodies.lookup(&mob, &view).is_none());
                assert!(probe.fire(&mob, &view).is_none());
                assert!(!probe.clear_eye(&mob, &view));
                mob.position.x = -0.1;
            }
            world.set(-1, 64, 0, state("minecraft:air")).unwrap();
            let view = MobWorld {
                others_index: Some(&index),
                world: &world,
                ..w.clone()
            };
            assert!(grid.bodies.lookup(&mob, &view).is_none());
            grid.prepare_bodies(
                std::slice::from_ref(&mob),
                view.environment(),
                BodyMode::Verify,
            );
            assert!(
                !grid
                    .bodies
                    .lookup(&mob, &view)
                    .unwrap()
                    .fluids(&view)
                    .in_water
            );
        });
    }
}
