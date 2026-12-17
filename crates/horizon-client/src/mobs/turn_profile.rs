//! Exclusive wall time for the benchmark's ordered cursor. No per-mob allocation.
use std::{cell::RefCell, marker::PhantomData, rc::Rc, time::Instant};

#[derive(Clone, Copy, Debug)]
pub enum Phase {
    Setup,
    Body,
    Base,
    ServerAi,
    Selectors,
    Navigation,
    Travel,
    BlockEffects,
    Push,
    Finish,
    Commit,
    Publish,
}

use Phase::*;
const PHASES: [Phase; 12] = [
    Setup,
    Body,
    Base,
    ServerAi,
    Selectors,
    Navigation,
    Travel,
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
}

impl Profile {
    fn switch(&mut self, next: Option<Phase>, now: Instant) -> Option<Phase> {
        let previous = self.active.take().map(|(phase, start)| {
            self.ns[phase as usize] += now.duration_since(start).as_nanos() as u64;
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

/// Drain on the server thread between benchmark repeats.
pub fn take() -> impl Iterator<Item = (Phase, u64, u64)> {
    let profile = PROFILE.take();
    assert!(profile.active.is_none());
    PHASES.into_iter().map(move |phase| {
        let i = phase as usize;
        (phase, profile.ns[i], profile.calls[i])
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Duration;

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
