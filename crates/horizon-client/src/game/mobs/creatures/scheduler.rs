//! Feedback for optional snapshot jobs only. Never change the tick pool,
//! turn order, RNG mode or simulation rate to run a trial.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(super) enum Plan {
    #[default]
    Ordered,
    Starts,
    Bodies,
    Pursuits,
}

impl Plan {
    pub(super) fn initial(count: usize, lanes: usize) -> Self {
        match (count, lanes) {
            (6000.., 8..) => Self::Pursuits,
            (4096.., 8..) => Self::Bodies,
            (4096.., 4..) => Self::Starts,
            _ => Self::Ordered,
        }
    }

    pub(super) fn bodies(self) -> bool {
        matches!(self, Self::Bodies | Self::Pursuits)
    }

    fn lower(self) -> Self {
        match self {
            Self::Ordered | Self::Starts => Self::Ordered,
            Self::Bodies => Self::Starts,
            Self::Pursuits => Self::Bodies,
        }
    }

    fn higher(self, lanes: usize) -> Self {
        match self {
            Self::Ordered => Self::Starts,
            Self::Starts if lanes >= 8 => Self::Bodies,
            Self::Bodies => Self::Pursuits,
            _ => self,
        }
    }

    #[cfg(feature = "mob-tick-bench")]
    pub(super) fn label(self) -> &'static str {
        match self {
            Self::Ordered => "ordered",
            Self::Starts => "starts",
            Self::Bodies => "bodies",
            Self::Pursuits => "pursuits",
        }
    }
}

const PAIRS: usize = 10;
const SETTLE: usize = 24;
// Walk through different phases of periodic AI work instead of always
// probing the same point in a 20-tick cooldown.
const RECHECK: usize = 103;

#[derive(Default)]
pub(super) struct Scheduler {
    count: usize,
    lanes: usize,
    current: Plan,
    up: bool,
    remaining: usize,
    trial: Option<Trial>,
    terrain: bool,
    terrain_trial: Option<Trial>,
    pairs: bool,
    pair_trial: Option<Trial>,
    wasted: usize,
    missed_bodies: usize,
    busy_ticks: u32,
    useful_paths: u8,
    deferred_probe: bool,
}

struct Trial {
    candidate: Plan,
    samples: usize,
    first: f64,
    gains: [f64; PAIRS],
}

impl Trial {
    fn new(candidate: Plan) -> Self {
        Self {
            candidate,
            samples: 0,
            first: 0.0,
            gains: [0.0; PAIRS],
        }
    }

    // Alternate AB and BA to limit drift and selector parity bias.
    fn candidate_turn(&self) -> bool {
        matches!(self.samples % 4, 1 | 2)
    }

    fn record(&mut self, cost: f64) -> Option<bool> {
        let i = self.samples;
        let candidate = self.candidate_turn();
        self.samples += 1;
        if i.is_multiple_of(2) {
            self.first = cost;
            return None;
        }
        let (old, new) = if candidate {
            (self.first, cost)
        } else {
            (cost, self.first)
        };
        self.gains[i / 2] = (old - new) / old.max(1.0);
        if self.samples < 2 * PAIRS {
            return None;
        }
        // Six of ten pairs must improve by >3%. A single stall cannot
        // select or reject a schedule by its magnitude alone.
        Some(self.gains.iter().filter(|&&g| g > 0.03).count() >= 6)
    }
}

impl Scheduler {
    pub(super) fn choose(&mut self, count: usize, lanes: usize) -> Plan {
        if count < 2048 || lanes < 4 {
            *self = Self::default();
            return Plan::Ordered;
        }
        // A small spawn/despawn wave should not repeatedly cross a cutoff.
        if self.lanes != lanes || self.count.abs_diff(count) > self.count / 5 {
            let current = Plan::initial(count, lanes);
            *self = Self {
                count,
                lanes,
                current,
                // The first AI and damage bursts precede the regular
                // contact trial. The freshly built grid checks density.
                pairs: current != Plan::Ordered,
                up: current != Plan::Pursuits,
                remaining: SETTLE,
                ..Self::default()
            };
        }
        if let Some(t) = &self.trial
            && t.candidate_turn()
        {
            t.candidate
        } else {
            self.current
        }
    }

    pub(super) fn terrain(&self) -> bool {
        self.terrain
            ^ self
                .terrain_trial
                .as_ref()
                .is_some_and(Trial::candidate_turn)
    }

    pub(super) fn pairs(&self) -> bool {
        self.pairs ^ self.pair_trial.as_ref().is_some_and(Trial::candidate_turn)
    }

    pub(super) fn observe(
        &mut self,
        count: usize,
        elapsed_ns: u64,
        (planned, used): (usize, usize),
        body_hits: usize,
    ) {
        let cost = elapsed_ns as f64 / count.max(1) as f64;
        // A quiet ordered level has no reason to spend time testing the
        // grid. Track pressure even while waiting to retry or in a trial.
        self.busy_ticks = (self.busy_ticks << 1) | u32::from(elapsed_ns >= 25_000_000);
        // Count only large, busy passes where the live AI actually used
        // at least three quarters of prepared paths. Idle ticks age out.
        let useful = elapsed_ns >= 25_000_000 && planned >= 32 && used >= planned - planned / 4;
        self.useful_paths = (self.useful_paths << 1) | u8::from(useful);
        for (trial, enabled) in [
            (&mut self.terrain_trial, &mut self.terrain),
            (&mut self.pair_trial, &mut self.pairs),
        ] {
            if let Some(t) = trial {
                self.remaining = self.remaining.saturating_sub(1);
                if let Some(accept) = t.record(cost) {
                    if accept {
                        *enabled = !*enabled;
                    }
                    *trial = None;
                }
                return;
            }
        }
        if let Some(t) = &mut self.trial {
            if let Some(accept) = t.record(cost) {
                if accept {
                    self.current = t.candidate;
                    if self.current == Plan::Ordered {
                        self.terrain = false;
                        self.pairs = false;
                    }
                }
                self.trial = None;
                self.remaining = RECHECK;
                self.wasted = 0;
                self.missed_bodies = 0;
            }
            return;
        }

        // Don't confuse ticks with no due requests with unused work.
        let waste = planned != 0 && used < planned.div_ceil(4);
        self.wasted = if waste { self.wasted + 1 } else { 0 };
        self.missed_bodies = if self.current.bodies() && body_hits < count.div_ceil(4) {
            self.missed_bodies + 1
        } else {
            0
        };
        if self.missed_bodies >= 8 || self.wasted >= 8 {
            self.current = if self.missed_bodies >= 8 {
                Plan::Starts
            } else {
                self.current.lower()
            };
            if self.current == Plan::Ordered {
                self.terrain = false;
                self.pairs = false;
            }
            self.missed_bodies = 0;
            self.deferred_probe = false;
            self.useful_paths = 0;
            self.remaining = SETTLE;
            self.up = true;
            self.wasted = 0;
            return;
        }
        self.remaining = self.remaining.saturating_sub(1);
        // Compare geometry between plan trials with identical AI jobs.
        // Recheck even quiet levels if they already pay for terrain.
        if self.remaining == RECHECK - SETTLE
            && self.current != Plan::Ordered
            && (self.terrain || (self.busy_ticks & 0x00ff_ffff).count_ones() >= 6)
        {
            self.terrain_trial = Some(Trial::new(self.current));
        }
        // Leave the terrain decision fixed throughout the contact trial.
        if self.remaining == RECHECK - 2 * SETTLE
            && self.current != Plan::Ordered
            && (self.pairs || (self.busy_ticks & 0x00ff_ffff).count_ones() >= 6)
        {
            self.pair_trial = Some(Trial::new(self.current));
        }
        if self.remaining != 0 {
            return;
        }
        // Require at least six half-budget passes in the last 24.
        // Re-evaluate each tick so a stationary population can get busy.
        if self.current == Plan::Ordered && (self.busy_ticks & 0x00ff_ffff).count_ones() < 6 {
            return;
        }
        let higher = self.current.higher(self.lanes);
        let candidate = if self.current == Plan::Ordered || (self.up && higher != self.current) {
            higher
        } else {
            self.current.lower()
        };
        // Dropping pursuit retries or all ground searches during a burst
        // moves work back to the ordered turn. Skip at most one probe.
        // Leave body, terrain and contact comparisons independently eligible.
        if !self.deferred_probe
            && matches!(self.current, Plan::Pursuits | Plan::Starts)
            && candidate == self.current.lower()
            && self.useful_paths.count_ones() >= 6
        {
            self.deferred_probe = true;
            self.remaining = RECHECK;
            return;
        }
        self.deferred_probe = false;
        self.up = candidate == self.current.lower();
        self.trial = Some(Trial::new(candidate));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_busy_start_can_drop_unprofitable_contacts_on_the_first_trial() {
        let mut scheduler = Scheduler::default();
        scheduler.choose(6000, 8);
        assert!(scheduler.pairs());
        for _ in 0..123 {
            scheduler.choose(6000, 8);
            let cost = if scheduler.pairs() {
                40_000_000
            } else {
                30_000_000
            };
            scheduler.observe(6000, cost, (0, 0), 6000);
        }
        assert!(!scheduler.pairs());
    }

    #[test]
    fn contacts_can_win_and_back_off_independently_of_terrain() {
        let mut scheduler = Scheduler::default();
        for useful in [true, false] {
            for _ in 0..123 {
                scheduler.choose(6000, 8);
                let ns = if scheduler.pairs() == useful {
                    30_000_000
                } else {
                    40_000_000
                };
                scheduler.observe(6000, ns, (0, 0), 6000);
            }
            assert_eq!(scheduler.pairs(), useful);
            assert!(!scheduler.terrain());
        }
    }

    #[test]
    fn terrain_tracks_movement_cost_without_changing_the_ai_plan() {
        let mut scheduler = Scheduler::default();
        for (ticks, useful) in [(100, true), (130, false)] {
            for _ in 0..ticks {
                scheduler.choose(6000, 8);
                let elapsed = if scheduler.terrain() == useful {
                    28_000_000
                } else {
                    38_000_000
                };
                scheduler.observe(6000, elapsed, (0, 0), 6000);
            }
            assert_eq!(scheduler.choose(6000, 8), Plan::Pursuits);
            assert_eq!(scheduler.terrain(), useful);
        }
    }

    #[test]
    fn a_quiet_population_waits_for_sustained_pressure_before_testing_the_grid() {
        let mut scheduler = Scheduler::default();
        for i in 0..300 {
            assert_eq!(scheduler.choose(2400, 8), Plan::Ordered);
            scheduler.observe(
                2400,
                if i % 20 == 0 { 60_000_000 } else { 18_000_000 },
                (0, 0),
                0,
            );
        }
        let mut shared = false;
        for _ in 0..24 {
            shared |= scheduler.choose(2400, 8) == Plan::Starts;
            scheduler.observe(2400, 31_000_000, (0, 0), 0);
        }
        assert!(shared);
    }

    #[test]
    fn keeps_a_measured_win_then_rechecks_when_the_same_population_changes_work() {
        let mut scheduler = Scheduler::default();
        for _ in 0..60 {
            let plan = scheduler.choose(3000, 4);
            let ns = if plan == Plan::Ordered {
                30_000_000
            } else {
                25_000_000
            };
            scheduler.observe(3000, ns, (0, 0), 0);
        }
        assert_eq!(scheduler.choose(3000, 4), Plan::Starts);
        for _ in 0..130 {
            let plan = scheduler.choose(3000, 4);
            let ns = if plan == Plan::Ordered {
                25_000_000
            } else {
                30_000_000
            };
            scheduler.observe(3000, ns, (0, 0), 0);
        }
        assert_eq!(scheduler.choose(3000, 4), Plan::Ordered);
    }

    #[test]
    fn a_path_burst_defers_one_demotion_but_still_tests_a_cheaper_plan() {
        let mut scheduler = Scheduler::default();
        for _ in 0..60 {
            assert_eq!(scheduler.choose(6000, 8), Plan::Pursuits);
            scheduler.observe(6000, 44_000_000, (80, 72), 6000);
        }
        for _ in 0..100 {
            let plan = scheduler.choose(6000, 8);
            let ns = if plan == Plan::Bodies {
                30_000_000
            } else {
                44_000_000
            };
            scheduler.observe(6000, ns, (80, 72), 6000);
        }
        assert_eq!(scheduler.choose(6000, 8), Plan::Bodies);
    }

    #[test]
    fn a_burst_ending_before_the_trial_does_not_block_demotion() {
        let mut scheduler = Scheduler::default();
        for i in 0..50 {
            let plan = scheduler.choose(6000, 8);
            let ns = if plan == Plan::Bodies {
                30_000_000
            } else {
                44_000_000
            };
            let paths = if i < 16 { (80, 72) } else { (0, 0) };
            scheduler.observe(6000, ns, paths, 6000);
        }
        assert_eq!(scheduler.choose(6000, 8), Plan::Bodies);
    }

    #[test]
    fn small_changes_and_a_single_stall_do_not_switch_the_schedule() {
        let mut scheduler = Scheduler::default();
        assert_eq!(scheduler.choose(6000, 8), Plan::Pursuits);
        for i in 0..60 {
            let plan = scheduler.choose(5979, 8);
            let ns = if i == 24 {
                300_000_000
            } else if plan == Plan::Pursuits {
                50_000_000
            } else {
                49_000_000
            };
            scheduler.observe(5979, ns, (0, 0), 5979);
        }
        assert_eq!(scheduler.choose(5979, 8), Plan::Pursuits);
        assert_eq!(scheduler.choose(5979, 4), Plan::Starts);
        assert_eq!(scheduler.choose(1000, 4), Plan::Ordered);
        assert_eq!(scheduler.choose(8000, 1), Plan::Ordered);
    }

    #[test]
    fn stale_results_back_off_and_a_different_load_discards_the_trial() {
        let mut scheduler = Scheduler::default();
        for _ in 0..8 {
            assert_eq!(scheduler.choose(6000, 8), Plan::Pursuits);
            scheduler.observe(6000, 50_000_000, (80, 5), 6000);
        }
        for _ in 0..8 {
            assert_eq!(scheduler.choose(6000, 8), Plan::Bodies);
            scheduler.observe(6000, 50_000_000, (0, 0), 0);
        }
        assert_eq!(scheduler.choose(6000, 8), Plan::Starts);
        for _ in 0..28 {
            scheduler.choose(6000, 8);
            scheduler.observe(6000, 50_000_000, (0, 0), 6000);
        }
        assert_eq!(scheduler.choose(2600, 8), Plan::Ordered);
        assert_eq!(scheduler.choose(6200, 8), Plan::Pursuits);
    }
}
