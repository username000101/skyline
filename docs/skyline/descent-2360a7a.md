# Grounded descents · 2360a7a

[Mob::do_move](../../crates/horizon-client/src/mobs/living.rs) at `f1a1d45`
can resolve a downward request to zero when a stationary horizontal
footprint overlaps the top of a full cube at the exact feet height.
The vertical request must be between −0.5 and −0.00001 blocks, inclusive.
The mob must already be grounded. The shape comes from a live block read
and cached state geometry. Contextual and protruding shapes, missing
support, solid entity candidates, nearby borders and native mod hooks
retain the scene query. No per-mob support cache survives a block change.
There is no horizontal input to trigger a step retry. Support selection,
fall effects, restitution, block speed and position handling still run.

## Resolution cost

Same [flat mob fixture](benchmarks.md) as the [movement profile](movement-ba8a194.md).
Ryzen 7 5700G, Windows x64, rustc 1.100.1, Cargo release. The instrumented
binary at `2360a7a` ran with `--descent reference` and `--descent fast`.
Within each process, five 80-tick repeats follow 20 warmup ticks. Start
with 1/2/4/8 lanes and rotate left one place per round for four rounds.
Run reference first for the first two pairs and second for the last two,
reversing that order on alternating rounds.

Median µs per fixture tick over 20 repeat means. Blocked movement with
zero horizontal input accounted for 49.6–50.3% of original resolution
time. It includes both eligible and ineligible requests.

| Lanes | Blocked before → after | All resolution before → after |
|---|---:|---:|
| 1 | 486 → 104 | 981 → 607 |
| 2 | 485 → 104 | 976 → 610 |
| 4 | 499 → 107 | 994 → 625 |
| 8 | 503 → 109 | 999 → 625 |

63,650 of 64,888 blocked descents per repeat took the shortcut. Separate
verification on one and eight lanes checked the result of every shortcut
against the scene resolver over five repeats each. The resource-backed
test covers a chunk edge, stale ground over air, a slab and a short fall.

## Whole tick without timers

Compare the archived plain `6fff0fd` executable with `2360a7a` built with
`mob-tick-bench` alone. Repeat the four rounds above in both pair orders.
Each timing is the median of 40 repeat means in ms. Wins compare the
within-process medians for the eight pairs at each worker count.

| Lanes | Before | After | Change | Wins |
|---|---:|---:|---:|---:|
| 1 | 9.596 | 9.091 | −5.3% | 6/8 |
| 2 | 9.415 | 9.016 | −4.2% | 8/8 |
| 4 | 10.198 | 9.166 | −10.1% | 7/8 |
| 8 | 9.910 | 9.417 | −5.0% | 4/8 |

All 320 plain and 160 profiled repeats ended at 1,495 mobs with hash
`c86906415f925c1f`. Host variation was substantial, especially for the
four-lane control. Eight lanes had an even split of paired wins. These
results describe the fixture only. Binary SHA-256 values follow.

| Build | SHA-256 |
|---|---|
| Plain control | `c300b81f4dd2d8114d96f6b855363815f7b3ab18f58b4f3dfebe9caa6f166789` |
| Plain candidate | `ac05a60350938a028aa41cc469df5d14b361997ff06c28fc066a06a19eb86472` |
| Profile | `00b76d25ddf5007c55551080967c914601e5404e599481bfc722d3eb93118b03` |
