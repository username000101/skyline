//! Reversal experiment for the isolated, read-only flight fixture. No disk,
//! entities or mod callbacks. Keep enough history for a 32-column return leg
//! plus the radius-six view and its generation halo.
use super::*;
use horizon_world::worldgen::decoration_order::vanilla_order;

type Key = (i32, i32);
const REACH: u32 = 44;

#[derive(Default)]
pub(super) struct FlightReturn {
    pub(super) stable: bool,
    pub(super) restore: bool,
    pub(super) full: FxHashMap<Key, Arc<Chunk>>,
    pub(super) partial: FxHashMap<Key, (Proto, bool)>,
    // Each event records the view centre, operation, and column.
    events: Vec<[i32; 5]>,
}

impl Streaming {
    pub fn bench_return(&mut self, restore: bool, stable: bool) {
        self.flight_return = Some(Box::new(FlightReturn {
            restore,
            stable,
            ..Default::default()
        }));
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

    pub(super) fn prune(&mut self, center: Key) {
        let near = |&(x, z): &Key| x.abs_diff(center.0) <= REACH && z.abs_diff(center.1) <= REACH;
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
