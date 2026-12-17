# Solid contacts at chunk edges · c534ac4

The [mob fixture](../../crates/horizon-client/src/game/mobs/mob_tick_bench.rs)
in `73447bb` reserves 144 of 1,500 initial mob slots for 48 groups of three.
Six boundaries from x = −48 through 32 cross eight rows in negative z.
One pig has horizontal velocity reapplied each tick toward a stationary
shulker on the far side. A second pig gets one impulse toward a bottom
stone slab two blocks away along z. Goal selection is disabled for these
probes. The pigs still run navigation and travel. The remaining crowd uses
the seeded mix with approach space cleared at reset.

A stop requires horizontal clipping, centers on opposite sides, touching
x faces within 0.000001 blocks and overlap on both other axes. A step
requires crossing the boundary and reaching y = 64.5 on tick one. The
runner checks repeatable nonzero outcomes. The driving and observation
work contributes to wall time. Compare within this scene only.

## Results

Every 80-tick repeat recorded 3,792 stops and 48 first-tick steps. The
movement profiler counted 116,160 resolved moves, 4,096 returned solid
boxes and 497 center crossings. A box can be returned without stopping
a mover. A stop can occur without the mover crossing. The flat fixture
has no solid shulkers. This scene does not model rotating mod assemblies.

At `c534ac4`, build the [profiled release example](benchmarks.md) with
rustc 1.100.1 on Windows x64, Ryzen 7 5700G. Use the same binary for
`reference` and `fast`. SHA-256
`91ee8b0da25845f86d144016f28e73418e6eb6b382228a2e7bcb36f9343e3fbf`.
Seed 1234, spawning disabled, 20 warmup ticks, five 80-tick repeats per
process. Start with 1/2/4/8 lanes and rotate left one place per round for
three rounds. Start with reference for the first two pairs and fast for
the last two, flipping pair order on alternating rounds.

Median of 15 repeat means per cell. All timings include instrumentation.
Use [plain measurements](descent-2360a7a.md) for whole-tick speed claims.

| Lanes | Tick ms reference → fast | Blocked resolution µs reference → fast | Solid lookup µs fast |
|---|---:|---:|---:|
| 1 | 13.297 → 13.231 | 512 → 142 | 357 |
| 2 | 13.267 → 12.387 | 514 → 135 | 337 |
| 4 | 12.985 → 12.487 | 517 → 139 | 348 |
| 8 | 12.873 → 12.458 | 521 → 139 | 340 |

All 120 repeats ended with 1,500 mobs and digest `bbf60ccb1bf8fa05`.
The shortcut handled 53,907 of 58,188 blocked descents per repeat.
Separate ten-tick checkpoints across two repeats matched within each scene
on the one-lane reference, one-lane fast and eight-lane verification runs.
The flat control retained `c86906415f925c1f`. The digest covers kind,
rounded positions and health. Contact counts supplement this limited check.

## Uninstrumented baseline

The final plain build at `e577488` used the same scene after the fixed-size
row iteration cleanup. Run `python3 tools/skyline_bench.py run mobs target/skyline/contacts/plain.json --scene contacts --workers 1 2 4 8 --runs 3`
with a fresh output path. Binary SHA-256
`7b9e4e590cd167acc6b16ba550ae160c76e805db6a2e74f9b0eb2bbb9db99ab5`.
All 60 repeats matched the profiled digest, end count, stops and steps.
The median and median absolute deviation below use the 15 per-repeat
tick means at each setting, in ms. The high one-lane variation limits
conclusions about scaling.

| Lanes | Median | MAD |
|---|---:|---:|
| 1 | 10.891 | 1.198 |
| 2 | 10.529 | 0.399 |
| 4 | 9.701 | 0.122 |
| 8 | 10.166 | 0.199 |

The current lookup walks a prefiltered list of solid slots. Before adding
parallel reads, measure when a spatial query beats that short list.
Preserve slot order and account for mobs moved earlier in the same tick.
