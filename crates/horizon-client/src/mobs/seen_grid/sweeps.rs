//! Speculative broad phase. A hit is only permission to skip distant slots.
//! The caller tests current boxes, vehicle links and solidity in slot order.
use super::{Aabb, Axis, SeenGrid};
use crate::mobs::Seen;
use horizon_core::geometry::Vec3;
use rayon::prelude::*;
use std::sync::atomic::{AtomicUsize, Ordering};

#[derive(Default)]
pub(crate) struct Sweeps {
    slots: Vec<u32>,
    solids: Vec<Aabb>,
    rows: Vec<(Aabb, u64)>,
    dirty: u64,
    hits: AtomicUsize,
}

impl SeenGrid {
    /// Called only on a snapshot worker, so Rayon reuses the tick pool.
    pub fn prepare_sweeps(&mut self, rows: &[Seen]) {
        let plan = &mut self.sweeps;
        plan.clear();
        for (i, row) in rows.iter().enumerate().filter(|(_, s)| s.may_block_mobs()) {
            if plan.slots.len() == 64 {
                plan.clear();
                return;
            }
            plan.slots.push(i as u32);
            plan.solids.push(row.bounds);
        }
        if plan.slots.len() < 24 {
            plan.clear();
            return;
        }
        let solids = &plan.solids;
        rows.par_iter()
            .with_min_len(128)
            .map(|row| {
                // Input can change before movement. Padding only affects hit rate.
                let area = row
                    .bounds
                    .expand_towards(row.velocity)
                    .inflate(Vec3::new(0.5, 0.5, 0.5));
                let mut mask = 0;
                for (i, b) in solids.iter().enumerate() {
                    if area.intersects(*b) {
                        mask |= 1_u64 << i;
                    }
                }
                (area, mask)
            })
            .collect_into_vec(&mut plan.rows);
    }

    pub fn sweep_hits(&self) -> usize {
        self.sweeps.hits.load(Ordering::Relaxed)
    }
}

impl Sweeps {
    pub(crate) fn active(&self) -> bool {
        !self.rows.is_empty()
    }

    pub(super) fn clear(&mut self) {
        self.rows.clear();
        self.slots.clear();
        self.solids.clear();
        self.dirty = 0;
    }

    pub(super) fn moved(&mut self, slot: usize, bounds: Aabb) {
        // Even a resize or movement within one grid cell can introduce a hit.
        if let Ok(i) = self.slots.binary_search(&(slot as u32))
            && self.solids[i] != bounds
        {
            self.dirty |= 1_u64 << i;
        }
    }

    pub(crate) fn candidates(&self, slot: u32, area: Aabb, slots: &[u32]) -> Option<u64> {
        let &(envelope, mask) = self.rows.get(slot as usize)?;
        if slots != self.slots
            || ![Axis::X, Axis::Y, Axis::Z].into_iter().all(|axis| {
                envelope.min(axis) <= area.min(axis) && area.max(axis) <= envelope.max(axis)
            })
        {
            return None;
        }
        self.hits.fetch_add(1, Ordering::Relaxed);
        Some(mask | self.dirty)
    }
}
