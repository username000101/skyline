# Parallel creature preparation · 6fff0fd

The [active creature tick](../../crates/horizon-client/src/game/mobs/creatures/mod.rs)
orders mobs for cloud doses before preparing the initial snapshot. With at
least 512 entries, at least four tick lanes and no registered native mods,
the existing tick helpers read mobs and item tables into an ordered buffer
while the server checks climbing against the world. The server waits for
the helpers, applies climb flags in order and rebuilds any row whose flag
changed. This keeps pushability current before the first turn. Smaller
inputs, unavailable helpers and forced serial ticks use the ordered path.
Turn order, cross-chunk writes and the 20 TPS clock are unchanged.

## Choosing the cutoff

Prototype `563adf1` also dispatched with two lanes. Using the same binary,
compare `HORIZON_SERIAL_TICK=all` with that override cleared, keeping
`HORIZON_PARALLEL_TICK=1`. Four pairs per worker count, alternating order,
five repeats each. Median snapshot times in µs including climbing and join
were 365.8 → 397.3 at two lanes, 388.4 → 272.4 at four, 394.1 → 236.1 at
eight. One helper lost time. Four lanes is the lowest measured win.
Three lanes use the conservative fallback. The population cutoff is
provisional. Boundary tests checked dispatch and outcome consistency.

## Release comparison

Windows x64, Ryzen 7 5700G, rustc 1.100.1. Use the [mob fixture](benchmarks.md)
at `b9aa4e0` (same runtime as `497abcf`) and `6fff0fd`. Build with
`cargo build --locked --release -p horizon-client --example mob_tick_bench --features mob-tick-bench`.
Executable SHA-256 values in that order were
`22d74bc1bf7bf34008f9fc7e00de742b2516af21454614df9d954cef0cc30d03` and
`c300b81f4dd2d8114d96f6b855363815f7b3ab18f58b4f3dfebe9caa6f166789`.

Use the isolated Skyline runner with 1,500 mobs, seed 1234, spawning off,
20 warmup ticks and five 80-tick repeats per process. Rotate 1/2/4/8 left
by one each round for three rounds. Run the old binary first for the first
two pairs and second for the last two, flipping order every round. Repeat
the series with the opposite order. Each cell is the median of 30 per-repeat
means. Snapshot is nested in preparation and only instrumented in the new
binary. The overlap timer records server climb work when helpers are used.

| Lanes | Snapshot µs | Preparation µs before → after | Ordered loop ms before → after | Tick ms before → after |
|---:|---:|---:|---:|---:|
| 1 | 344 | 466 → 432 | 7.933 → 7.948 | 9.199 → 9.154 |
| 2 | 339 | 457 → 427 | 7.848 → 8.062 | 9.079 → 9.273 |
| 4 | 264 | 483 → 365 | 7.998 → 8.222 | 9.320 → 9.406 |
| 8 | 222 | 471 → 325 | 7.917 → 8.196 | 9.196 → 9.350 |

Preparation fell 24% and 31% at four and eight lanes. The ordered loop
cost more in these samples. Whole ticks rose 0.9% and 1.7% respectively.
The serial two-lane control also rose 2.1%. These runs do not establish an
overall speedup or isolate the cause of the slower loop. Check locality and
turn costs before moving more data onto helpers.

## Outcome checks

All 240 repeats ended at 1,495 mobs with digest `c86906415f925c1f`.
With `MOB_TICK_BENCH_TRACE=1`, two repeats per count and 1/2/3/4/8 workers,
all 16 checkpoints per configuration matched the one-worker trace at
511, 512 and 1,500 mobs. Only the four- and eight-worker runs at 512 and
above recorded climb overlap. The digest covers sorted kinds, positions
rounded to 0.001 and health bits. It cannot certify AI internals, ladder
transitions, mod hooks or full technical gameplay parity.

Keep the parallel tick setting fixed for scheduling comparisons. Setting it
to zero also changes inherited random stream selection. At 511 mobs the old
and prototype binaries both produced `5ff8813114850329` with it off and
`d03a89633689e425` with it on, even with no snapshot dispatch. Track this
separately when comparing against vanilla.

The focused parallel tests passed (14, one daily test skipped), as did
14 Skyline runner and version-path tests and 19 doc tests. The broader
`tools/pr_ready.py --quick --base 497abcf` failed on export lists, Python
tests, formatting, compiler warnings and ten client tests covering export,
chest provenance, HTTP and world IDs. Full validation remains open.
