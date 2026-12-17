# Building the initial collision grid on a helper

**Decision.** Keep the experiment in the mob benchmark. A separate join
cost more than it saved at 1,500 mobs. At 6,000 the preparation stage got
faster, but whole ticks got slower in both four-lane tests. The next
experiment should reuse the snapshot dispatch or reduce the work in the
ordered movement loop before adding another synchronization point.

## Reproduction

Measured clean revision `d77eaa1` on Windows x64, Ryzen 7 5700G, 16 logical
CPUs, rustc 1.100.1. Same release executable in both arms, turn timers off.
Executable SHA-256 `685af6f852b2cc22b81da030af699c8003bcf0679aa2b72d75a37415523b4c2c`.
Resource key `24a434dbdd30e0c604aca5e05ac9b2346258b3726444a9c4249e6e72ff330b6d`.

```sh
python3 tools/skyline_bench.py run mobs target/skyline/serial.json --scene contacts --workers 1 2 4 8 --runs 4 --serial-grid
python3 tools/skyline_bench.py run mobs target/skyline/helper.json --scene contacts --workers 1 2 4 8 --runs 4
python3 tools/skyline_bench.py compare target/skyline/serial.json target/skyline/helper.json
```

Repeat with fresh filenames and `--scene flat`. For the recorded series
we interleaved calls to the runner's `run_once`, rotating workers by one
each round and reversing arm order every two pairs and each round.
Seed 1234, spawning off, 20 warmup ticks, five repeats of 80 per process.
Each cell is the median of 20 repeat means. Preparation measures the
grid, sibling indexes and join. Whole tick includes blocks, items and mobs.

| Scene | Lanes | Serial prep µs | Trial prep µs | Serial tick ms | Trial tick ms |
|---|---:|---:|---:|---:|---:|
| contacts | 1 | 50.7 | 50.2 | 11.075 | 11.139 |
| contacts | 2 | 45.6 | 41.3 | 10.977 | 10.667 |
| contacts | 4 | 43.6 | 61.4 | 10.703 | 11.036 |
| contacts | 8 | 46.4 | 62.0 | 10.754 | 11.151 |
| flat | 1 | 50.0 | 45.3 | 10.881 | 10.510 |
| flat | 2 | 44.0 | 54.5 | 10.647 | 11.619 |
| flat | 4 | 50.8 | 67.7 | 11.288 | 11.768 |
| flat | 8 | 51.2 | 66.2 | 11.447 | 11.719 |

Trial dispatches were 1,600/1,600 per scene at four and eight lanes.
All other rows used the caller. Even identical paths differed by up to
9.1% in whole-tick medians. Preparation slowed in all 16 dispatched
process pairs, stronger evidence than the size of any whole-tick delta.

## Dense check

Use the same isolated environment as `run_once` with the release example
and `--mobs 6000 --warmup 10 --ticks 40 --repeats 3`. Set
`MOB_TICK_BENCH_SERIAL_GRID=1` for serial, unset for trial.
Process order trial/serial/serial/trial, plus a reversed block first
for flat at eight lanes. Medians of six repeat means per arm, twelve
for flat at eight lanes. The shorter runs are a separate workload.

| Scene | Lanes | Serial prep µs | Trial prep µs | Serial tick ms | Trial tick ms |
|---|---:|---:|---:|---:|---:|
| contacts | 4 | 241.0 | 208.0 | 53.267 | 53.973 |
| contacts | 8 | 255.8 | 205.6 | 57.202 | 52.484 |
| flat | 4 | 239.3 | 212.2 | 50.359 | 51.267 |
| flat | 8 | 234.5 | 203.4 | 50.863 | 50.424 |

## Observable checks

Separate 1,500-mob traces sampled every ten ticks for two repeats.
All 16 checkpoints per scene agreed across one lane, four lanes with
and without the helper, and eight lanes with and without
`HORIZON_SERIAL_TICK=all`. Parallel tick mode remained enabled for RNG.

| Scene | Initial | Final | Digest | Cross-chunk stops | First-tick steps |
|---|---:|---:|---|---:|---:|
| flat | 1500 | 1495 | `c86906415f925c1f` | — | — |
| contacts | 1500 | 1500 | `bbf60ccb1bf8fa05` | 3792 | 48 |
| flat | 6000 | 6000 | `de176681e34dad83` | — | — |
| contacts | 6000 | 6000 | `a9a0b7e6e58c8cad` | 1911 | 48 |

The digest covers selected state including rounded positions. This checks
agreement between schedules on these fixtures. Full vanilla parity,
mod callbacks and frame pacing need independent tests.
