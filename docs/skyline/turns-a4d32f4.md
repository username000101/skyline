# Ordered mob turns · a4d32f4

Movement was the largest single measured category on all four worker
settings. It took about one fifth of the profiled loop. Goal selection
and other server AI together took another 23%, excluding navigation.
The [cursor](../../crates/horizon-client/src/game/mobs/creatures/borrowed_tick.rs)
still visits mobs in order. Additional workers help prepare the snapshot
before this loop.

## What the timers cost

Ryzen 7 5700G, Windows x64, rustc 1.100.1, Cargo release. Compare the
archived plain executable from [6fff0fd](snapshot-6fff0fd.md) with the
same simulation plus timers in `97965ad` and runner at `a4d32f4`.
Profile executable SHA-256
`62a3f39054b741511927443c978cbfc88982f0b237dacd87478d8692b32a1908`.

Run the [fixed mob workload](benchmarks.md) with 1,500 initial mobs, seed
1234, spawning disabled, 20 warmup ticks and five 80-tick repeats per
process. For each of four rounds, rotate 1/2/4/8 left by one starting at
1 in round one. Pair plain and instrumented processes at each setting.
Start plain for the first two pairs and instrumented for the last two,
reversing that order on alternate rounds. Each cell below is the median
of 20 repeat means, in milliseconds per fixture tick.

| Lanes | Plain tick | Profiled tick | Difference | Plain loop | Profiled loop |
|---:|---:|---:|---:|---:|---:|
| 1 | 10.335 | 11.571 | +12.0% | 8.769 | 10.105 |
| 2 | 10.395 | 11.343 | +9.1% | 8.812 | 9.855 |
| 4 | 10.380 | 11.576 | +11.5% | 8.937 | 10.129 |
| 8 | 10.318 | 11.536 | +11.8% | 8.942 | 10.180 |

All 160 repeats ended with 1,495 mobs and hash `c86906415f925c1f`.
This checks kinds, positions rounded to 0.001 and health. Full gameplay
parity, dense modded machines and terrain streaming remain untested here.

## Exclusive wall time

Median µs per tick across all mobs. Nested time belongs to the innermost
active category. The sum covered 99.47–99.48% of the profiled loop by
median per-repeat ratio. Separate column medians need not add to that ratio.
About 1,498 slots were visited per tick. Timer overhead affects short
categories disproportionately. Use these figures to rank investigations.

| Category | 1 | 2 | 4 | 8 | What it covers |
|---|---:|---:|---:|---:|---|
| Travel | 2004 | 1972 | 2028 | 2052 | Movement, including collision resolution |
| Body | 1646 | 1615 | 1638 | 1665 | Remaining rider and mob tick work outside named scopes |
| Selectors | 1170 | 1152 | 1169 | 1171 | Target and goal selectors, including work they initiate |
| ServerAi | 1107 | 1101 | 1135 | 1139 | Other server AI, including brains and controls |
| Base | 915 | 884 | 909 | 914 | Base living tick |
| Setup | 881 | 861 | 877 | 883 | Cursor checks and turn context |
| Push | 613 | 613 | 631 | 633 | Push targets and cramming |
| Publish | 596 | 571 | 600 | 591 | Snapshot refresh, spatial index, brain events and cursor tail |
| Finish | 471 | 460 | 467 | 466 | Final living updates |
| Navigation | 223 | 216 | 217 | 221 | Direct server AI navigation tick |
| Commit | 212 | 199 | 201 | 206 | Post-turn updates before snapshot refresh |
| BlockEffects | 210 | 191 | 195 | 198 | Applying effects from blocks |

## Next experiment

Split [movement](../../crates/horizon-client/src/mobs/living.rs) at
`do_move`. Measure entity candidate gathering, block and border resolution,
and movement outside those calls. Check empty sweeps, stepping and contacts
across chunk boundaries against the ordered path. Travel includes physics
and species-specific handling, so these results cannot identify collision
as the bottleneck by itself. Likewise, navigation here excludes path searches
initiated from selectors. Verify any optimization with timers compiled out.
