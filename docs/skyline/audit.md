# Phase 0 · Initial audit

Base revision `dcb5252` on Windows x64. No runtime changes in this baseline.
The [plan](README.md) distinguishes design goals from inherited behavior.
See the [follow-up audit](parallelism.md) for scheduling limits and RNG modes,
and [Phase 1 results](scaling.md) for the first multi-worker comparison.

## What exists

| Path | Finding | Measurement needed |
|---|---|---|
| [Integrated server](../../crates/horizon-client/src/game/world/integrated.rs) and [tick dispatch](../../crates/horizon-client/src/game.rs) | Single player already uses a server thread and an in-memory client. | Separate time spent waiting for world updates from CPU and GPU frame time. |
| [Background jobs](../../crates/horizon-threads/src/jobs.rs) | Sources rank generation, lighting, meshing, encoding and far terrain by class and key. | Queue age, saturation and discarded work while flying and turning back. |
| [Parallel phases](../../crates/horizon-client/src/parallel.rs) | Tick helpers can also serve frame work. Forcing a tick mode can change frame sharing. | Control frame sharing during A/B tests. Measure normal auto mode separately. |
| [Creature loop](../../crates/horizon-client/src/game/mobs/creatures/borrowed_tick.rs) | The default build visits mobs in order. The island planner is retained source behind a disabled feature. | Measure spatial query cost and independent preparation before attempting concurrent turns. |
| [Dropped items](../../crates/horizon-client/src/game/entities/ahead.rs) | Item movement can be computed early. Native mods or listening hooks can force ordered movement. | Compare no mod, inert mod and observing hook. Check trajectories, merges and hook order before narrowing any fallback. |
| [Frame assembly](../../crates/horizon-client/src/game.rs) and [benchmark](../../crates/horizon-client/src/benchmark.rs) | Meshed sections already wait for an upload budget. Frame reporting includes 1% and 0.1% lows. | Correlate queue depth, uploaded bytes and time to visibility with long frames. |

Retain the two existing scheduling paths for now. There is no measurement yet
showing that merging them or adding another executor would help.

## Scheduled tick queue baseline

AMD Ryzen 7 5700G, 16 logical processors reported, rustc 1.100.1, release profile.
One process, nine samples per metric after the built-in warmup. [Raw output](level-ticks-dcb5252.json).

```sh
cargo run --locked --release -p horizon-core --example level_ticks_bench -- --json --repeats 9
```

The [fixture](../../crates/horizon-core/examples/level_ticks_bench.rs) uses 10,000
loaded synthetic chunks. It checks due counts and collection order. Seeding is
outside the timers. Full dispatch only increments a counter. These are separate
timed runs, not additive stages. MAD is median absolute deviation.

| Due events per step | Collection median | Full median | Full MAD |
|---:|---:|---:|---:|
| 0 | 4.00 ns | 4.85 ns | 0.006 ns |
| 10,000 | 2.222 ms | 2.394 ms | 0.049 ms |
| 500,000 | 118.816 ms | 127.027 ms | 7.521 ms |

The dense case deliberately allows 500,001 events. Collection alone exceeds
50 ms in this stress case. It does not establish a typical server tick cost,
an FPS bottleneck or a parallel speedup. Profile [collection](../../crates/horizon-core/src/ticks/mod.rs)
at representative densities before changing its ordering or data structures.

## Next experiments

1. Establish an isolated server replay with a fixed seed, route and spawn sequence.
   Compare stationary crowds with entities crossing boundaries at equal counts.
   Include a busy farm and a moving assembly surrogate. Record tick percentiles,
   missed 50 ms deadlines, ownership, inventory changes and event order.
2. Compare separate processes with `HORIZON_PARALLEL_TICK=0`, `1` and `auto`.
   Use `verify` for supported correctness checks outside timed runs.
   For a same-RNG serial reference, keep parallel mode on and cap workers at
   one. Off versus on can change the random stream. Pin `HORIZON_SERIAL_FRAME=1`
   for controlled client comparisons. Sweep
   `HORIZON_WORKER_THREADS` and `HORIZON_JOB_THREADS` independently from one
   up to available capacity. Record actual lanes and repeat with defaults.
3. Replay cold exploration and warm traversal separately at fixed resolution,
   distances, backend and quality. Include an idle control. Compare at least
   three independent runs per configuration. Report median and dispersion,
   frame and tick p50/p95/p99/p99.9, FPS lows, frames over 16/33/50/100 ms,
   input latency, chunks/s, peak RAM/VRAM, allocation and wait time. Retain
   sample counts. Investigate noise before attributing changes to a patch.
4. Trace storage and network extension points before proposing Bridge API changes.
   Review [upstream licensing](../../LICENSE), [prior MIT terms](../../LICENSES/MIT.txt)
   and [third-party notices](../../THIRD_PARTY_NOTICES.md) before distribution.
   Retain attribution. No release or licensing review has been completed.

Full gameplay runs require prepared local resources and the isolation settings
in [AGENTS.md](../../AGENTS.md). Historical [server results](../performance/server-benchmarks.md)
use a different revision and workload. Keep them separate from this baseline.
