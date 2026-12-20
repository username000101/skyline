# Long mob runs and adaptive terrain

## Repeat divergence

The original fixture reset the world RNG but left newly allocated random
sources dependent on the clock and a continuing seed sequence. On the
6000-mob factory, removing clock input alone yielded the same two different
final hashes across three launches. With the audit in `411253c`, the first
different slot was a zombie villager (ID 1000001) on tick 101. This locates
the first observed difference, without identifying every upstream draw.

To reproduce the control on that revision, use the isolated release
example with the parameters below, 150 measured ticks, static scheduling,
indexed hits, `HORIZON_TEST_SEEDS=1` and `MOB_TICK_BENCH_AUDIT=legacy`.
Exit 2 and final hashes `d3afd17da26e1bde` and `4e0f359530e23c2c` are expected.
Normal runs now scope seed allocation around initialization and restart it
before each measured reset, independently of warmup. Game RNG is unchanged.

The 300-tick checks covered factory (6000), contacts (3000) and flat
(4096). Ordered and verifying runs matched across processes and repeats.
The ordered trajectory hash includes slot order, ID, kind, position and
velocity bits, health bits and ground status. It cannot certify hidden
AI state, all world state or equivalence to vanilla.

## Geometry decision

Forcing local masks on every fused snapshot gave mixed results. In
`a81f053` eligible dimensions start with terrain off. After a plan trial
the scheduler waits 24 ticks and tests terrain on a non-ordered plan
if six of the last 24 passes cost at least 25 ms or terrain is already on.
Ten alternating pairs hold AI jobs fixed. Switching requires six pairs
with over 3% lower cost per mob. Losing the shared grid or returning to
ordered execution drops the optimization. Unsupported sweeps, missing
columns, changed sections, entity contacts, borders and hooks retain
the live resolver. Entity sweep planning remains benchmark-only.

## Reproduction

Windows x64, Ryzen 7 5700G, 16 logical CPUs, Rust 1.100.1, release,
[prepared resources](collision-d77eaa1.md). Run the [soak commands](benchmarks.md#long-mob-runs).
The ordered control uses the eight-worker configuration with serial ticks,
server grid and indexed hits. Each row pools two 3000-tick repeats in
one process. Times are milliseconds, nearest ranks on individual ticks.
Hashing and verification runs are excluded.

* `5e92fa1` used only 8 workers. SHA-256
  `21a6fcc1fb20b362446aa12222e4c53e707ccafced9fd3bbbcb9cd78f7897f1e`.
  For forced local use the same adaptive invocation with
  `MOB_TICK_BENCH_TERRAIN=local` in the isolated child environment.
  Use `local-verify` with scheduler verification for the audit.
* `a81f053` used 8 then 4 workers. SHA-256
  `d9b2e6734493fdf24d55bf9d3b32210c78b237deb79e78448f1d7b1ef564d29a`.
  Repeat the ordered invocation last to check drift.

| Revision and mode | Mean | p50 | p95 | p99 | Max | >50 ms |
|---|---:|---:|---:|---:|---:|---:|
| 5e92fa1 ordered | 35.40 | 32.93 | 50.67 | 58.58 | 94.80 | 364 |
| 5e92fa1 adaptive 8 | 35.06 | 32.93 | 48.26 | 52.93 | 62.42 | 152 |
| 5e92fa1 adaptive 8 forced local | 35.30 | 33.01 | 49.30 | 58.79 | 125.21 | 271 |
| a81f053 ordered first | 42.81 | 37.74 | 60.08 | 87.19 | 108.75 | 1211 |
| a81f053 adaptive 8 | 38.98 | 36.42 | 54.05 | 59.09 | 96.88 | 761 |
| a81f053 adaptive 4 | 39.26 | 36.46 | 55.92 | 62.39 | 96.71 | 815 |
| a81f053 ordered last | 40.06 | 37.04 | 58.50 | 63.81 | 85.87 | 843 |

Both adaptive widths beat both same-build controls on mean and p99.
The final control had a better maximum. Control drift prevents attributing
the difference across revisions to terrain alone. The fixture falls to
3967 entities and omits rendering, streaming and real Create hooks.
Even the best new row exceeded 50 ms on 761 ticks.

All audited trajectories matched across these builds. Forced local verified
3534436 accepted moves. Adaptive verification checked 277921 moves at eight
workers and 234638 at four. Timed runs took different schedules. Every run
ended at `5bd0c10c5b74c86f` with 26064 cross-chunk stops, 48 steps, 8997
assembly crossings, 825424 block writes, 40 press stops and 8 releases.
