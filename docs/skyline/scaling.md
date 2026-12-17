# Phase 1 · Worker scaling

[Source](../../crates/horizon-core/examples/skyline_scaling.rs) ·
[Raw samples](scaling.json) · [Runtime audit](parallelism.md) ·
[Automated series and comparison](benchmarks.md)

Run from the repository root. No game assets, window, network session or save
directory are needed. Build once, then start the executable three times
sequentially. Use the executable without the suffix on Linux and macOS.

```powershell
cargo build --locked --release -p horizon-core --example skyline_scaling
1..3 | ForEach-Object { & target/release/examples/skyline_scaling.exe }
```

For each workload the rows of `samples_ns` correspond to `lanes` in order.
The host limits the tested powers of two to eight. Each process runs an
untimed serial reference, one warmup per configuration and nine timed rounds
with rotating starting lane counts. Every result is compared with the serial
reference outside the timer. Any difference aborts the run. Timings include
allocation, scoped worker startup, synchronization and output assembly.

## Baseline

Runtime base `923cee8`, Windows x64, Ryzen 7 5700G, 16 logical processors
available, rustc 1.100.1, release profile. Median ± median absolute deviation
in **microseconds per batch**, pooled over 27 samples per cell. All checks passed.

| Workload | 1 lane | 2 lanes | 4 lanes | 8 lanes |
|---|---:|---:|---:|---:|
| Local draws | 1.6 ± 0.2 | 126.7 ± 9.1 | 217.2 ± 10.5 | 453.4 ± 24.7 |
| Ordered shared draws | 2.5 ± 0.1 | 251.2 ± 40.6 | 416.7 ± 29.7 | 681.9 ± 42.8 |
| Noise tiles | 15,996.1 ± 141.6 | 8,542.5 ± 365.5 | 6,289.8 ± 128.9 | 3,535.9 ± 85.1 |

**Turns.** 2,048 interleaved indices, one draw each. In the local case each
index seeds a synthetic independent stream. This omits the game's ID/time mix,
AI, perception, physics and hooks. In the contention control all draws use
one ordered stream. Parallel variants publish turn progress and reconstruct
list order. Both check every output and the final shared RNG state. The tiny
workload exposes dispatch overhead. It cannot isolate thread startup cost
or determine a mob threshold. Use an actual grouped tick trace before changing
the planner. The one-lane timings are particularly sensitive to clock resolution.

**Noise.** Sample a fixed three-active-octave NormalNoise field across 16 × 16
tiles with 5 × 5 × 17 points each, including shared edges and negative coordinates.
All 108,800 float bit patterns match the single-lane run. Eight lanes achieved
a 4.52× speedup over one on this host. This measures a scalar sampling
kernel with static partitions. The live generator also uses other arithmetic
paths, caches, neighboring chunks and a persistent job pool.

## Follow-up with prepared resources

Run in fresh isolated directories following [AGENTS.md](../../AGENTS.md).
Keep captures, snapshots and game data outside the repository. Record the
resource version, revision, flags and hardware. Compare three fresh processes
per lane count, including one. Check output before interpreting throughput.

- [mob_tick_bench](../../crates/horizon-client/examples/mob_tick_bench.rs)
  with seed 1234, 1,500 mobs, 20 warmup ticks, 80 measured ticks and spawning
  off. Keep `HORIZON_PARALLEL_TICK=1` and vary `HORIZON_WORKER_THREADS`.
  Check repeat determinism, entity counts and hashes. The digest sorts kind,
  position rounded to 0.001 blocks and health. It cannot detect all ordering
  or callback errors. Check actual grouping in a separate capture. The fixture
  documents repeat divergence for longer runs.
- [chunkgen_bench](../../crates/horizon-world/examples/chunkgen_bench.rs)
  with `--seed 1234 --size 16 --center 0 0 --threads N --warmup --no-map --json`.
  Compare the two BENCH records separately. Proto generation uses an atomic
  index and 256 chunks. Decoration processes 196 interior centers in nine
  disjoint-region phases. Repeat separately with `--snapshot PATH` and compare
  both terrain and decorated outputs. Investigate representation differences
  against observable reads. A matching snapshot alone cannot prove all gameplay
  properties. This benchmark bypasses the live streamer's scheduling and upload.

The local checkout had no prepared 26.3 resources. Neither full benchmark was
run for this report. Use the live route described in the audit before claiming
an improvement to frame time, chunk throughput or MSPT.
