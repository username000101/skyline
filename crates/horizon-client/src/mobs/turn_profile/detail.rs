//! Per-tick caller and node counts for the ordered thread. Speculative
//! finders on helpers are measured separately by the planner counters.
use std::{cell::RefCell, collections::BTreeMap, marker::PhantomData, rc::Rc, time::Instant};

type Label = &'static str;
type Caller = (Label, Label);

#[derive(Default)]
pub struct Tick {
    /// Calls, popped nodes, maximum popped by one search, elapsed ns.
    pub searches: BTreeMap<Caller, [u64; 4]>,
    /// Dispatched events and exclusive handler time in ns.
    pub events: BTreeMap<Label, [u64; 2]>,
    pub post_ns: BTreeMap<Label, u64>,
}

#[derive(Default)]
struct State {
    tick: Tick,
    caller: Option<Caller>,
    event: Option<(Label, Instant)>,
    stage: Option<(Label, Instant)>,
    enabled: bool,
}

thread_local! {
    static DETAIL: RefCell<State> = RefCell::default();
}

pub fn begin() {
    DETAIL.with_borrow_mut(|s| {
        *s = State {
            enabled: true,
            ..State::default()
        }
    });
}

pub fn finish() -> Tick {
    stage(None);
    DETAIL.take().tick
}

pub fn stage(next: Option<Label>) {
    DETAIL.with_borrow_mut(|s| {
        if !s.enabled {
            return;
        }
        let now = Instant::now();
        if let Some((name, start)) = s.stage.take() {
            *s.tick.post_ns.entry(name).or_default() += now.duration_since(start).as_nanos() as u64;
        }
        s.stage = next.map(|name| (name, now));
    });
}

#[must_use]
pub struct Goal(Option<Caller>, PhantomData<Rc<()>>);

pub fn goal(name: Label, action: Label) -> Goal {
    DETAIL.with_borrow_mut(|s| Goal(s.caller.replace((name, action)), PhantomData))
}

impl Drop for Goal {
    fn drop(&mut self) {
        DETAIL.with_borrow_mut(|s| s.caller = self.0);
    }
}

pub struct Search {
    pub visited: u64,
    start: Instant,
    caller: Caller,
    thread: PhantomData<Rc<()>>,
}

pub fn search() -> Option<Search> {
    DETAIL.with_borrow(|s| {
        s.enabled.then(|| Search {
            visited: 0,
            start: Instant::now(),
            caller: s.caller.unwrap_or_else(|| {
                use super::Phase::*;
                let phase = super::PROFILE.with_borrow(|p| p.active.map(|a| a.0));
                (
                    match phase {
                        Some(Navigation) => "Navigation",
                        Some(Sensors) => "Sensors",
                        Some(VillagerBrain) => "VillagerBrain",
                        Some(ServerAi) => "ServerAi",
                        _ => "Other",
                    },
                    "direct",
                )
            }),
            thread: PhantomData,
        })
    })
}

impl Drop for Search {
    fn drop(&mut self) {
        let ns = self.start.elapsed().as_nanos() as u64;
        DETAIL.with_borrow_mut(|s| {
            let row = s.tick.searches.entry(self.caller).or_default();
            row[0] += 1;
            row[1] += self.visited;
            row[2] = row[2].max(self.visited);
            row[3] += ns;
        });
    }
}

impl State {
    fn event_switch(&mut self, next: Option<Label>) -> Option<Label> {
        if !self.enabled || self.stage.is_none() {
            return None;
        }
        let now = Instant::now();
        let old = self.event.take().map(|(name, start)| {
            self.tick.events.entry(name).or_default()[1] +=
                now.duration_since(start).as_nanos() as u64;
            name
        });
        self.event = next.map(|name| (name, now));
        old
    }
}

#[must_use]
pub struct Event(Option<Label>, PhantomData<Rc<()>>);

pub fn event(name: Label) -> Event {
    DETAIL.with_borrow_mut(|s| {
        let previous = s.event_switch(Some(name));
        if s.event.is_some() {
            s.tick.events.entry(name).or_default()[0] += 1;
        }
        Event(previous, PhantomData)
    })
}

impl Drop for Event {
    fn drop(&mut self) {
        DETAIL.with_borrow_mut(|s| {
            s.event_switch(self.0);
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn nested_searches_and_events_restore_the_parent_and_reset() {
        begin();
        {
            let _parent = goal("follow", "tick");
            search().unwrap().visited = 4;
            {
                let _child = goal("avoid", "start");
                search().unwrap().visited = 7;
            }
            search().unwrap().visited = 3;
        }
        drop(event("before"));
        stage(Some("dispatch"));
        {
            let _parent = event("attack");
            let _child = event("sound");
        }
        let tick = finish();
        assert_eq!(&tick.searches[&("follow", "tick")][..3], &[2, 7, 4]);
        assert_eq!(&tick.searches[&("avoid", "start")][..3], &[1, 7, 7]);
        assert_eq!(tick.events.len(), 2);
        assert_eq!(tick.events["attack"][0], 1);
        assert_eq!(tick.events["sound"][0], 1);
        assert!(tick.events.values().map(|v| v[1]).sum::<u64>() <= tick.post_ns["dispatch"]);
        assert!(search().is_none());
        assert!(finish().searches.is_empty());
    }
}
