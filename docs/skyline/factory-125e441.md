# Local terrain invalidation under moving machinery

**Decision.** Keep the local path on the benchmark. It substantially
reduced repeated geometry work. Whole-tick gains were smaller and some
dense repeats exceeded 50 ms. This synthetic scene exercises block edits
and mob movement. It does not run Create, simulate rigid bodies or test
real mod hooks, rendering or streaming.

## Invalidation

Each [walkable mask](../../crates/horizon-client/src/mobs/seen_grid/terrain.rs)
depends on one chunk and six layers from feet Y − 2 through Y + 3.
Those layers span at most two sections. Local mode keeps the column's
minimum Y and weak handles to both endpoint sections. A live weak handle
prevents address reuse. Copy-on-write edits detach the old section.
No block data is retained after the last strong reference is dropped.

When the chunk map's touch cursor changes, preparation checks all saved
entries against the current sections and drops stale ones. Only missing
entries requested by the current snapshot are built in parallel. This
still costs a scan of cached entries when the world changes. Between
preparation and movement, a cursor mismatch triggers the same check for
each column in the swept box and its margin. A missing or stale dependency
falls back to ordered scene resolution. A test covers a write above the
walkable sections, a wall across a chunk edge, a removed floor and column
replacement. The fixed registry and cache lifetime belong to one fixture.

## Workload

The [factory](../../crates/horizon-client/src/game/mobs/mob_tick_bench/factory.rs)
extends the contact fixture. Before each tick, eight 2 × 3 ground carriages
and sixteen five-block beams at Y 80 move one block along X on phased
16-tick cycles. Eight gates lift or drop every five ticks. Driven pigs
press into the gates for five ticks and advance on the first opening.
Writes use the ordinary world setter. Reset reconstructs the world.
The whole tick includes machinery writes and observation.

| Per repeat | 1,500 mobs | 6,000 mobs |
|---|---:|---:|
| Measured ticks | 80 | 40 |
| Block writes | 21,840 | 10,832 |
| Assembly chunk crossings | 237 | 117 |
| Press stops / releases | 40 / 8 | 40 / 8 |
| Cross-chunk mob stops / first-tick steps | 3,792 / 48 | 1,911 / 48 |
| Global → local mask builds | 5,351 → 934 | 2,992 → 672 |
| Moves resolved per dispatched arm | 30,956 | 84,967 |
| Final mob digest | `ec99fa63c3853404` | `ec3f48fb0ba301e4` |

Separate local verification at four and eight lanes checked 123,824
factory moves at 1,500 mobs and 509,802 at 6,000. All matched the ordered
resolver. For the smaller fixture, all 16 ten-tick checkpoints per scene
agreed on factory, contacts and flat across one lane, four lanes with
server grid or local verification, and eight lanes with serial override
or local verification. These digests cover selected mob state only.

## Results

Median whole tick in ms over per-repeat means. Game order is the same
benchmark executable with server grid and ordinary movement. Global and
local both use the fused grid. A separate fused-grid control without
terrain planning measured 10.464 and 9.870 ms at four and eight lanes
respectively on the smaller workload.

| Mobs | Lanes | Game order | Global | Local | Local vs game | Local vs global |
|---|---:|---:|---:|---:|---:|---:|
| 1,500 | 1 | 10.110 | 9.816 | 9.829 | −2.78% | +0.13% |
| 1,500 | 4 | 10.277 | 10.348 | 9.905 | −3.62% | −4.28% |
| 1,500 | 8 | 9.784 | 9.809 | 9.675 | −1.11% | −1.37% |
| 6,000 | 4 | 47.378 | 47.148 | 46.497 | −1.86% | −1.38% |
| 6,000 | 8 | 48.091 | 47.217 | 46.725 | −2.84% | −1.04% |

One lane performs identical work with zero masks. Its spread illustrates
host variation. At 1,500 mobs, global → local median snapshot plus index
time fell from 526 to 408 µs at four lanes and 402 to 330 µs at eight.
Local beat game order in all four process pairs at each dispatched width.
At 6,000 mobs one four-lane local process had repeat means of 58.91,
58.78 and 61.96 ms. All remain in the expanded sample. Local median
absolute deviations were 0.862 and 0.813 ms. These are repeat means,
insufficient to establish sustained 20 TPS or tick percentiles.

## Reproduction

Clean `125e441`, Windows x64, Ryzen 7 5700G, 16 logical CPUs, rustc 1.100.1.
Release SHA-256 `eb0ca7d29d62d0fc4e89e2fb2e40d082e79cbd9eef93a2693a59ff3d7aa98a30`.
Same [resource key and isolation](collision-d77eaa1.md). Seed 1234,
spawning off, no turn profiling or sweep planning.

```sh
python3 tools/skyline_bench.py run mobs target/skyline/order.json --scene factory --workers 1 4 8 --runs 4 --serial-grid
python3 tools/skyline_bench.py run mobs target/skyline/fused.json --scene factory --workers 1 4 8 --runs 4
python3 tools/skyline_bench.py run mobs target/skyline/global.json --scene factory --workers 1 4 8 --runs 4 --terrain cached
python3 tools/skyline_bench.py run mobs target/skyline/local.json --scene factory --workers 1 4 8 --runs 4 --terrain local
python3 tools/skyline_bench.py compare target/skyline/global.json target/skyline/local.json
python3 tools/skyline_bench.py run mobs target/skyline/verify.json --scene factory --workers 1 4 8 --runs 1 --terrain local-verify
```

Recorded calls to `run_once` used 20 warmup ticks, five 80-tick repeats
per process and four processes per arm. Rotate lanes left one place per
round. Shift arm indices 0, 1, 3, 2 by the round plus original lane index
modulo four, using the order of the first four commands above.

For the dense check use the isolated release example with `--scene factory
--mobs 6000 --ticks 40 --warmup 10 --repeats 3`. Set only
`MOB_TICK_BENCH_SERIAL_GRID=1` for game order (A), or only
`MOB_TICK_BENCH_TERRAIN=cached` (B) or `local` (C). The initial
ABCCBA block was extended with CABBAC and BCAACB after the slow
four-lane process. Both widths have 18 repeat means per arm.
