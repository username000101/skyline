//! A second world's server-side generation and lighting share the process
//! with the fixed factory. Keep terrain out of the factory's AI inputs.
use super::{BenchConfig, Game};
use horizon_client::{
    streaming::Streaming,
    vanillagen::{TerrainResources, VanillaTerrain},
    world::World,
};
use serde_json::{Value, json};
use std::{
    hash::{DefaultHasher, Hash, Hasher},
    sync::Arc,
    time::{Duration, Instant},
};

const RADIUS: i32 = 6;

#[path = "pipeline.rs"]
mod pipeline;

#[derive(Clone, Copy, PartialEq)]
enum Pump {
    Tick,
    Server,
    Guarded,
}

pub(super) struct Flight {
    turns: bool,
    drain: bool,
    drain_stats: [u64; 3],
    lead: bool,
    pressure: bool,
    position: (i32, i32),
    direction: (i32, i32),
    z: Vec<i32>,
    padding_ns: Vec<u64>,
    terrain: Option<(Streaming, World)>,
    pipeline: Option<pipeline::Pipeline>,
    period: usize,
    start_delay_ns: Vec<u64>,
    pump: Pump,
    idle: Vec<[u64; 4]>,
    samples: Vec<(i32, u64, bool, usize, usize, usize)>,
}

impl Flight {
    pub(super) fn from_env(game: &Game<'_>, config: &BenchConfig) -> Result<Option<Self>, String> {
        let Some(value) = std::env::var_os("MOB_TICK_BENCH_FLIGHT") else {
            return Ok(None);
        };
        let period = value
            .to_string_lossy()
            .parse::<usize>()
            .map_err(|_| "flight needs ticks per column or 0 for paced control")?;
        let stress = std::env::var("MOB_TICK_BENCH_STRESS");
        let (turns, pressure, lead) = match stress.as_deref() {
            Err(std::env::VarError::NotPresent) => (false, false, false),
            Ok("turns") => (true, false, false),
            Ok("loaded" | "pipeline") => (true, true, false),
            Ok("background") => (true, false, false),
            Ok("ahead") => (true, true, true),
            _ => return Err("unknown flight stress mode".into()),
        };
        if turns && period == 0 {
            return Err("turns require a moving view".into());
        }
        let pump = match std::env::var("MOB_TICK_BENCH_PUMP").as_deref() {
            Err(std::env::VarError::NotPresent) | Ok("tick") => Pump::Tick,
            Ok("server") => Pump::Server,
            Ok("guarded") => Pump::Guarded,
            _ => return Err("unknown flight pump".into()),
        };
        if period == 0 && pump != Pump::Tick {
            return Err("a between-tick pump requires a moving view".into());
        }
        let mut drain = false;
        let mut terrain = if period == 0 {
            None
        } else {
            let generator = VanillaTerrain::new(
                TerrainResources {
                    dir: &config.resources.join("worldgen"),
                    data: Some(&game.pack.data_changes),
                    registry: game.pack.assets.registry,
                    biomes: &game.res.core.biomes,
                    item_data: &game.res.core.item_data,
                },
                config.seed,
            )
            .map_err(|e| format!("flight generator: {e:?}"))?;
            let mut stream = Streaming::new(
                Arc::new(generator),
                game.pack.context.clone(),
                horizon_threads::jobs::pool().threads(),
            );
            if turns {
                let mode =
                    std::env::var("MOB_TICK_BENCH_RETURN").unwrap_or_else(|_| "discard".into());
                let (restore, stable) = match mode.as_str() {
                    "discard" => (false, false),
                    "restore" => (true, false),
                    "rank" => (false, true),
                    "both" | "fringe" | "drain" => (true, true),
                    _ => return Err("unknown return experiment".into()),
                };
                drain = mode == "drain";
                stream.bench_return(restore, stable, drain || mode == "fringe");
            }
            stream.mesh = false;
            stream.center = (0, 0);
            stream.radius = RADIUS;
            let mut world = World::new(game.world.air, config.seed);
            let start = Instant::now();
            loop {
                let _ = stream.update(&mut world);
                if (-RADIUS..=RADIUS).all(|x| {
                    (-RADIUS..=RADIUS).all(|z| {
                        x * x + z * z > RADIUS * RADIUS
                            || world.chunks.get(&(x, z)).is_some_and(|c| c.lit)
                    })
                }) {
                    break;
                }
                if start.elapsed() > Duration::from_secs(60) {
                    return Err("flight initial view did not light in 60s".into());
                }
                std::thread::sleep(Duration::from_millis(2));
            }
            if turns {
                stream.bench_mailbox_times();
            }
            Some((stream, world))
        };
        let pipeline = if matches!(stress.as_deref(), Ok("pipeline" | "background")) {
            Some(pipeline::Pipeline::start(Box::new(
                terrain.take().unwrap(),
            ))?)
        } else {
            None
        };
        let _ = horizon_client::spans::take_raw();
        Ok(Some(Self {
            turns,
            drain,
            drain_stats: [0; 3],
            lead,
            pressure,
            position: (0, 0),
            direction: (1, 0),
            z: Vec::with_capacity(config.ticks),
            padding_ns: Vec::with_capacity(config.ticks),
            terrain,
            pipeline,
            period,
            pump,
            idle: Vec::with_capacity(config.ticks),
            start_delay_ns: Vec::with_capacity(config.ticks),
            samples: Vec::with_capacity(config.ticks),
        }))
    }

    pub(super) fn advance(&mut self, tick: usize, elapsed: Duration) {
        let target = Duration::from_millis(tick as u64 * 50);
        self.start_delay_ns
            .push(elapsed.saturating_sub(target).as_nanos() as u64);
        if self.period == 0 {
            return;
        }
        // The predictor sees only the last displacement, never the next turn.
        if tick > 0 && tick.is_multiple_of(self.period) {
            if self.turns {
                self.direction = [(1, 0), (0, 1), (0, -1)][((tick / self.period - 1) / 32) % 3];
            }
            self.position.0 += self.direction.0;
            self.position.1 += self.direction.1;
        }
        let (x, z) = self.position;
        self.z.push(z);
        let start = Instant::now();
        if let Some(owner) = &self.pipeline {
            let (columns, pending, removed) = owner.request(self.position);
            let lit = |d: i32| {
                columns.contains_key(&(x + d * self.direction.0, z + d * self.direction.1))
            };
            let ahead = (1..=RADIUS).take_while(|&d| lit(d)).count();
            self.samples.push((
                x,
                start.elapsed().as_nanos() as u64,
                lit(0),
                ahead,
                pending,
                removed,
            ));
            return;
        }
        let (stream, world) = self.terrain.as_mut().unwrap();
        if self.lead {
            stream.bench_move_view(self.position);
        } else {
            stream.bench_request(self.position);
        }
        let removed = stream.bench_update(world);
        let ns = start.elapsed().as_nanos() as u64;
        let lit = |d: i32| {
            world
                .chunks
                .get(&(x + d * self.direction.0, z + d * self.direction.1))
                .is_some_and(|c| c.lit)
        };
        let ahead = (1..=RADIUS).take_while(|&d| lit(d)).count();
        self.samples
            .push((x, ns, lit(0), ahead, stream.pending(), removed));
    }

    /// Alternate 256-tick bursts with recovery. Keep the owner occupied
    /// without changing the simulation or advancing the logical clock.
    pub(super) fn load(&mut self, tick: usize, start: Instant) {
        // Include all service time in tick work, before the artificial load.
        if self.drain
            && let Some((stream, world)) = &mut self.terrain
            && stream.has_done()
        {
            let begin = Instant::now();
            let limit = (begin + Duration::from_millis(2)).min(start + Duration::from_millis(49));
            while Instant::now() < limit {
                if !stream.has_done() {
                    if !stream.busy() {
                        break;
                    }
                    stream.wait(
                        limit
                            .saturating_duration_since(Instant::now())
                            .min(Duration::from_micros(150)),
                    );
                    continue;
                }
                let removed = stream.bench_update(world);
                self.samples.last_mut().unwrap().5 += removed;
                self.drain_stats[0] += 1;
            }
            let ns = begin.elapsed().as_nanos() as u64;
            self.drain_stats[1] += ns;
            self.drain_stats[2] = self.drain_stats[2].max(ns);
        }
        if self.pressure && (tick / 256).is_multiple_of(2) {
            let before = Instant::now();
            let until = start + Duration::from_millis(52);
            while Instant::now() < until {
                std::hint::spin_loop();
            }
            self.padding_ns.push(before.elapsed().as_nanos() as u64);
        } else {
            self.padding_ns.push(0);
        }
    }

    /// Mirror Game::pump_chunks for one active view. There are no game hooks,
    /// ticket changes or saves in this world. Only the owner accepts results.
    pub(super) fn pace(&mut self, deadline: Instant) {
        let mut calls = 0;
        let mut wait_ns = 0;
        let mut update_ns = 0;
        let mut spill_ns = 0;
        if self.pump != Pump::Tick
            && let Some((stream, world)) = &mut self.terrain
        {
            let guarded = self.pump == Pump::Guarded;
            let stop = if guarded {
                deadline - Duration::from_millis(1)
            } else {
                deadline
            };
            while stream.busy() || stream.bench_pending_views() {
                let before = Instant::now();
                if before >= stop {
                    break;
                }
                stream.wait((stop - before).min(Duration::from_millis(5)));
                let ready = Instant::now();
                wait_ns += ready.duration_since(before).as_nanos() as u64;
                if guarded && ready >= stop {
                    break;
                }
                let _ = stream.bench_update(world);
                let end = Instant::now();
                calls += 1;
                update_ns += end.duration_since(ready).as_nanos() as u64;
                spill_ns = end.saturating_duration_since(deadline).as_nanos() as u64;
            }
            // Idle spans must not leak into the following tick's phase totals.
            let _ = horizon_client::spans::take_raw();
        }
        self.idle.push([calls, wait_ns, update_ns, spill_ns]);
        if let Some(left) = deadline.checked_duration_since(Instant::now()) {
            std::thread::sleep(left);
        }
    }

    // Outside the timed interval, settle and compare the same destination disk.
    fn destination(&mut self, columns: &mut Vec<Value>) -> Result<Option<String>, String> {
        if !self.turns {
            return Ok(None);
        }
        let (stream, world) = self.terrain.as_mut().unwrap();
        let (x, z) = self.position;
        let start = Instant::now();
        // Drain outside the timed interval. A column lit before its neighbours
        // finish can still change while later columns are being waited on.
        loop {
            let _ = stream.bench_update(world);
            if !stream.busy()
                && !stream.bench_pending_views()
                && !stream.has_done()
                && (-RADIUS..=RADIUS).all(|dx| {
                    (-RADIUS..=RADIUS).all(|dz| {
                        dx * dx + dz * dz > RADIUS * RADIUS
                            || world.chunks.get(&(x + dx, z + dz)).is_some_and(|c| c.lit)
                    })
                })
            {
                break;
            }
            if start.elapsed() > Duration::from_secs(60) {
                return Err(format!("destination ({x}, {z}) did not settle in 60s"));
            }
            stream.wait(Duration::from_millis(2));
        }
        let mut hash = DefaultHasher::new();
        let mut ids = [0; 4096];
        for dx in -RADIUS..=RADIUS {
            for dz in -RADIUS..=RADIUS {
                if dx * dx + dz * dz > RADIUS * RADIUS {
                    continue;
                }
                let key = (x + dx, z + dz);
                let mut blocks = DefaultHasher::new();
                let mut light = DefaultHasher::new();
                key.hash(&mut hash);
                for section in &world.chunks[&key].sections {
                    section.unpack(&mut ids);
                    ids.hash(&mut hash);
                    ids.hash(&mut blocks);
                    for i in 0..4096 {
                        let value = section.light.get(i);
                        value.hash(&mut hash);
                        value.hash(&mut light);
                    }
                }
                columns.push(json!([
                    key.0,
                    key.1,
                    format!("{:016x}", blocks.finish()),
                    format!("{:016x}", light.finish())
                ]));
            }
        }
        Ok(Some(format!("{:016x}", hash.finish())))
    }

    pub(super) fn report(mut self) -> Result<Value, String> {
        let coordinator = if let Some(owner) = self.pipeline.take() {
            let (mut terrain, stats) = owner.finish()?;
            terrain.0.bench_request(self.position);
            self.terrain = Some(*terrain);
            Some(stats)
        } else {
            None
        };
        let mailbox = self
            .terrain
            .as_ref()
            .filter(|_| self.turns)
            .map(|t| t.0.bench_mailbox_times());
        let mut columns = Vec::new();
        let destination = self.destination(&mut columns)?;
        let stats = self.terrain.as_ref().and_then(|t| t.0.bench_return_stats());
        let trace = self
            .terrain
            .as_mut()
            .filter(|_| self.turns)
            .map(|t| t.0.bench_return_trace());
        let pump = match self.pump {
            Pump::Tick => "tick",
            Pump::Server => "server",
            Pump::Guarded => "guarded",
        };
        Ok(json!({"ticks_per_chunk": self.period, "radius": RADIUS,
            "return_stats":stats,"drain_stats":self.drain_stats,"return_trace":trace, "destination_columns": columns, "coordinator": coordinator, "mailbox": mailbox,
            "mailbox_stages": ["proto","decorated","finished","light_view","lit","other"],
            "turns": self.turns, "pressure": self.pressure, "lead": self.lead,
            "z": self.z, "padding_ns": self.padding_ns, "destination": destination,
            "pump": pump, "idle_columns": ["calls", "wait_ns", "update_ns", "spill_ns"],
            "idle": self.idle,
            "columns": ["x", "update_ns", "lit", "lit_ahead", "pending", "evicted"],
            "start_delay_ns": self.start_delay_ns, "samples": self.samples}))
    }
}
