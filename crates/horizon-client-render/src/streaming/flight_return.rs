//! Reversal experiment for the isolated, read-only flight fixture. No disk,
//! entities or mod callbacks. Keep enough history for a 32-column return leg
//! plus the radius-six view and its generation halo.
use super::*;
use horizon_world::worldgen::decoration_order::vanilla_order;

type Key = (i32, i32);
const REACH: u32 = 44;

#[derive(Default)]
pub(super) struct FlightReturn {
    pub(super) batch: Option<usize>,
    pub(super) accepted: usize,
    pub(super) disk: bool,
    pub(super) disk_reads: usize,
    pub(super) stable: bool,
    pub(super) restore: bool,
    pub(super) full: FxHashMap<Key, Arc<Chunk>>,
    pub(super) partial: FxHashMap<Key, (Proto, bool)>,
    ordered: bool,
    route: VecDeque<Key>,
    leaving: Vec<Key>,
    pending_peak: usize,
    held: usize,
    views: usize,
    // full count, partial count, full bytes, partial bytes at largest sample
    peak: [usize; 4],
    // Each event records the view centre, operation, and column.
    events: Vec<[i32; 5]>,
}

impl Streaming {
    pub fn bench_return(&mut self, restore: bool, stable: bool, ordered: bool) {
        self.flight_return = Some(Box::new(FlightReturn {
            restore,
            stable,
            ordered,
            ..Default::default()
        }));
    }

    pub fn bench_disk(&mut self) {
        self.flight_return.as_mut().unwrap().disk = true;
    }

    pub fn bench_disk_reads(&self) -> usize {
        self.flight_return.as_ref().map_or(0, |h| h.disk_reads)
    }

    // Only the optional end-of-tick pass is capped. Queue ages still include
    // the time a result spends waiting for the next partial receipt.
    pub fn bench_batch(&mut self, world: &mut World, cap: usize) -> (usize, [u64; 5]) {
        use std::time::Instant;
        let start = Instant::now();
        self.flight_return.as_mut().unwrap().batch = Some(cap);
        self.advance_view(world);
        let ready = Instant::now();
        let plan = self.plan_update(world);
        let planned = Instant::now();
        let (commit, protos) = self.prepare_commit(world, plan);
        let prepared = Instant::now();
        let (_, removed) = self.submit_commit(world, commit, protos);
        let n = removed.len();
        self.retire(removed);
        let done = Instant::now();
        let h = self.flight_return.as_mut().unwrap();
        h.batch = None;
        (
            n,
            [
                h.accepted as u64,
                (ready - start).as_nanos() as u64,
                (planned - ready).as_nanos() as u64,
                (prepared - planned).as_nanos() as u64,
                (done - prepared).as_nanos() as u64,
            ],
        )
    }

    fn retire(&self, removed: Vec<Arc<Chunk>>) {
        if self.flight_return.as_ref().is_some_and(|h| h.disk) {
            for c in removed {
                self.save_finished(Arc::unwrap_or_clone(c));
            }
        }
    }

    pub fn bench_request(&mut self, next: Key) {
        if let Some(h) = self.flight_return.as_mut().filter(|h| h.ordered) {
            if h.route.back().copied().unwrap_or(self.center) != next {
                h.route.push_back(next);
                h.pending_peak = h.pending_peak.max(h.route.len());
            }
        } else {
            self.center = next;
        }
    }

    pub fn bench_pending_views(&self) -> bool {
        self.flight_return
            .as_ref()
            .is_some_and(|h| !h.route.is_empty())
    }

    pub fn bench_return_stats(&self) -> Option<([usize; 4], usize, usize)> {
        self.flight_return
            .as_ref()
            .map(|h| (h.peak, h.pending_peak, h.held))
    }

    fn advance_view(&mut self, world: &World) {
        if let Some(h) = self.flight_return.as_mut()
            && let Some(&next) = h.route.front()
        {
            // Advance at most one centre per scheduling pass. Completed jobs
            // stay marked through finalization. Never wait here on a worker.
            if h.ready(self.center, next, self.radius, |key| {
                self.decorated.contains(key) || world.chunks.contains_key(key)
            }) {
                self.center = h.route.pop_front().unwrap();
            }
        }
    }

    pub fn bench_update(&mut self, world: &mut World) -> usize {
        self.advance_view(world);
        let (_, removed) = self.update(world);
        let count = removed.len();
        self.retire(removed);
        count
    }

    pub fn bench_return_trace(&mut self) -> Vec<[i32; 5]> {
        self.flight_return
            .as_mut()
            .map(|r| std::mem::take(&mut r.events))
            .unwrap_or_default()
    }
}

impl FlightReturn {
    pub(super) fn record(&mut self, center: Key, op: i32, key: Key) {
        self.events.push([center.0, center.1, op, key.0, key.1]);
    }

    fn ready(
        &mut self,
        center: Key,
        next: Key,
        radius: i32,
        complete: impl Fn(&Key) -> bool,
    ) -> bool {
        if self.leaving.is_empty() {
            let r = radius + 2;
            for x in center.0 - r..=center.0 + r {
                for z in center.1 - r..=center.1 + r {
                    let key = (x, z);
                    if eligible(center, key, radius) && !eligible(next, key, radius) {
                        self.leaving.push(key);
                    }
                }
            }
        }
        self.leaving.retain(|k| !complete(k));
        self.held += usize::from(!self.leaving.is_empty());
        self.leaving.is_empty()
    }

    pub(super) fn sample(&mut self, bytes: impl Fn(&Proto) -> usize) {
        self.views += 1;
        if !self.views.is_multiple_of(8) {
            return;
        }
        let full = self.full.values().map(|c| c.heap_bytes()).sum::<usize>();
        let partial = self.partial.values().map(|(p, _)| bytes(p)).sum::<usize>();
        if full + partial > self.peak[2] + self.peak[3] {
            self.peak = [self.full.len(), self.partial.len(), full, partial];
        }
    }

    pub(super) fn prune(&mut self, center: Key) {
        let near = |&(x, z): &Key| {
            let (dx, dz) = (x.abs_diff(center.0), z.abs_diff(center.1));
            dx.max(dz) <= REACH && (!self.ordered || dx + dz <= 48)
        };
        self.full.retain(|k, _| near(k));
        self.partial.retain(|k, _| near(k));
    }

    pub(super) fn load(&mut self, center: Key, key: Key) -> Option<Done> {
        if let Some(chunk) = self.full.remove(&key) {
            self.record(center, 3, key);
            let mut chunk = Arc::unwrap_or_clone(chunk);
            // Run the ordinary lighting pass against the current neighbourhood.
            chunk.lit = false;
            chunk.light_loaded = false;
            return Some(Done::Generated(chunk));
        }
        if let Some((proto, decorated)) = self.partial.remove(&key) {
            self.record(center, 4, key);
            return Some(Done::Proto(key.0, key.1, proto, decorated));
        }
        self.record(center, 0, key);
        None
    }
}

// The flight fixture has one circular view, no extra or forced tickets.
// A full column needs every neighbour in its 3x3 square decorated.
fn eligible(center: Key, key: Key, radius: i32) -> bool {
    let dx = (key.0 - center.0).abs();
    let dz = (key.1 - center.1).abs();
    dx * dx + dz * dz <= (radius + 2).pow(2)
        || (dx - 1).max(0).pow(2) + (dz - 1).max(0).pow(2) <= (radius + 1).pow(2)
}

// Rank on first eligibility, even when a worker has not delivered the proto.
// Reassigning outstanding overlapping writes on every move made the order
// depend on how often the owner could drain its mailbox.
pub(super) fn rank_view(order: &mut DecorationOrder, ranges: &Ranges<'_>) {
    let (cx, cz) = ranges.center;
    let wanted = |x, z| ranges.in_range(x, z, 2) || ranges.near_finished(x, z, 1);
    for (x, z) in vanilla_order(ranges.center, ranges.radius) {
        if wanted(x, z) {
            order.rank_or_append(x, z);
        }
    }
    let r = ranges.radius + 2;
    let mut fringe = Vec::new();
    for x in cx - r..=cx + r {
        for z in cz - r..=cz + r {
            if wanted(x, z) && order.rank(x, z).is_none() {
                fringe.push((ranges.priority(x, z), x, z));
            }
        }
    }
    fringe.sort_unstable();
    for (_, x, z) in fringe {
        order.rank_or_append(x, z);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_unfinished_departing_neighbours_hold_the_view() {
        let mut h = FlightReturn::default();
        assert!(!h.ready((0, 0), (1, 0), 6, |&k| k != (-8, 1)));
        assert!(h.ready((0, 0), (1, 0), 6, |&k| k != (-7, 1)));
        assert!(!h.ready((1, 0), (0, 0), 6, |&k| k != (9, 0)));
    }

    #[test]
    fn trim_corners_but_keep_the_return_halo() {
        let mut h = FlightReturn {
            ordered: true,
            ..Default::default()
        };
        for k in [(10, 38), (32, 32)] {
            h.partial.insert(k, (Box::new(()), true));
        }
        h.prune((0, 0));
        assert!(h.load((0, 0), (10, 38)).is_some());
        assert!(h.load((0, 0), (32, 32)).is_none());
    }

    #[test]
    fn return_keeps_blocks_and_partial_neighbour_writes_but_relights() {
        let mut history = FlightReturn::default();
        let mut chunk = Chunk::empty(2, -3);
        chunk.set(1, 10, 1, 42);
        chunk.lit = true;
        chunk.light_loaded = true;
        history.full.insert((2, -3), Arc::new(chunk));
        history.partial.insert((3, -3), (Box::new(27u32), false));
        history.prune((2, 29));
        let Some(Done::Generated(full)) = history.load((2, 0), (2, -3)) else {
            panic!()
        };
        assert_eq!(full.get(1, 10, 1), 42);
        assert!(!full.lit && !full.light_loaded);
        let Some(Done::Proto(3, -3, proto, false)) = history.load((2, 0), (3, -3)) else {
            panic!()
        };
        assert_eq!(proto.downcast_ref::<u32>(), Some(&27));
        assert!(history.load((2, 0), (3, -3)).is_none());
    }

    #[test]
    fn overlapping_work_already_eligible_precedes_new_frontier() {
        let forced = HashSet::new();
        let mut view = Ranges {
            center: (0, 0),
            radius: 6,
            extra: &[],
            forced: &forced,
            cover: None,
            forced_cover: None,
            band: None,
        };
        let mut order = DecorationOrder::default();
        rank_view(&mut order, &view);
        view.center = (1, 0);
        rank_view(&mut order, &view);
        assert!(order.blocked(9, 0, |x, z| (x, z) == (8, 0)));
        assert!(!order.blocked(8, 0, |x, z| (x, z) == (9, 0)));
    }
}
