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
    sync::Arc,
    time::{Duration, Instant},
};

const RADIUS: i32 = 6;

pub(super) struct Flight {
    terrain: Option<(Streaming, World)>,
    period: usize,
    start_delay_ns: Vec<u64>,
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
        let terrain = if period == 0 {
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
            Some((stream, world))
        };
        let _ = horizon_client::spans::take_raw();
        Ok(Some(Self {
            terrain,
            period,
            start_delay_ns: Vec::with_capacity(config.ticks),
            samples: Vec::with_capacity(config.ticks),
        }))
    }

    pub(super) fn advance(&mut self, tick: usize, elapsed: Duration) {
        let target = Duration::from_millis(tick as u64 * 50);
        self.start_delay_ns
            .push(elapsed.saturating_sub(target).as_nanos() as u64);
        let Some((stream, world)) = &mut self.terrain else {
            return;
        };
        let x = (tick / self.period) as i32;
        let start = Instant::now();
        stream.center = (x, 0);
        let (_, evicted) = stream.update(world);
        let removed = evicted.len();
        drop(evicted);
        let ns = start.elapsed().as_nanos() as u64;
        let lit = |x| world.chunks.get(&(x, 0)).is_some_and(|c| c.lit);
        let ahead = (1..=RADIUS).take_while(|dx| lit(x + dx)).count();
        self.samples
            .push((x, ns, lit(x), ahead, stream.pending(), removed));
    }

    pub(super) fn report(self) -> Value {
        json!({"ticks_per_chunk": self.period, "radius": RADIUS,
            "columns": ["x", "update_ns", "lit", "lit_ahead", "pending", "evicted"],
            "start_delay_ns": self.start_delay_ns, "samples": self.samples})
    }
}
