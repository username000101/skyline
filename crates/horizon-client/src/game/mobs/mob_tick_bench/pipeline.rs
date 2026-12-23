//! Experimental isolated terrain owner. One latest view request and one
//! immutable snapshot. No live server chunks, player writes or mod hooks.
use super::{RADIUS, Streaming, World};
use horizon_client::chunk::Chunk;
use std::{
    collections::HashMap,
    sync::{Arc, Mutex},
    thread::{self, JoinHandle},
    time::{Duration, Instant},
};

type Pos = (i32, i32);
type Terrain = Box<(Streaming, World)>;
type Columns = HashMap<Pos, Arc<Chunk>>;

#[derive(Default)]
struct Exchange {
    next: Pos,
    moves: Vec<Pos>,
    stop: bool,
    ready: Arc<Columns>,
    pending: usize,
    evicted: usize,
    calls: u64,
    work_ns: u64,
}

pub(super) struct Pipeline {
    state: Arc<Mutex<Exchange>>,
    worker: Option<JoinHandle<Terrain>>,
}

fn snapshot(world: &World, (x, z): Pos) -> Arc<Columns> {
    let mut ready = HashMap::new();
    for dx in -RADIUS..=RADIUS {
        for dz in -RADIUS..=RADIUS {
            let key = (x + dx, z + dz);
            if let Some(chunk) = world.chunks.get(&key).filter(|c| c.lit) {
                ready.insert(key, chunk.clone());
            }
        }
    }
    Arc::new(ready)
}

impl Pipeline {
    pub(super) fn start(mut terrain: Terrain) -> Result<Self, String> {
        let state = Arc::new(Mutex::new(Exchange {
            ready: snapshot(&terrain.1, terrain.0.center),
            ..Default::default()
        }));
        let exchange = state.clone();
        let worker = horizon_guest_stack::spawn("flight-terrain".into(), move || {
            let (stream, world) = &mut *terrain;
            let mut last = stream.center;
            loop {
                let next = {
                    let mut request = exchange.lock().unwrap();
                    for pos in request.moves.drain(..) {
                        stream.bench_request(pos);
                    }
                    if request.stop {
                        break;
                    }
                    request.next
                };
                if last == next {
                    if !stream.busy() && !stream.has_done() && !stream.bench_pending_views() {
                        thread::park();
                        continue;
                    }
                    stream.wait(Duration::from_millis(1));
                }
                let start = Instant::now();
                last = next;
                let evicted = stream.bench_update(world);
                let _ = horizon_client::spans::take_raw();
                let ready = snapshot(world, next);
                let pending = stream.pending();
                let mut out = exchange.lock().unwrap();
                out.evicted += evicted;
                out.calls += 1;
                // Do not publish a view superseded during the update.
                let old = if out.next == next {
                    out.pending = pending;
                    Some(std::mem::replace(&mut out.ready, ready))
                } else {
                    None
                };
                out.work_ns += start.elapsed().as_nanos() as u64;
                drop(out);
                drop(old);
            }
            terrain
        })
        .map_err(|e| e.to_string())?;
        Ok(Self {
            state,
            worker: Some(worker),
        })
    }

    pub(super) fn request(&self, center: Pos) -> (Arc<Columns>, usize, usize) {
        let mut view = self.state.lock().unwrap();
        let moved = view.next != center;
        if moved {
            view.moves.push(center);
        }
        view.next = center;
        let result = (
            view.ready.clone(),
            view.pending,
            std::mem::take(&mut view.evicted),
        );
        drop(view);
        if moved {
            self.worker.as_ref().unwrap().thread().unpark();
        }
        result
    }

    fn stop(&mut self) -> Option<thread::Result<Terrain>> {
        let worker = self.worker.take()?;
        self.state.lock().unwrap().stop = true;
        worker.thread().unpark();
        Some(worker.join())
    }

    pub(super) fn finish(mut self) -> Result<(Terrain, [u64; 2]), String> {
        let terrain = self.stop().unwrap().map_err(|_| "terrain owner crashed")?;
        let stats = self.state.lock().unwrap();
        Ok((terrain, [stats.calls, stats.work_ns]))
    }
}

impl Drop for Pipeline {
    fn drop(&mut self) {
        let _ = self.stop();
    }
}
