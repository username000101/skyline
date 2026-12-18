# Factory tick latency and parallel living entity checks

## Reproduction

Windows x64, Ryzen 7 5700G (16 logical CPUs), rustc 1.100.1, release
`mob_tick_bench`, [resource set](collision-d77eaa1.md) and
[factory geometry](factory-125e441.md). No turn profiling, verification
or extra sweep work during timing. This is a synthetic server workload.
It excludes rendering, chunk streaming and third-party mod execution.

```sh
python3 tools/skyline_bench.py run mobs target/skyline/local.json --scene factory --population 6000 --workers 1 4 8 --runs 4 --terrain local
python3 tools/skyline_bench.py run mobs target/skyline/parallel.json --scene factory --population 6000 --workers 1 4 8 --runs 4 --terrain local --bodies parallel
python3 tools/skyline_bench.py compare target/skyline/local.json target/skyline/parallel.json
```

Repeat for 1500. Game uses `--serial-grid` alone (server grid ordering,
snapshot workers still available). Local uses the fused grid and local
terrain invalidation. Serial and parallel add `--bodies serial` or
`--bodies parallel` to local. Serial computes the same batch on one
helper. Compare parallel with local for the net effect and with serial
for the cost of distributing the batch. One worker bypasses both
experiments in all arms. Keep `HORIZON_PARALLEL_TICK=1` for consistent RNG.

For interleaved timing call the runner's `run_once` once per arm and
width per round. Rotate [1, 4, 8] left by the zero-based round number.
For each width visit arm indices [0, 1] in the first series or [0, 1, 3, 2]
in the second, adding round and original width index modulo arm count.
Arm numbering follows game, local, serial, parallel. Each row pools
4 processes × 5 repeats × 80 timed ticks after 20 warmup ticks per repeat,
seed 1234, spawning off. Times are milliseconds, nearest ranks over 1600
ticks. The last column counts ticks strictly above 50 ms. Repeats replay
the same scene and are correlated. Keep all outliers.

## First series · a5c39a1

Executable SHA-256 `1f024d5c94a53a3d4b20dfab854adb15dade32990cfde51e79c6dbae6f8ed38e`.

| Start | Mode | Workers | p50 | p95 | p99 | Max | >50 ms |
|---:|---|---:|---:|---:|---:|---:|---:|
| 1500 | game | 1 | 9.96 | 11.61 | 15.13 | 23.81 | 0 |
| 1500 | game | 4 | 10.03 | 11.40 | 13.34 | 26.67 | 0 |
| 1500 | game | 8 | 10.29 | 15.74 | 17.39 | 22.21 | 0 |
| 1500 | local | 1 | 10.02 | 11.32 | 12.80 | 15.62 | 0 |
| 1500 | local | 4 | 9.85 | 11.28 | 13.24 | 17.74 | 0 |
| 1500 | local | 8 | 9.92 | 12.71 | 15.16 | 19.25 | 0 |
| 6000 | game | 1 | 48.80 | 59.11 | 70.79 | 92.61 | 544 |
| 6000 | game | 4 | 50.21 | 94.28 | 107.12 | 134.91 | 829 |
| 6000 | game | 8 | 48.41 | 56.68 | 68.91 | 73.71 | 510 |
| 6000 | local | 1 | 48.84 | 55.94 | 70.06 | 77.33 | 520 |
| 6000 | local | 4 | 48.27 | 84.13 | 97.83 | 138.08 | 610 |
| 6000 | local | 8 | 46.43 | 70.05 | 79.66 | 95.94 | 337 |

At 6000 the median duration of measured tick 21 across repeats was
68–72 ms in every configuration. The second four-worker round was
unusually slow in both arms. The ordered creature loop occupied roughly
79–92% of the slowest 16 ticks at this population. These observations
motivate moving independent reads out of the loop. The specific cause
of the spike remains open.

## Environment batch · 17d2cfd

Executable SHA-256 `c538d3490def3e251833b6591a618bb9da2d135b9169c48e860885768d9404c5`.
Compare within this series because the build and host conditions changed.

| Start | Mode | Workers | p50 | p95 | p99 | Max | >50 ms |
|---:|---|---:|---:|---:|---:|---:|---:|
| 1500 | game | 1 | 9.01 | 10.50 | 13.93 | 17.55 | 0 |
| 1500 | game | 4 | 9.22 | 12.41 | 15.65 | 20.41 | 0 |
| 1500 | game | 8 | 9.03 | 10.41 | 12.06 | 14.39 | 0 |
| 1500 | local | 1 | 9.01 | 10.39 | 12.27 | 17.02 | 0 |
| 1500 | local | 4 | 9.02 | 11.18 | 13.28 | 18.02 | 0 |
| 1500 | local | 8 | 8.97 | 10.31 | 12.21 | 18.03 | 0 |
| 1500 | serial | 1 | 9.05 | 11.10 | 12.82 | 23.03 | 0 |
| 1500 | serial | 4 | 9.06 | 10.40 | 12.14 | 15.29 | 0 |
| 1500 | serial | 8 | 9.03 | 10.51 | 12.54 | 19.85 | 0 |
| 1500 | parallel | 1 | 9.07 | 10.39 | 11.98 | 13.93 | 0 |
| 1500 | parallel | 4 | 9.15 | 13.19 | 17.73 | 22.75 | 0 |
| 1500 | parallel | 8 | 8.94 | 10.37 | 12.16 | 19.16 | 0 |
| 6000 | game | 1 | 47.52 | 56.58 | 68.19 | 82.81 | 327 |
| 6000 | game | 4 | 47.15 | 55.64 | 69.90 | 94.85 | 275 |
| 6000 | game | 8 | 46.46 | 53.85 | 66.78 | 84.46 | 188 |
| 6000 | local | 1 | 47.53 | 58.68 | 73.84 | 92.71 | 362 |
| 6000 | local | 4 | 44.57 | 53.77 | 64.50 | 70.16 | 110 |
| 6000 | local | 8 | 44.77 | 56.73 | 67.57 | 90.02 | 149 |
| 6000 | serial | 1 | 47.29 | 54.69 | 67.44 | 72.93 | 288 |
| 6000 | serial | 4 | 45.20 | 54.00 | 65.53 | 70.47 | 127 |
| 6000 | serial | 8 | 45.18 | 57.41 | 67.90 | 89.96 | 167 |
| 6000 | parallel | 1 | 47.06 | 53.06 | 67.27 | 92.35 | 242 |
| 6000 | parallel | 4 | 44.67 | 52.16 | 65.81 | 82.87 | 95 |
| 6000 | parallel | 8 | 44.08 | 49.44 | 64.56 | 82.72 | 76 |

At 6000 on eight workers, parallel reduced the median creature loop
from 38.77 to 37.86 ms relative to local, while the median snapshot
grew from 1.11 to 1.41 ms. At four workers the corresponding changes
were 38.37 to 37.87 and 1.40 to 1.92 ms. This leaves little margin.
At eight workers the observed overrun rate fell from 9.31% to 4.75%.
At four workers p99 and maximum increased. With 1500 entities all
ticks fit the budget, but four-worker p99 increased by 4.44 ms.

Keep this opt-in. The spread between identical one-worker controls
also cautions against attributing all tail differences to scheduling.
Profile the ordered work on measured ticks 20 and 21 against adjacent
ticks before moving more stateful work. Tick 21 still took a median
64.84 ms in the dense eight-worker parallel run.

## Outcome checks

Both series produced the same factory checkpoints at the end of each run.

| Requested | Final population | Hash | Cross-chunk stops | Steps |
|---:|---:|---|---:|---:|
| 1500 | 1500 | `ec99fa63c3853404` | 3792 | 48 |
| 6000 | 5979 | `9e6a79be6e74b9f4` | 3660 | 48 |

Each repeat recorded 21840 block writes, 237 assembly crossings, 40 press
stops and 8 releases. The dense run here measures 80 ticks, twice the
length of the previous dense factory experiment.

Separate verification used flat, contacts and factory at 1500, plus
factory at 6000, two repeats each with `MOB_TICK_BENCH_TRACE=1`.
All 16 checkpoints per fixture agreed across one worker, four with the
server grid, eight with `HORIZON_SERIAL_TICK=all`, and four and eight with
both local terrain and environment verification. Live recomputation
matched 3,357,748 accepted fluid probes, including eye immersion. Fire
and clear-eye assertions passed too. These checks cover the sampled
states and fixtures only.
