//! Asset-free component probes. No AI, chunk decoration, or game loop.
//! cargo run --locked --release -p horizon-core --example skyline_scaling
use horizon_core::{
    noise::{Noise, NormalNoise},
    random::{LegacyRandom, OrderedDraws, RandomSource, XoroshiroRandom},
};
use serde_json::json;
use std::{thread, time::Instant};

const TURNS: usize = 2048;
const SEED: i64 = 1234;
const SAMPLES: usize = 9;

// Interleaved groups. A draw on every turn is a contention control, not a
// prediction of how often real mobs use the level stream.
fn turns(lanes: usize, shared: bool) -> (Vec<i32>, u64) {
    let mut random = LegacyRandom::new(SEED);
    if lanes == 1 {
        let out = (0..TURNS)
            .map(|i| {
                if shared {
                    random.next_int()
                } else {
                    LegacyRandom::new(i as i64).next_int()
                }
            })
            .collect();
        return (out, random.state());
    }
    let draws = OrderedDraws::new(&random, lanes);
    let mut rows = vec![vec![0; TURNS / lanes]; lanes];
    thread::scope(|scope| {
        // Keep guards for unstarted lanes so a spawn failure unblocks peers.
        let mut jobs: Vec<_> = rows
            .iter_mut()
            .enumerate()
            .map(|(lane, row)| {
                let mut rng = draws.lane(lane);
                let guard = rng.lane_done();
                move || {
                    let _guard = guard;
                    for (offset, value) in row.iter_mut().enumerate() {
                        let i = offset * lanes + lane;
                        rng.begin_item(i);
                        *value = if shared {
                            rng.next_int()
                        } else {
                            LegacyRandom::new(i as i64).next_int()
                        };
                        rng.end_item();
                    }
                    rng.finish_lane();
                }
            })
            .collect();
        let first = jobs.remove(0);
        for job in jobs {
            scope.spawn(job);
        }
        first();
    });
    let out = (0..TURNS).map(|i| rows[i % lanes][i / lanes]).collect();
    (out, draws.finish().state())
}

// A 16 by 16 region straddling zero. Compare every sample, including borders.
fn noise_tiles(noise: &dyn Noise, lanes: usize) -> Vec<u32> {
    const POINTS: usize = 5 * 5 * 17;
    let mut samples = vec![0; 256 * POINTS];
    thread::scope(|scope| {
        let mut jobs = samples
            .chunks_exact_mut(256 * POINTS / lanes)
            .enumerate()
            .map(|(lane, slice)| {
                move || {
                    for (index, tile) in slice.as_chunks_mut::<POINTS>().0.iter_mut().enumerate() {
                        let pos = lane * (256 / lanes) + index;
                        let x = (pos % 16) as i32 * 16 - 128;
                        let z = (pos / 16) as i32 * 16 - 128;
                        for (i, sample) in tile.iter_mut().enumerate() {
                            *sample = noise
                                .get3(
                                    f64::from(x + (i % 5) as i32 * 4),
                                    (i / 25) as f64 * 8.0 - 64.0,
                                    f64::from(z + (i / 5 % 5) as i32 * 4),
                                )
                                .to_bits();
                        }
                    }
                }
            });
        let mut first = jobs.next().unwrap();
        for job in jobs {
            scope.spawn(job);
        }
        first();
    });
    samples
}

fn measure<T: PartialEq>(
    name: &str,
    lanes: &[usize],
    run: impl Fn(usize) -> T,
) -> serde_json::Value {
    let serial = run(1);
    let mut samples = vec![Vec::new(); lanes.len()];
    for round in 0..=SAMPLES {
        for offset in 0..lanes.len() {
            let i = (round + offset) % lanes.len();
            let start = Instant::now();
            let result = run(lanes[i]);
            let ns = start.elapsed().as_nanos();
            assert!(result == serial, "{name} diverged on {} lanes", lanes[i]);
            if round > 0 {
                samples[i].push(ns);
            }
        }
    }
    json!({"workload": name, "samples_ns": samples})
}

fn main() {
    let available = thread::available_parallelism().map_or(1, usize::from);
    let lanes: Vec<_> = [1, 2, 4, 8]
        .into_iter()
        .filter(|&n| n <= available)
        .collect();
    let noise = NormalNoise::create_parity(-3, &[1.0, 1.0, 1.0, 0.0])
        .unwrap()
        .create(&mut XoroshiroRandom::new(SEED))
        .unwrap();
    let results = [
        measure("local_turns", &lanes, |n| turns(n, false)),
        measure("ordered_turns", &lanes, |n| turns(n, true)),
        measure("noise_tiles", &lanes, |n| noise_tiles(&noise, n)),
    ];
    println!(
        "{}",
        json!({"lanes": lanes, "available": available, "results": results})
    );
}
