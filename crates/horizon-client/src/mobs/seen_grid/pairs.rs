//! Parallel broad phase for pushes and solid entity contacts. The live
//! turn still decides eligibility, exact overlap and response in slot order.
use super::{Aabb, Axis, SeenGrid};
use crate::mobs::Seen;
use horizon_core::geometry::Vec3;
use rayon::prelude::*;
use std::sync::atomic::{AtomicUsize, Ordering};

#[derive(Default)]
pub(super) struct Pairs {
    pub(super) active: bool,
    verify: bool,
    envelopes: Vec<Aabb>,
    nearby: Vec<Option<Vec<u32>>>,
    dirty: [u64; 32],
    hits: AtomicUsize,
}

fn contains(outer: Aabb, inner: Aabb) -> bool {
    [Axis::X, Axis::Y, Axis::Z]
        .into_iter()
        .all(|axis| outer.min(axis) <= inner.min(axis) && inner.max(axis) <= outer.max(axis))
}

// A 4-block tile aliases every 128 blocks in Z or 256 in X. Aliasing
// only causes extra live queries. Include both edges even on a seam.
fn tiles(bounds: Aabb, mut visit: impl FnMut(usize, u64) -> bool) -> bool {
    let lo = bounds.min_position();
    let hi = bounds.max_position();
    if !lo.is_finite() || !hi.is_finite() {
        return false;
    }
    let tile = |v: f64| (v / 4.0).floor() as i32;
    let (x0, x1, z0, z1) = (tile(lo.x), tile(hi.x), tile(lo.z), tile(hi.z));
    if x0.abs_diff(x1) > 8 || z0.abs_diff(z1) > 8 {
        return false;
    }
    let mask = (x0..=x1).fold(0_u64, |m, x| m | (1 << (x & 63)));
    (z0..=z1).all(|z| visit((z & 31) as usize, mask))
}

impl Pairs {
    pub(super) fn publish(&mut self, slot: usize, bounds: Aabb) {
        if contains(self.envelopes[slot], bounds) {
            return;
        }
        // Even a resize inside one column can introduce a new contact.
        self.active = tiles(bounds, |z, mask| {
            self.dirty[z] |= mask;
            true
        });
    }
}

impl SeenGrid {
    /// Sparse columns already make the ordered query cheap.
    pub fn crowded(&self) -> bool {
        self.active_lists != 0 && self.cell_of.len() / self.active_lists >= 8
    }

    pub fn prepare_pairs(&mut self, rows: &[Seen], verify: bool) {
        let mut plan = std::mem::take(&mut self.pairs);
        plan.active = false;
        plan.dirty.fill(0);
        plan.verify = verify;
        plan.envelopes.clear();
        plan.envelopes.extend(rows.iter().map(|s| {
            let v = s.velocity;
            let limit = |v: f64| v.clamp(-1.25, 1.25);
            s.bounds
                .expand_towards(Vec3::new(limit(v.x), limit(v.y), limit(v.z)))
                .inflate(Vec3::new(0.25, 0.25, 0.25))
        }));
        let envelopes = &plan.envelopes;
        if rows.len() != self.cell_of.len()
            || envelopes
                .iter()
                .any(|b| !b.min_position().is_finite() || !b.max_position().is_finite())
        {
            self.pairs = plan;
            return;
        }
        plan.nearby.resize_with(rows.len(), || None);
        plan.nearby
            .par_iter_mut()
            .with_min_len(128)
            .zip(envelopes.par_iter())
            .for_each(|(result, &area)| {
                // A target's envelope reaches at most 1.5 beyond its
                // original bounds on either horizontal axis.
                let search = area.inflate(Vec3::new(1.51, 0.0, 1.51));
                let Some((lo, hi)) = self.query_columns(search) else {
                    *result = None;
                    return;
                };
                let out = result.get_or_insert_with(Vec::new);
                out.clear();
                let mut scanned = 0;
                for x in lo.0..=hi.0 {
                    for z in lo.1..=hi.1 {
                        let Some(i) = self.cell_at(x, z) else {
                            continue;
                        };
                        let list = &self.lists[i as usize];
                        scanned += list.len();
                        if scanned > 512 {
                            *result = None;
                            return;
                        }
                        out.extend(
                            list.iter()
                                .copied()
                                .filter(|&j| area.intersects(envelopes[j as usize])),
                        );
                    }
                }
                out.sort_unstable();
            });
        plan.active = true;
        self.pairs = plan;
    }

    pub fn pair_hits(&self) -> usize {
        self.pairs.hits.load(Ordering::Relaxed)
    }

    pub(crate) fn pairs_active(&self) -> bool {
        self.pairs.active
    }

    pub(crate) fn pair_slots(&self, slot: u32, area: Aabb, rows: &[Seen]) -> Option<&[u32]> {
        let plan = &self.pairs;
        let i = slot as usize;
        if !plan.active
            || rows.len() != plan.envelopes.len()
            || !contains(*plan.envelopes.get(i)?, area)
            || !tiles(area, |z, mask| plan.dirty[z] & mask == 0)
        {
            return None;
        }
        let slots = plan.nearby[i].as_deref()?;
        if plan.verify {
            let mut live = Vec::new();
            assert!(self.candidates(area, &mut live));
            let overlaps = |&j: &u32| rows[j as usize].bounds.intersects(area);
            assert!(
                slots
                    .iter()
                    .copied()
                    .filter(overlaps)
                    .eq(live.into_iter().filter(overlaps)),
                "contact mismatch at slot {slot} for {area:?}"
            );
        }
        plan.hits.fetch_add(1, Ordering::Relaxed);
        Some(slots)
    }
}
