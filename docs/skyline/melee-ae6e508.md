# Melee pursuit planning · ae6e508

The [refresh trial](refresh-2c671b7.md) left two different bottlenecks.
An idle attack checks its start cooldown on full selector turns. Once
running, it can request a path on either kind of turn. The timer drops
before the retry check, so a value of one qualifies.

The [planner](../../crates/horizon-client/src/mobs/nav/routes.rs) now
includes the selected player's position as a possible destination as
well as living mob positions. It shares the live ground surface search
and skips active routes likely to reuse the current path. Workers only
predict walk requests. The server still evaluates visibility, movement,
the 5% retry draw, the next delay, attack range and combat in order.
A different live destination, body, budget or world cursor rejects the
prediction. Missing predictions fall back to ordinary navigation.
The feature remains opt-in in the benchmark.

## Search attribution

Same host and [resources](collision-d77eaa1.md) as the previous trial.
Windows x64, Ryzen 7 5700G, rustc 1.100.1, seed 1234, spawning disabled.
Compare the previous 2c671b7 refresh profile with this profile.
Executable SHA-256
`01f428f89795548d9248ec32a30320b5b9cf129eda15bb1af3d7c469326c883a`.

```sh
python3 tools/skyline_bench.py run mobs target/skyline/melee-profile.json --scene factory --population 6000 --workers 1 8 --runs 3 --terrain local --bodies parallel --indexed-hits --paths melee --turn-profile
python3 tools/skyline_bench.py summary target/skyline/melee-profile.json --turn-ticks 20 21 22 41 61
```

Eight workers. Only ordered A* calls and heap pops appear here. Times
are median milliseconds across 15 repeats with diagnostic timers.

| Caller | Window | Calls before → after | Pops before → after | ms before → after |
|---|---|---:|---:|---:|
| MeleeAttack.can_use | Tick 21 | 104 → 18 | 7173 → 85 | 5.750 → 0.225 |
| MeleeAttack.can_use | 80 ticks | 340 → 95 | 12714 → 593 | 11.24 → 1.35 |
| MeleeAttack.tick | 80 ticks | 3641 → 172 | 28750 → 2887 | 49.53 → 4.94 |
| Navigation.direct | 80 ticks | 905 → 487 | 27618 → 13909 | 34.90 → 18.87 |

The largest remaining melee start search at tick 21 visited 22 nodes,
down from 559. Across all callers that tick fell from 11194 to 3025
ordered visits. Tick 22 rose from 1438 to 3024, mostly direct navigation.
The single-worker control retained 18748 visits at tick 21.

At tick 21 the cursor used 545 results for 554 preparations. Over 80
ticks there were 5542 uses for 12850 preparations, up from 1410 for 1482.
The new mode prepared paths on 60 ticks instead of nine. The count of
uses can include multiple uses of one result. These ratios measure
speculation cost only indirectly.

## Live checks

Two repeats per configuration, comparing one worker, four workers
with a serial grid, eight with forced serial ticks and both four and
eight with the new planner. Enable `MOB_TICK_BENCH_TRACE=1` and use
`--paths melee-verify --indexed-hits --bodies verify --terrain local-verify`
in the automatic modes. All 16 checkpoints per fixture agreed. Each
accepted answer was compared with the ordered finder, including misses.

| Scene | Start | Answers checked per parallel width | Repeat hash |
|---|---:|---:|---|
| factory | 6000 | 11084 | 23edceb800d4b894 |
| factory | 1500 | 2682 | d1c95200194868c0 |
| contacts | 1500 | 2004 | bbf60ccb1bf8fa05 |
| flat | 1500 | 2022 | c86906415f925c1f |

## Full tick timing

Release executable SHA-256
`6c928e844287c4f4afeb6b7992eb6be62b7228564a6afda3cf0c37298132d771`.
Use the following command at ae6e508. Repeat for 1500 and 6000 mobs
with distinct outputs for `refresh`, `melee-serial` (serial in the table)
and `melee`. Serial runs the new batch on one helper. Width one bypasses
all three batches. Keep indexed hits enabled in all arms.

```sh
python3 tools/skyline_bench.py run mobs target/skyline/melee.json --scene factory --population 6000 --workers 1 4 8 --runs 3 --terrain local --bodies parallel --indexed-hits --paths melee
```

The measured series interleaved `run_once` calls, dense population
first. In each of three rounds rotate [1, 4, 8] left by the zero-based
round, then rotate the mode list left by round plus original width
index modulo three. Each process warms up for 20 ticks and resets
before five 80-tick repeats. Each row pools 1200 ticks, with 15 samples
for the tick 21 median. Times in ms. Compare within this series because
even the refresh control ran slower than in the previous trial.

| Tick 21 | Start | Mode | Workers | p50 | p95 | p99 | Max | >50 ms |
|---:|---:|---|---:|---:|---:|---:|---:|---:|
| 14.63 | 1500 | refresh | 1 | 11.47 | 13.80 | 21.32 | 27.51 | 0 |
| 13.90 | 1500 | refresh | 4 | 11.61 | 13.31 | 14.65 | 20.78 | 0 |
| 13.82 | 1500 | refresh | 8 | 11.54 | 13.23 | 16.13 | 20.87 | 0 |
| 14.69 | 1500 | serial | 1 | 11.43 | 12.88 | 14.39 | 15.23 | 0 |
| 15.48 | 1500 | serial | 4 | 12.80 | 18.01 | 21.06 | 26.18 | 0 |
| 15.15 | 1500 | serial | 8 | 12.50 | 14.16 | 15.35 | 19.06 | 0 |
| 15.05 | 1500 | melee | 1 | 11.69 | 13.37 | 14.85 | 17.70 | 0 |
| 14.29 | 1500 | melee | 4 | 12.37 | 17.47 | 18.51 | 19.80 | 0 |
| 12.96 | 1500 | melee | 8 | 11.76 | 13.11 | 14.04 | 18.47 | 0 |
| 71.61 | 6000 | refresh | 1 | 54.38 | 65.28 | 86.29 | 102.96 | 960 |
| 69.33 | 6000 | refresh | 4 | 53.82 | 63.12 | 73.06 | 119.64 | 976 |
| 65.38 | 6000 | refresh | 8 | 52.14 | 58.92 | 65.38 | 69.10 | 836 |
| 71.69 | 6000 | serial | 1 | 53.98 | 64.91 | 86.94 | 101.37 | 875 |
| 70.61 | 6000 | serial | 4 | 55.98 | 64.53 | 73.63 | 91.79 | 975 |
| 69.57 | 6000 | serial | 8 | 55.33 | 71.39 | 89.00 | 140.43 | 994 |
| 70.66 | 6000 | melee | 1 | 53.34 | 62.21 | 67.69 | 79.94 | 937 |
| 62.57 | 6000 | melee | 4 | 53.39 | 59.41 | 65.08 | 93.23 | 946 |
| 59.04 | 6000 | melee | 8 | 51.82 | 61.29 | 75.33 | 126.61 | 748 |

At 6000 and eight workers the tick 21 medians per process fell from
67.9, 62.1, 64.5 to 59.0, 54.5, 62.0 ms. Snapshot time rose from
4.95 to 5.76 ms while the entity loop fell from 53.92 to 46.74 ms
(medians across repeats). Tick 20 fell from 55.24 to 50.22 ms, while
tick 22 went from 53.47 to 53.81 ms. At four workers the dense tick
21 median fell 9.8% with fewer long ticks, but at 1500 the same width
regressed in both p50 and p99. The median of repeat means changed
by −0.99% and −1.82% at 6000 (four and eight workers), versus +4.06%
and −0.06% at 1500. Even the dense single-worker control varied by
3.16%. There is no clear general throughput win.

The dense eight-worker melee p99 varied between processes (83.49,
61.84, 64.34 ms). The worst tick was tick 48 of the first process,
with 111.2 ms in the entity loop and 6.0 ms in the snapshot. The
measurements alone cannot identify the cause.

## Independent repeat

Repeat only the dense eight-worker pair with the same binary and
fixture. Alternate which mode runs first across four rounds, for
1600 ticks and 20 tick 21 samples per mode. Retain the first series
above in full.

| Tick 21 | Start | Mode | Workers | p50 | p95 | p99 | Max | >50 ms |
|---:|---:|---|---:|---:|---:|---:|---:|---:|
| 64.11 | 6000 | refresh | 8 | 51.82 | 57.55 | 64.89 | 84.87 | 1145 |
| 56.49 | 6000 | melee | 8 | 50.55 | 55.93 | 60.50 | 80.52 | 937 |

Tick 21 improved in each pair (63.1, 63.0, 63.9, 66.3 ms versus
56.4, 57.3, 56.2, 56.4 ms). The p99 regression did not recur. Tick
22 remained slightly slower (52.21 to 52.66 ms). Neither series
sustained the 50 ms budget. Keep this experimental. Next measure
a movement filter for active pursuits, leaving occasional random
retries on the live path, and compare it with start-only preparation.
