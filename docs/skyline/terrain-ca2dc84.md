# Ground movement over static chunk geometry

**Decision.** Keep this experiment in the mob benchmark. Median whole
ticks improved in all four dispatched configurations on static fixtures.
Frequent edits, complex terrain, mod callbacks and frame pacing remain
untested. A single write anywhere currently discards the entire cache.

## What runs in parallel

The [planner](../../crates/horizon-client/src/mobs/seen_grid/terrain.rs)
groups snapshot boxes by the chunk of their minimum corner and integral
feet height. Each new pair gets a 16 × 16 bit mask. Snapshot workers
test independent pairs using immutable chunk storage and the benchmark's
fixed collision registry. Each bit requires a full static cube below the
feet, three clear cells above the floor and no protruding shapes in the
vertical margin. Missing columns and out-of-height queries fail closed.

The server checks the actual swept box plus the collision scan's one-cell
margin across every touched column. It accepts grounded moves with downward
input from −0.5 through −0.00001 blocks and at least one horizontal component.
Each nonzero horizontal component must have magnitude 0.00001–1. A full
floor clips Y to zero. Clear horizontal travel leaves X and Z unchanged,
so no step retry occurs. The original scene query handles unsupported
geometry, missing bits, nearby borders, hooks and solid entity candidates.
Turns, position writes, fall effects and support selection remain ordered.

The chunk map's touch cursor includes map identity, mutable accesses and
membership changes. A different cursor disables acceptance immediately
and clears the cache at the next preparation. Grid rebuilds disable use
until preparation runs again. Fixture reset drops all cached state. Mask
count is bounded by clearing an oversized cache on the next preparation.

## Reproduction

Clean `ca2dc84`, Windows x64, Ryzen 7 5700G, 16 logical CPUs, rustc 1.100.1.
Release SHA-256 `3cd1527870f854d6525e852f758fa7cf939656428c3c3534780d84c0022e4b24`.
Same [resource key and isolation](collision-d77eaa1.md). Turn profiling and
entity sweep planning off. Parallel tick mode remained enabled at one lane
to preserve random streams. Run from the repository root with fresh paths.

```sh
python3 tools/skyline_bench.py run mobs target/skyline/game-order.json --scene contacts --workers 1 4 8 --runs 4 --serial-grid
python3 tools/skyline_bench.py run mobs target/skyline/cached.json --scene contacts --workers 1 4 8 --runs 4 --terrain cached
python3 tools/skyline_bench.py compare target/skyline/game-order.json target/skyline/cached.json
python3 tools/skyline_bench.py run mobs target/skyline/check.json --scene contacts --workers 1 4 8 --runs 1 --terrain verify
```

Repeat with `--scene flat`. The table uses 1,500 initial mobs, seed 1234,
spawning off, 20 warmup ticks, five 80-tick repeats per process. Reported
times are medians of 20 repeat means. Recorded series interleaved calls
to `run_once`, rotating the lane list left each round. The direct comparison
reversed process order on alternate rounds and adjacent lane settings.

### Direct comparison to the game's scheduling path

Both arms use the benchmark executable. The control builds the grid on
the server. The trial fuses the grid and caches terrain masks.

| Scene | Lanes | Control ms | Trial ms | Delta | Faster process pairs |
|---|---:|---:|---:|---:|---:|
| contacts | 1 | 10.767 | 10.697 | −0.65% | 3/4 |
| contacts | 4 | 10.790 | 10.528 | −2.42% | 3/4 |
| contacts | 8 | 10.496 | 10.290 | −1.96% | 3/4 |
| flat | 1 | 10.421 | 10.467 | +0.44% | 1/4 |
| flat | 4 | 10.520 | 9.986 | −5.08% | 4/4 |
| flat | 8 | 10.372 | 10.100 | −2.62% | 3/4 |

One lane runs identical paths. Individual process pairs varied in sign.
These are fixture tick means, with no tail latency or FPS inference.

### Separating caching from parallel work

All four arms below use the fused grid. In order, use no terrain flag,
`--terrain cached`, `--terrain serial`, `--terrain rebuild`. For each lane
and round we ran arm indices 0, 1, 3, 2 shifted by the zero-based round
plus the lane's original list index, modulo four. Serial rebuild loops
on the snapshot worker. Parallel rebuild uses that worker's Rayon pool.
Preparation sums snapshot and remaining index spans within each repeat.

| Scene | Lanes | Off → cached tick ms | Serial → parallel rebuild tick ms | Serial → parallel preparation µs |
|---|---:|---:|---:|---:|
| contacts | 4 | 10.496 → 10.068 | 10.722 → 10.431 | 712.5 → 554.1 |
| contacts | 8 | 10.549 → 10.221 | 10.576 → 10.383 | 657.3 → 470.6 |
| flat | 4 | 10.133 → 9.883 | 10.042 → 9.946 | 640.8 → 542.6 |
| flat | 8 | 10.079 → 9.673 | 9.976 → 10.009 | 599.3 → 450.5 |

Parallel preparation saved 15–28% when rebuilding every tick. Whole ticks
did not consistently improve under forced rebuild. Caching reduced builds
per contact repeat from 5,354 to 140 and flat builds from 5,352 to 139.
Cached masks can still cover neighbors no longer requested in the current
snapshot. The cached arm accepted six more moves per repeat on each scene.

### Dense check and correctness

6,000 mobs on contacts, same isolated example with `--warmup 10 --ticks 40
--repeats 3`. Both arms fuse the grid. Set `MOB_TICK_BENCH_TERRAIN=cached`
only in trials. Trial/control/control/trial yielded six repeat means per
arm. Whole tick medians went from 51.545 to 49.327 ms at four lanes
and 53.101 to 51.876 ms at eight. These short runs cannot establish
sustained 20 TPS.

Separate verification runs compared the displacement vector with the
ordinary resolver for all 262,284 accepted moves at 1,500 mobs and
508,446 at 6,000. No mismatches. The smaller runs sampled state every
ten ticks over two repeats. All 16 checkpoints per scene matched across
one lane, four lanes with server grid or verification, and eight lanes
with serial override or verification. [Digests and contact counts](collision-d77eaa1.md)
matched previous runs, including 3,792 stops and 48 first-tick steps
at 1,500 mobs. The resource-backed test also crosses the negative chunk
boundary, inserts a wall and removes support. The reference here is
Skyline's ordered resolver. Independent vanilla parity remains separate.
