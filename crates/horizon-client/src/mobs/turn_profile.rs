//! Exclusive wall time for the benchmark's ordered cursor. No per-mob allocation.
pub mod detail;
use std::{cell::RefCell, marker::PhantomData, rc::Rc, time::Instant};

#[derive(Clone, Copy, Debug)]
pub enum Phase {
    PathSearch,
    Spatial,
    GridQuery,
    Sight,
    VillagerBrain,
    Sensors,
    Setup,
    Body,
    Base,
    ServerAi,
    Selectors,
    Navigation,
    Travel,
    MoveSetup,
    MoveEntities,
    MoveResolve,
    MovePosition,
    MoveSupport,
    MoveFinish,
    BlockEffects,
    Push,
    Finish,
    Commit,
    Publish,
}

use Phase::*;
const PHASES: [Phase; 24] = [
    PathSearch,
    Spatial,
    GridQuery,
    Sight,
    VillagerBrain,
    Sensors,
    Setup,
    Body,
    Base,
    ServerAi,
    Selectors,
    Navigation,
    Travel,
    MoveSetup,
    MoveEntities,
    MoveResolve,
    MovePosition,
    MoveSupport,
    MoveFinish,
    BlockEffects,
    Push,
    Finish,
    Commit,
    Publish,
];

#[derive(Default)]
struct Profile {
    active: Option<(Phase, Instant)>,
    ns: [u64; PHASES.len()],
    calls: [u64; PHASES.len()],
    movement: Movement,
    last_resolve_ns: u64,
}

/// Counts for calls that reached the scene resolver. Categories may overlap.
#[derive(Default)]
pub struct Movement {
    pub empty_entities: u64,
    pub entity_boxes: u64,
    pub zero_input: u64,
    pub blocked_descent: u64,
    pub blocked_resolve_ns: u64,
    pub fast_descents: u64,
    pub horizontal_clip: u64,
    pub chunk_crossings: u64,
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum DescentMode {
    Reference,
    Verify,
    Fast,
}

pub fn descent_mode() -> DescentMode {
    static MODE: std::sync::OnceLock<DescentMode> = std::sync::OnceLock::new();
    *MODE.get_or_init(
        || match std::env::var("MOB_TICK_BENCH_DESCENT").as_deref() {
            Ok("reference") => DescentMode::Reference,
            Ok("verify") => DescentMode::Verify,
            Ok("fast") | Err(_) => DescentMode::Fast,
            Ok(value) => panic!("unknown descent mode {value}"),
        },
    )
}

/// Called immediately after closing MoveResolve, before any nested movement.
pub fn record_descent(fast: bool) {
    PROFILE.with_borrow_mut(|p| {
        p.movement.blocked_resolve_ns += p.last_resolve_ns;
        p.movement.fast_descents += u64::from(fast);
    });
}

pub fn record_move(
    boxes: usize,
    zero_input: bool,
    blocked_descent: bool,
    horizontal_clip: bool,
    crossed: bool,
) {
    PROFILE.with_borrow_mut(|p| {
        let m = &mut p.movement;
        m.empty_entities += u64::from(boxes == 0);
        m.entity_boxes += boxes as u64;
        m.zero_input += u64::from(zero_input);
        m.blocked_descent += u64::from(blocked_descent);
        m.horizontal_clip += u64::from(horizontal_clip);
        m.chunk_crossings += u64::from(crossed);
    });
}

impl Profile {
    fn switch(&mut self, next: Option<Phase>, now: Instant) -> Option<Phase> {
        let previous = self.active.take().map(|(phase, start)| {
            let elapsed = now.duration_since(start).as_nanos() as u64;
            if matches!(phase, MoveResolve) {
                self.last_resolve_ns = elapsed;
            }
            self.ns[phase as usize] += elapsed;
            phase
        });
        self.active = next.map(|phase| (phase, now));
        previous
    }
}

thread_local! {
    static PROFILE: RefCell<Profile> = RefCell::default();
}

/// Restore the enclosing phase on every exit, including a skipped cursor slot.
#[must_use]
pub struct Scope(Option<Phase>, PhantomData<Rc<()>>);

impl Scope {
    /// Adjacent stages of one move share a single clock read at each boundary.
    pub fn advance(&mut self, phase: Phase) {
        PROFILE.with_borrow_mut(|p| {
            p.calls[phase as usize] += 1;
            p.switch(Some(phase), Instant::now());
        });
    }
}

impl Drop for Scope {
    fn drop(&mut self) {
        PROFILE.with_borrow_mut(|p| {
            p.switch(self.0, Instant::now());
        });
    }
}

pub fn enter(phase: Phase) -> Scope {
    PROFILE.with_borrow_mut(|p| {
        p.calls[phase as usize] += 1;
        Scope(p.switch(Some(phase), Instant::now()), PhantomData)
    })
}

/// Differences of consecutive cursor totals without resetting movement counters.
#[derive(Default)]
pub struct TickProfile {
    totals: [[u64; 2]; PHASES.len()],
}

impl TickProfile {
    pub fn sample(&mut self) -> [[u64; 2]; PHASES.len()] {
        PROFILE.with_borrow(|p| {
            assert!(p.active.is_none());
            std::array::from_fn(|i| {
                let [ns, calls] = std::mem::replace(&mut self.totals[i], [p.ns[i], p.calls[i]]);
                [p.ns[i] - ns, p.calls[i] - calls]
            })
        })
    }
}

/// Drain on the server thread between benchmark repeats.
pub fn take() -> (impl Iterator<Item = (Phase, u64, u64)>, Movement) {
    let profile = PROFILE.take();
    assert!(profile.active.is_none());
    let timings = PHASES.into_iter().map(move |phase| {
        let i = phase as usize;
        (phase, profile.ns[i], profile.calls[i])
    });
    (timings, profile.movement)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Duration;

    #[test]
    fn samples_split_nested_queries_and_preserve_repeat_totals() {
        let mut ticks = TickProfile::default();
        {
            let _parent = enter(Selectors);
            let _child = enter(PathSearch);
        }
        let first = ticks.sample();
        assert_eq!(first[PathSearch as usize][1], 1);
        assert_eq!(first[Selectors as usize][1], 1);
        assert_eq!(ticks.sample(), [[0; 2]; PHASES.len()]);
        drop(enter(PathSearch));
        assert_eq!(ticks.sample()[PathSearch as usize][1], 1);
        assert_eq!(take().0.map(|(_, _, n)| n).sum::<u64>(), 3);
    }

    #[test]
    fn adjacent_move_stages_restore_parent_and_drain_between_repeats() {
        {
            let _travel = enter(Travel);
            let mut movement = enter(MoveSetup);
            movement.advance(MoveEntities);
            movement.advance(MoveResolve);
            record_move(0, false, true, false, false);
            record_move(2, false, false, true, true);
        }
        let (timings, m) = take();
        assert_eq!(timings.map(|(_, _, n)| n).sum::<u64>(), 4);
        assert_eq!(
            (m.empty_entities, m.entity_boxes, m.blocked_descent),
            (1, 2, 1)
        );
        assert_eq!((m.horizontal_clip, m.chunk_crossings), (1, 1));
        let (mut timings, m) = take();
        assert!(timings.all(|(_, ns, calls)| ns == 0 && calls == 0));
        assert_eq!(m.entity_boxes, 0);
    }

    #[test]
    fn child_time_is_excluded_and_parent_resumes() {
        let mut p = Profile::default();
        let start = Instant::now();
        p.switch(Some(Body), start);
        let parent = p.switch(Some(Travel), start + Duration::from_micros(10));
        p.switch(parent, start + Duration::from_micros(80));
        p.switch(None, start + Duration::from_micros(110));
        assert_eq!(p.ns[Body as usize], 40_000);
        assert_eq!(p.ns[Travel as usize], 70_000);
    }
}
