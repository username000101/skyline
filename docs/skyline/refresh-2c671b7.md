# A* callers, deferred attacks and navigation refreshes

## Ordered profile

Windows x64, Ryzen 7 5700G, 16 logical CPUs, rustc 1.100.1, release,
[prepared 26.3 resources](collision-d77eaa1.md). Synthetic factory,
seed 1234, spawning off. Each process warms up for 20 ticks, resets
the fixture and measures five repeats of 80 ticks. Tick numbers start
at one after reset. Reproduce the first profile at f243992 and the
second at 2c671b7.

```sh
python3 tools/skyline_bench.py run mobs target/skyline/deep.json --scene factory --population 6000 --workers 1 8 --runs 3 --terrain local --bodies parallel --paths parallel --turn-profile
python3 tools/skyline_bench.py run mobs target/skyline/refresh-profile.json --scene factory --population 6000 --workers 1 8 --runs 3 --terrain local --bodies parallel --paths refresh --indexed-hits --turn-profile
python3 tools/skyline_bench.py summary target/skyline/refresh-profile.json --turn-ticks 19 20 21 22 23 41 61
```

Profile executable SHA-256 in order

- `237e72a089e00f8a3e75cef2ff18b477d950da1d0f5d748f8d0f732d22d51621`
- `bb411fff0f1e84a8505d540c390b611316211233a34fed38004f1e6e9b2af88c`

The profiler counts ordered searches, excluding speculative worker work.
A visit counts a node popped from the open heap, including a reached
target. The label records the active goal and callback, with separate
brain labels and a direct navigation fallback. Timers include profiler
overhead. Use them for attribution only.

Eight workers, tick 21, medians across 15 repeats. Max is the largest
visit count in one search for that caller. Both columns of times are ms.

| Caller | Calls | Visits | Max | ms | New calls | New visits | New max | New ms |
|---|---:|---:|---:|---:|---:|---:|---:|---:|
| Navigation.direct | 252 | 10013 | 767 | 9.148 | 58 | 3452 | 767 | 2.833 |
| MeleeAttack.can_use | 115 | 7215 | 559 | 5.588 | 104 | 7173 | 559 | 5.750 |
| AbstractSkeleton$1.can_use | 15 | 138 | 15 | 0.222 | 15 | 138 | 15 | 0.214 |
| MoveToTargetSink.compute | 9 | 107 | 16 | 0.203 | 9 | 107 | 16 | 0.295 |
| Stroll.start | 10 | 63 | 10 | 0.153 | 10 | 63 | 10 | 0.144 |
| FishSwimGoal.start | 6 | 261 | 142 | 0.108 | 6 | 261 | 142 | 0.116 |

The one-worker control kept 659 searches and 18748 visits at tick 21.
At eight workers the peak fell from 407 searches and 17797 visits to
202 and 11194. At tick 22 it fell from 159 and 6926 to 76 and 1438.
Across 80 ticks direct navigation fell from 1663 searches and 49979
visits to 905 and 27618. Active MeleeAttack.tick still made 3641
searches with 28750 visits (49.53 ms per repeat after the change).
It now leads in cumulative search time. MeleeAttack.can_use still
dominates the remaining peak. Counting calls alone misses this split.

## After the entity loop

Eight workers, median ms per tick. Dispatch includes the event handlers.
Do not add AttackMob to dispatch.

| Tick | Attacks | AttackMob | New AttackMob | Dispatch | New dispatch |
|---:|---:|---:|---:|---:|---:|
| 20 | 80 | 9.998 | 0.205 | 10.749 | 0.865 |
| 21 | 62 | 7.472 | 0.154 | 7.996 | 0.630 |
| 22 | 10 | 0.782 | 0.026 | 1.296 | 0.503 |

Over 80 ticks the same 465 attacks went from 53.60 to 3.47 ms and
dispatch from 97.53 to 45.67 ms. The remaining major dispatch groups
were Other (3829 events, 25.59 ms) and Sound (18121, 10.45 ms).
Outside dispatch, rider synchronization including traps and bubbles
took 63.59 ms and retention 51.21 ms in the new profile.

Attacks repeatedly looked up participants, owners and equipment in
the live mob vector. The benchmark can reuse the tick index only during
deferred hits. Every lookup validates bounds and identity, falling back
to a scan. Equipment is read anew across callbacks. Damage, enchantment
effects and event ordering stay on the server.

## Correctness

At 2c671b7 compare two repeats per scene with trace checkpoints every
ten ticks. Use 1, 4 and 8 workers with `--bodies verify --terrain local-verify
--paths refresh-verify --indexed-hits`, a four-worker serial grid and an
eight-worker forced serial tick as controls. All 16 checkpoints per scene
matched across modes. The table counts prepared and accepted paths per
four- or eight-worker run and validated slots per indexed run.

| Scene | Start | Prepared | Accepted | Slots | Repeat hash |
|---|---:|---:|---:|---:|---|
| factory | 6000 | 2964 | 2820 | 11336 | 23edceb800d4b894 |
| factory | 1500 | 552 | 540 | 788 | d1c95200194868c0 |
| contacts | 1500 | 234 | 226 | 692 | bbf60ccb1bf8fa05 |
| flat | 1500 | 232 | 224 | 1008 | c86906415f925c1f |

Verification compared 7620 accepted answers, including missing paths,
against ordered A* and 41472 slot lookups against linear search.
The dense factory used 262 of 276 preparations at tick 20, 457 of 476
at tick 21 and 83 of 89 at tick 22. These scenes exercise cross-chunk
contacts but do not reproduce the Create mod.

## Release timing · 2c671b7

Plain `mob-tick-bench` executable SHA-256
`b25880c76cb6acf3e8c9131d3bee45383aa195d0ed0ce6594601ba6cbbcf42a8`.
Same fixture and reset schedule, without detailed profiling or verification.

```sh
python3 tools/skyline_bench.py run mobs target/skyline/base.json --scene factory --population 6000 --workers 1 4 8 --runs 4 --terrain local --bodies parallel --paths parallel
```

Repeat with distinct output names for both populations and each mode.

- base uses the previous parallel pursuit batch.
- index adds `--indexed-hits`.
- serial keeps the index and replaces `--paths parallel` with
  `--paths refresh-serial` (one helper for the expanded batch).
- combined keeps the index and uses `--paths refresh`.

The measured series interleaved calls to `skyline_bench.run_once`.
For each population (6000 then 1500), rotate [1, 4, 8] left by the
zero-based round. For each width take mode indices [0, 1, 3, 2] in
the list above, adding round and original width index modulo four.
The one-worker runs bypass the batch, so the three indexed modes there
give a sense of run-to-run variation. Each row pools 1600 ticks from
four processes. Tick 21 is the median of 20 samples. All times in ms.

| Tick 21 | Start | Mode | Workers | p50 | p95 | p99 | Max | >50 ms |
|---:|---:|---|---:|---:|---:|---:|---:|---:|
| 12.75 | 1500 | base | 1 | 9.81 | 11.24 | 12.49 | 14.26 | 0 |
| 12.50 | 1500 | base | 4 | 9.63 | 11.00 | 12.72 | 19.70 | 0 |
| 12.42 | 1500 | base | 8 | 9.72 | 11.11 | 12.64 | 18.94 | 0 |
| 12.36 | 1500 | index | 1 | 9.60 | 10.82 | 12.24 | 14.51 | 0 |
| 12.49 | 1500 | index | 4 | 9.73 | 12.84 | 19.10 | 22.48 | 0 |
| 12.23 | 1500 | index | 8 | 9.59 | 10.91 | 12.47 | 18.01 | 0 |
| 12.56 | 1500 | serial | 1 | 9.75 | 11.34 | 12.69 | 18.46 | 0 |
| 13.15 | 1500 | serial | 4 | 9.99 | 14.89 | 19.98 | 24.02 | 0 |
| 12.78 | 1500 | serial | 8 | 9.66 | 11.09 | 12.76 | 15.31 | 0 |
| 12.77 | 1500 | combined | 1 | 9.74 | 11.26 | 12.70 | 16.57 | 0 |
| 11.93 | 1500 | combined | 4 | 9.87 | 11.61 | 14.30 | 16.22 | 0 |
| 11.49 | 1500 | combined | 8 | 9.53 | 10.99 | 12.00 | 15.96 | 0 |
| 68.29 | 6000 | base | 1 | 48.15 | 64.61 | 79.55 | 89.69 | 565 |
| 67.56 | 6000 | base | 4 | 45.69 | 52.45 | 67.12 | 74.54 | 171 |
| 66.77 | 6000 | base | 8 | 45.63 | 51.29 | 66.16 | 81.24 | 150 |
| 62.14 | 6000 | index | 1 | 48.78 | 60.93 | 74.90 | 97.71 | 634 |
| 59.35 | 6000 | index | 4 | 44.43 | 49.35 | 58.54 | 71.83 | 56 |
| 59.02 | 6000 | index | 8 | 44.82 | 50.77 | 66.49 | 84.02 | 97 |
| 61.49 | 6000 | serial | 1 | 47.59 | 52.99 | 62.73 | 77.00 | 350 |
| 63.99 | 6000 | serial | 4 | 45.99 | 53.37 | 63.34 | 76.40 | 192 |
| 63.56 | 6000 | serial | 8 | 45.55 | 49.95 | 62.79 | 72.69 | 80 |
| 61.72 | 6000 | combined | 1 | 47.66 | 54.23 | 72.55 | 80.40 | 354 |
| 58.49 | 6000 | combined | 4 | 45.83 | 51.86 | 59.92 | 78.63 | 156 |
| 55.75 | 6000 | combined | 8 | 45.09 | 50.35 | 58.15 | 81.31 | 89 |

At 6000 and eight workers, tick 21 improved by 16.5% overall. The
index alone saved 7.75 ms. The expanded batch saved a further 3.27 ms
relative to index and 7.81 ms relative to the same batch on one helper.
From index to combined, median snapshot time rose from 2.61 to 4.74 ms
while the entity loop fell from 51.00 to 45.50 ms. The four per-process
tick 21 medians were 59.0, 59.0, 59.8, 58.4 ms with the index and
55.6, 58.1, 55.8, 54.2 ms combined. For ticks 20 and 22 the base
medians were 55.60 and 49.44 ms, falling to 45.97 and 45.28 ms combined.

The dense eight-worker p99 improved, but the maximum barely changed
and tick 21 still missed 50 ms. The median of repeat means improved
1.69% overall versus 1.62% with the index alone. At four workers the
index alone produced fewer overruns than combined (56 versus 156) and
a lower p99. At 1500, combined raised four-worker p99 by 1.58 ms.
Keep the options independent and off by default. Before enabling
dispatch broadly, repeat on other CPUs and real mod workloads.
