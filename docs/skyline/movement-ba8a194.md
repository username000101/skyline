# Mob movement profile · ba8a194

The [ordered turn measurements](turns-a4d32f4.md) ranked travel first.
Within [Mob::do_move](../../crates/horizon-client/src/mobs/living.rs),
scene resolution accounted for 53.7% of measured time at every worker count
to one decimal place. Searching for solid entities took about 6% in a
fixture where those searches always returned empty.

## Exclusive time

Median µs per fixture tick across all mobs, 30 repeat means per column.
Each boundary uses a single clock read. The total is calculated within
each repeat before taking its median. Shares use the median of per-repeat
ratios. Timer costs matter most for the shortest stages.

| Stage | 1 lane | 2 | 4 | 8 |
|---|---:|---:|---:|---:|
| Gate, input and context | 78 | 77 | 80 | 81 |
| Solid entity lookup | 109 | 104 | 109 | 110 |
| Resolve scene movement | 980 | 932 | 961 | 969 |
| Position, section writes and collision flags | 56 | 55 | 56 | 58 |
| Supporting block check | 274 | 270 | 279 | 282 |
| Fall damage, restitution, emission and speed | 318 | 301 | 309 | 311 |
| **Total do_move** | **1815** | **1734** | **1789** | **1814** |
| Remaining travel outside do_move | 406 | 393 | 390 | 388 |

The [world resolver](../../crates/horizon-world/src/world_movement.rs)
includes shape preparation, border checks, block scans, axis clipping and
possible step retries. This timer does not separate their costs.

## What actually happened

Each detailed 80-tick repeat recorded the same 119,845 resolved moves.
Counters below may overlap.

| Observation | Count per repeat |
|---|---:|
| No solid entity boxes returned | 119,845 |
| Exactly zero requested displacement | 1,344 |
| Strictly downward request with zero resolved displacement | 64,888 |
| Horizontal collision flag | 112 |
| Mob center changed horizontal chunk | 491 |

The [fixture species](../../crates/horizon-client/src/game/mobs/mob_tick_bench.rs)
include neither shulkers nor happy ghasts, the two species that can
[block a mover](../../crates/horizon-client/src/mobs/seen.rs). Mob pushing
has a separate timer. A chunk crossing alone says nothing about a contact
across that boundary. This workload cannot estimate the benefit of parallel
solid entity queries for moving assemblies.

## Controls and reproducibility

Ryzen 7 5700G, Windows x64, rustc 1.100.1, Cargo release. Use the
[isolated runner](benchmarks.md) with 1,500 initial mobs, seed 1234,
spawning off, 20 warmup ticks and five 80-tick repeats per process.
Use three builds in each group, plain `6fff0fd`, original turn timers
`a4d32f4`, and detailed timers `ba8a194` (Rust changes in `ae8d67c`).
Detailed binary SHA-256
`f5b1578633630caf2e43b8569c9a15ab7d7b9b4efdcd36425b4ac9a823314e9f`.
Start with 1/2/4/8 lanes and the build order above. Rotate both lists
one place left each round for three rounds. Repeat the series reversing
each group's build order. Keep parallel tick mode enabled even at one lane.

Median tick times in ms. The two overhead columns are medians of six
within-group percentage differences between process medians. Host load
varied substantially, so preserve pairing and use plain builds for speed claims.

| Lanes | Plain | Original timers | Detailed | Detailed vs plain | Detailed vs original |
|---:|---:|---:|---:|---:|---:|
| 1 | 9.381 | 10.501 | 11.212 | +15.78% | +1.68% |
| 2 | 8.980 | 10.386 | 10.650 | +18.62% | +1.43% |
| 4 | 9.104 | 10.519 | 10.639 | +17.56% | +1.47% |
| 8 | 9.057 | 10.590 | 10.685 | +17.78% | +1.68% |

All 360 repeats ended at 1,495 mobs with hash `c86906415f925c1f`.
In separate trace runs, every tenth tick over two repeats matched between
plain one-lane and detailed one- and eight-lane runs. This digest covers
kind, rounded position and health only.

## Next measurement

Time the blocked downward case separately. It accounts for 54.1% of
requests, but its time share remains unknown. Preserve live support,
fall and block effects even if displacement is zero. Add a separate
fixture with shulkers, step obstacles and cross-chunk contacts before
changing movement scheduling. Keep the existing workload as a control.
