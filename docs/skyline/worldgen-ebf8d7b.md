# World generation and view expansion on 26.4.1

Ryzen 7 5700G, 16 logical CPUs, 16 GiB RAM, macOS x86_64, Rust 1.100.1.
Use prepared 26.4.1 resources. Keep raw reports in ignored target/skyline.

## Generator

Run on e0e5d45bc5 and ebf8d7bb90 with a different output name per revision.

```sh
python3 tools/skyline_bench.py run chunks target/skyline/worldgen-ebf8d7b.json --workers 1 4 8 --runs 5
```

Seed 1234, centre (0,0), separate warmup, five runs per worker count.
Median elapsed milliseconds for 256 terrain columns and 196 interior
decoration centres. No light, mesh construction or GPU upload. The second
revision adds timers. Differences between runs do not establish a speedup.

| Revision | Stage | 1 worker | 4 workers | 8 workers |
|---|---|---:|---:|---:|
| e0e5d45 | Terrain | 885.00 | 293.51 | 211.99 |
| e0e5d45 | Decoration | 154.08 | 46.35 | 34.57 |
| ebf8d7b | Terrain | 865.79 | 271.54 | 196.76 |
| ebf8d7b | Decoration | 144.95 | 43.57 | 33.21 |

All worker counts on both revisions produced the same snapshots.
This checks replay for this region only.

- Terrain `956c1d4b96c48a0b5a1cda7635b196c9616b8fc32f696a9252363ca2f13ee5a1`
- Decorated `89e71ceda30076a826b581f5ad8a7f524980ce574898351418d1db4c92be2ee5`

Median of summed worker intervals divided by 256, in ms per terrain column
on ebf8d7b. Intervals include waits and overlap across workers. Indented
components are included in their parent. Medians are taken independently.

| Stage | 1 | 4 | 8 |
|---|---:|---:|---:|
| Noise | 1.483 | 1.527 | 2.069 |
| ↳ Density sampling | 0.954 | 0.986 | 1.297 |
| ↳ Aquifer setup | 0.058 | 0.058 | 0.078 |
| ↳ Remaining fill including material selection | 0.471 | 0.485 | 0.694 |
| Structures | 0.413 | 1.200 | 1.923 |
| ↳ Lookup | 0.409 | 1.193 | 1.917 |
| ↳ Deferred references within lookup | 0 | 0.849 | 1.649 |
| Surface | 0.851 | 0.891 | 1.276 |
| Carvers | 0.432 | 0.417 | 0.551 |
| Carving mask | 0.258 | 0.244 | 0.306 |
| Biomes | 0.140 | 0.148 | 0.205 |
| Heightmaps | 0.049 | 0.050 | 0.067 |

### First generator experiment

On one worker, start with density sampling and surface rules. On eight,
terrain throughput scales 4.4× and the deferred pass accounts for 86% of
the structure interval. In [references](../../crates/horizon-world/src/worldgen/generator_structures.rs),
overlapping 17×17 windows can encounter the same busy structure starts.
The second pass preserves reference order. After 32 contention events
the worker can build neighbouring starts while it waits, up to 256 per
wait. The timer includes that work, lookup, waiting and assembly.

Separate helper builds and actual blocking first. Count speculative
starts reused by the measured region. Compare a bounded helper budget
against the existing policy on the same batch, keeping reference order.
Reject any snapshot mismatch, then compare total batch time across worker
counts and repeat client flights before changing defaults.

## Client

[Normal streaming](../../crates/horizon-client/src/game/world/integrated.rs)
follows render distance even with distant terrain enabled. The ideal
radius-128 disk has 51,433 columns before margins. The
[LOD scheduler](../../crates/horizon-client-render/src/lod.rs) can use
observed summaries and sampled grids outside the normal view and limits
background work while near terrain loads. These tiles do not participate
in normal simulation. When requested, uncached detail can still be costly.
A complete [decorated batch](../../crates/horizon-client/src/vanillagen/lod.rs)
builds 12×12 protos and decorates 10×10 centres for an 8×8 interior.
Only requested refinement takes this path. Tile count alone cannot measure
the number of such batches.

### Flight protocol

Runner f9a79d5230, existing release client from the 0544ae488b play
checkpoint, without the new generator timers. The report records the runner
revision separately from the executable hash. AMD Radeon RX 6800, Metal,
1280×720 offscreen, Immediate, VSync off, seven workers, parallel ticks
forced, simulation distance 12. GPU timing was unavailable.

```sh
python3 tools/skyline_view.py target/skyline/view-f9a79d5-off --distances 16 32 64 128
python3 tools/skyline_view.py target/skyline/view-f9a79d5-full --distances 128 64 32 16 --lod 2048
```

Each case starts a fresh isolated creative world on seed 1234. Wait for
visible sections and settle at distance 10 with LOD off. Expand the view
and immediately fly from (-960,150,-176) to (-960,150,336) at 32 blocks/s,
pitch 30°, then reverse for another 16 s. One run per setting. This tests
view expansion during movement. The return shares terrain but can overlap
ongoing loading. Repeat before treating differences as stable.

Frame times in ms, nearest rank, with counts above 50 ms. Chunks, loading
flag, active far tiles and process RSS in GiB are endpoint samples.
Ready means the client cleared terrain_loading. It says nothing about
completion of the far view. RSS excludes separate GPU memory.

| LOD | Radius | Leg | p50 | p95 | p99 | Max | >50 | Chunks | Near | Tiles | GiB |
|---:|---:|---|---:|---:|---:|---:|---:|---:|---|---:|---:|
| 0 | 16 | Out | 0.86 | 2.14 | 2.96 | 6.51 | 0 | 1057 | ready | 0 | 1.11 |
| 0 | 16 | Back | 0.68 | 1.35 | 2.09 | 4.6 | 0 | 1057 | ready | 0 | 1.13 |
| 0 | 32 | Out | 2.48 | 5.35 | 6.71 | 16.16 | 0 | 3725 | ready | 0 | 1.3 |
| 0 | 32 | Back | 1.81 | 5.15 | 7.06 | 21.44 | 0 | 3720 | ready | 0 | 1.37 |
| 0 | 64 | Out | 3.58 | 6.25 | 7.71 | 16.25 | 0 | 5976 | loading | 0 | 1.46 |
| 0 | 64 | Back | 9.08 | 16.38 | 19.29 | 28.96 | 0 | 11956 | loading | 0 | 1.92 |
| 0 | 128 | Out | 3.94 | 6.59 | 8.15 | 18.33 | 0 | 5671 | loading | 0 | 1.46 |
| 0 | 128 | Back | 8.85 | 15.89 | 20.11 | 39.1 | 0 | 11410 | loading | 0 | 1.92 |
| 2048 | 16 | Out | 4.2 | 12.53 | 31.37 | 116.14 | 12 | 1057 | ready | 2949 | 1.73 |
| 2048 | 16 | Back | 7.45 | 20.62 | 36.5 | 109.96 | 8 | 1057 | ready | 5903 | 2.1 |
| 2048 | 32 | Out | 4.45 | 19.67 | 47.48 | 112.21 | 24 | 3279 | loading | 2180 | 1.84 |
| 2048 | 32 | Back | 9.78 | 30.48 | 53.57 | 110.09 | 14 | 3725 | ready | 4578 | 2.28 |
| 2048 | 64 | Out | 5.03 | 15.04 | 35.1 | 128.08 | 12 | 4140 | loading | 5184 | 1.71 |
| 2048 | 64 | Back | 14.35 | 54.54 | 81.54 | 113.66 | 46 | 7319 | loading | 6942 | 2.39 |
| 2048 | 128 | Out | 5.64 | 31.0 | 62.26 | 136.09 | 38 | 3838 | loading | 4643 | 1.89 |
| 2048 | 128 | Back | 12.27 | 55.13 | 103.14 | 162.41 | 49 | 7192 | loading | 7056 | 2.6 |

The [flight controller](../../crates/horizon-client/src/game/runtime/control.rs)
samples a smoothed tick duration once per frame. Mean and maximum below
describe those samples. Individual server tick percentiles require a
separate trace. Mesh counts are differences in meshed_sections. Uploads
are the queue depth at arrival. Neither counter gives elapsed job time.

| LOD | Radius | Leg | Tick mean ms | Tick max ms | Meshed | Pending uploads | Drawn sections |
|---:|---:|---|---:|---:|---:|---:|---:|
| 0 | 16 | Out | 9.3 | 19.7 | 46131 | 0 | 636 |
| 0 | 16 | Back | 8.2 | 9.6 | 19047 | 0 | 41 |
| 0 | 32 | Out | 13.9 | 20.3 | 106926 | 0 | 2179 |
| 0 | 32 | Back | 11.9 | 25.4 | 52718 | 0 | 2617 |
| 0 | 64 | Out | 16.3 | 22.3 | 138876 | 0 | 3451 |
| 0 | 64 | Back | 23.5 | 33.1 | 165168 | 0 | 7516 |
| 0 | 128 | Out | 19.1 | 30.6 | 131334 | 0 | 3605 |
| 0 | 128 | Back | 27.1 | 44.1 | 140780 | 0 | 6608 |
| 2048 | 16 | Out | 12.7 | 19.5 | 43923 | 0 | 1643 |
| 2048 | 16 | Back | 13.4 | 38.5 | 29194 | 0 | 2803 |
| 2048 | 32 | Out | 19.4 | 42.7 | 84224 | 0 | 2803 |
| 2048 | 32 | Back | 30.9 | 52.2 | 45488 | 0 | 3473 |
| 2048 | 64 | Out | 19.2 | 40.4 | 94392 | 0 | 4094 |
| 2048 | 64 | Back | 43.2 | 87.5 | 80070 | 0 | 5699 |
| 2048 | 128 | Out | 26.3 | 57.0 | 87164 | 0 | 4301 |
| 2048 | 128 | Back | 41.9 | 71.1 | 84464 | 205 | 6331 |

### First client experiment

At radius 128, the return ended with 7,192 chunks with full LOD versus
11,410 without. Both were still loading. Return frame p99 reached 103.14 ms
versus 20.11 ms. In the slowest 1% of **CPU** frames selected by
[FrameStats](../../crates/horizon-client/src/control.rs), update averaged
88.3 ms and render 18.2 ms with LOD. At radius 64 the corresponding
averages were 48.5 and 19.4 ms. Render took longer than update in that
subset on the 16 and 32 returns. CPU selection differs from the frame
time percentiles above.

Prioritize profiling update at 128 with full and reduced detail, including
the cost of applying completed far work while near chunks stream.
Test a per-frame processing budget only if the trace identifies a backlog.
Check time to terrain readiness alongside frame tails so delaying visible
work cannot masquerade as an improvement. These runs cannot attribute a
stall to a particular generator stage or compare Skyline with Horizon.

- Client SHA-256 `a27c954e09532c1d5e95b7c3c2e487cc06b13d26d135bdf583408b0fe86fb3d5`
- Resource key `a3dcda28f3c3e4335e20cc5a639f7229f3026978c378f9395a5264e18d1f9a0d`

### Capturing the return

Run the same route with the integrated profiler enabled. The timeline
adds overhead. Compare captures with captures and keep unprofiled frame
measurements separate. The summary groups main-thread intervals by start
time, between the out and back marks and from back to capture stop. This
includes the endpoint status requests. Calls can nest and multiple calls
can belong to one frame.

```sh
python3 tools/skyline_view.py target/skyline/trace-full --distances 128 --lod 2048 --profile
python3 tools/skyline_view.py target/skyline/trace-reduced --distances 128 --lod 2048 --detail reduced --profile
cargo run --offline --locked -p horizon-perf-format --example view_trace -- target/skyline/trace-full/0-128.hzperf
```

Same release executable as above. One return per mode. Total main-thread
milliseconds over the return, with the largest single plan rebuild at right.

| Detail | update_world | lod_update | ↳ lod_plan | ↳ lod_wanted | ↳ lod_results | lod_upload | streaming | upload_queue | Max plan |
|---|---:|---:|---:|---:|---:|---:|---:|---:|---:|
| Full | 4710 | 2837 | 1259 | 648 | 110 | 722 | 157 | 464 | 97.74 |
| Reduced | 4672 | 2867 | 1234 | 673 | 194 | 677 | 143 | 446 | 65.56 |

Each return rebuilt the plan 32 times. 23 full and 25 reduced rebuilds
exceeded 30 ms. The full-detail result drain p99 was 0.82 ms. Prioritize
replanning and sample selection before imposing new result budgets.
