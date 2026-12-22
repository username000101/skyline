# Skyline 26.3 and 26.4.1 release measurements

On this Ryzen 7 5700G, eight workers gave the lowest mean factory tick
time in both versions. The 26.4.1 candidate took 1.73% less time per tick
and 1.11% less time per world generation batch at eight workers.
These are small observed differences. The versions finish with different
entity populations and generate different snapshot hashes. Treat the results
as a comparison of the two releases on the same scenario. They cannot isolate
the cost of an individual code change.

## Factory with opposing traffic

Times are milliseconds. Each row pools two fresh processes of 3,000 measured
ticks each. Percentiles use nearest ranks. The last column counts individual
ticks over 50 ms out of 6,000. The ordered control forces serial ticks, grid
and final pushes. The numbered rows use the adaptive scheduler.

| Version | Mode | Run means | Mean | p50 | p95 | p99 | Max | Over |
|---|---|---|---:|---:|---:|---:|---:|---:|
| 26.3 | Ordered | 39.51 / 40.48 | 39.99 | 36.80 | 57.44 | 73.86 | 116.71 | 869 |
| 26.4.1 | Ordered | 34.97 / 39.68 | 37.32 | 33.91 | 56.14 | 62.96 | 112.51 | 835 |
| 26.3 | 1 | 38.41 / 39.29 | 38.85 | 36.05 | 58.34 | 63.62 | 100.58 | 798 |
| 26.4.1 | 1 | 35.90 / 39.01 | 37.45 | 34.29 | 55.58 | 61.39 | 85.75 | 750 |
| 26.3 | 4 | 38.28 / 41.14 | 39.71 | 36.57 | 62.25 | 75.13 | 90.61 | 895 |
| 26.4.1 | 4 | 34.67 / 36.73 | 35.70 | 33.57 | 51.62 | 60.12 | 72.73 | 378 |
| 26.3 | 8 | 35.20 / 35.88 | 35.54 | 33.38 | 49.53 | 54.52 | 67.22 | 275 |
| 26.4.1 | 8 | 34.90 / 34.96 | 34.93 | 32.79 | 49.16 | 54.33 | 64.04 | 238 |

Within 26.4.1, eight workers reduced mean tick time by 6.41% from ordered
and cut the over-budget count from 835 to 238. The large difference between
the two ordered runs limits confidence in the exact percentage. The largest
cross-version difference was at four workers, with 10.11% lower mean time.

### Eight-worker windows

The 157–230 window is part of 1–355. Tick numbers start at one after warmup.

| Ticks | 26.3 mean | 26.4.1 mean | 26.3 p99 | 26.4.1 p99 | Over in 26.3 | Over in 26.4.1 |
|---|---:|---:|---:|---:|---:|---:|
| 1–355 | 48.73 | 47.66 | 59.84 | 58.93 | 245 | 194 |
| 157–230 | 48.93 | 47.68 | 59.18 | 57.94 | 52 | 40 |
| 356–3000 | 33.77 | 33.22 | 48.34 | 49.55 | 30 | 44 |

The early window accounts for 194 of 238 overruns in 26.4.1. Later ticks
have a slightly worse p99 and 14 extra overruns across 5,290 samples.
A follow-up should check that tail across more paired runs before changing
scheduler thresholds. Neither version consistently stays within 50 ms.

Within each version, all eight runs agreed on the final hash, entity count,
contact counters and factory counters. Each run recorded 77,163 crossings,
38,736 meetings and 453 blocked convoy moves. The final states were
`7bbb9c10e2bf1a30` with 3,988 entities for 26.3 and `19e352dfde27946f`
with 3,903 for 26.4.1. Timing runs disabled per-tick audit hashing.

## Chunk generation

Each cell gives the median milliseconds from ten fresh runs. Total is the
median of the paired phase sums. The last column counts faster total times
for 26.4.1 among the ten version pairs.

| Workers | Terrain 26.3 | Terrain 26.4.1 | Decoration 26.3 | Decoration 26.4.1 | Total 26.3 | Total 26.4.1 | Wins |
|---|---:|---:|---:|---:|---:|---:|---:|
| 1 | 878.57 | 875.82 | 156.56 | 152.69 | 1036.33 | 1036.37 | 3 |
| 4 | 373.72 | 367.65 | 58.71 | 56.91 | 432.61 | 425.40 | 5 |
| 8 | 215.37 | 212.21 | 40.40 | 39.98 | 255.56 | 252.72 | 9 |

The eight-worker batch was 4.10 times as fast as one worker in 26.4.1.
At four workers the paired runs split evenly. Terrain and decorated
snapshots matched across worker counts within each version. The harness
measures CPU generation and decoration in isolation. Frame pacing, rendering,
network, storage and a real Create installation are outside these tests.

## Reproduction

Use clean worktrees at `4b107e5` (26.3) and `b1c0943` (26.4.1), each
with its own prepared resources. Windows 11, 8 cores / 16 threads,
rustc 1.100.1, Cargo release profile, incremental compilation off.
Build separately in each worktree before timing.

```sh
cargo build --locked --release -p horizon-client --example mob_tick_bench --features mob-tick-bench -j 4
cargo build --locked --release -p horizon-world --example chunkgen_bench -j 4
```

Use `tools/skyline_bench.py`'s isolated `run_once` with the corresponding
executable and resources. Alternate 26.3 then 26.4.1 per worker count.
Reverse both the version order and the worker order on even rounds.

* Mobs, two rounds in ordered / 1 / 4 / 8 order. Use seed 1234, factory,
  convoy, 6,000 mobs, spawning off, 20 warmup ticks, 3,000 ticks,
  one repeat per process, indexed hits on. Ordered uses one worker with
  `ordered=True, serial_grid=True, serial_pushes=True`. Otherwise use
  `scheduler="adaptive"`. Validate each version with `skyline_soak.check`.
* Chunks, ten rounds in 1 / 4 / 8 order. Run each once first with
  `snapshot=True` and compare the two digests across workers. Time with
  snapshots off, seed 1234, center (0, 0), size 16, warmup on, 256 terrain
  columns and 196 interior decoration centers.
