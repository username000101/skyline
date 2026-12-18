# Why tick 21 stalls and how much parallel pathfinding helps

## Ordered profile · 7e2db9a

Release with `mob-turn-profile`, executable SHA-256
`ec329d72596d27f2b239f6f8aa4065583fd2687416ccf3290f1137b3d2b53005`.
Same Windows x64 Ryzen 7 5700G (16 logical CPUs), rustc 1.100.1 and
[resources](collision-d77eaa1.md) as the [latency trial](ticks-17d2cfd.md).
This first series uses the original factory. Counters start after the
fixture reset, so tick 21 is the 21st simulated tick of each repeat.

```sh
python3 tools/skyline_bench.py run mobs target/skyline/ai-ticks.json --scene factory --population 6000 --workers 1 8 --runs 3 --terrain local --bodies parallel --turn-profile
python3 tools/skyline_bench.py summary target/skyline/ai-ticks.json --turn-ticks 18 19 20 21 22 23 41 61
```

Eight workers, median exclusive milliseconds at each index across
15 repeats. The last row counts calls. Instrumentation has a cost,
so these times only rank work within the profiled series.

| Phase | 18 | 19 | 20 | 21 | 22 | 23 | 41 | 61 |
|---|---:|---:|---:|---:|---:|---:|---:|---:|
| A* search | 1.25 | 1.31 | 7.17 | 16.92 | 6.70 | 1.62 | 2.23 | 2.30 |
| Goal selectors | 3.89 | 3.79 | 4.38 | 4.88 | 4.74 | 4.16 | 3.90 | 3.88 |
| Navigation | 0.60 | 0.61 | 0.64 | 0.88 | 0.83 | 0.78 | 0.83 | 0.86 |
| Grid queries | 2.51 | 2.61 | 2.39 | 2.78 | 2.71 | 2.64 | 2.70 | 2.69 |
| Nearby query setup | 0.41 | 0.40 | 0.40 | 0.41 | 0.41 | 0.41 | 0.41 | 0.40 |
| Sight | 0.09 | 0.09 | 0.14 | 0.31 | 0.31 | 0.27 | 0.31 | 0.32 |
| Villager brain | 2.14 | 2.26 | 1.86 | 2.01 | 1.90 | 1.92 | 1.74 | 1.65 |
| Villager sensors | 0.99 | 1.28 | 0.08 | 1.97 | 1.27 | 1.05 | 1.73 | 1.68 |
| Searches | 54 | 46 | 424 | 659 | 159 | 60 | 163 | 131 |

A* grew by 15.61 ms from tick 19 to 21. One worker also made 659
searches at tick 21, taking 17.32 ms. Grid calls changed from 5822 to
5839. The initial surge coincides with the 20-tick cooldown in
[MeleeAttack](../../crates/horizon-client/src/mobs/goals.rs). The timer
includes searches by all callers. It cannot attribute all 659 to one goal.
Lazy iteration after constructing a nearby iterator stays in the caller.

## Ground pursuit trial · df3ece8

The [planner](../../crates/horizon-client/src/mobs/nav/routes.rs)
predicts a possible single-target walk to a known mob. After the initial
cooldown, consider grounded, unmounted mobs with idle navigation and
an upcoming full selector turn. Skip redirected navigation. Require
32 candidates, cap at 1024 and skip search budgets outside 1–1024 nodes.
These are workload limits for the experiment. No AI decision depends
on whether a candidate was predicted.

The snapshot helper builds independent A* requests from immutable
terrain and movement inputs. Parallel mode distributes requests to
the existing Rayon pool. Navigation still decides whether to search,
adjusts the target to the surface, handles path reuse and applies
the result on the ordered cursor. Recheck exact goal, zero reach,
walk evaluator, path body, step metric, search limits, mob identity
and chunk mutation cursor. Fall back on any mismatch or hooks.
Flying start draws, live targets and AI side effects stay ordered.
The planner is only dispatched by the benchmark.

### Factory cache correction

The first verification caught a route stopping one block short at
(46, 64, 21). Raw writes deliberately leave the server's block path
cache intact. Query order can then decide when an obsolete entry is
evicted. The moving factory now sends path updates for each changed
block and invalidates the assemblies' swept volume after chunk resets.
The live control hash changed too. The runner separates factory reports
with different notification behavior. Recheck other raw write sources
before considering game use.

### Timings

Plain release, executable SHA-256 `c981afacb563ab6641a738bd74b70c31ab650bd0d6fe7f22129a9929dd9fa5cd`. Same host, resources,
seed 1234, spawning off, 20 warmup ticks, five 80-tick repeats per
process. Three processes per row, 1200 measured ticks. Workers cycle
through [1, 4, 8], rotated left once each round. Interleave `run_once`
calls for [live, serial, parallel], shifting by the zero-based round
plus original worker index modulo three. One worker bypasses planning.
Serial runs the batch on one helper. Live uses the existing ordered
search. All arms use local terrain and parallel body measurements when
eligible. No tracing, double calculation or phase profiling during timing.

```sh
python3 tools/skyline_bench.py run mobs target/skyline/live.json --scene factory --population 6000 --workers 1 4 8 --runs 3 --terrain local --bodies parallel
python3 tools/skyline_bench.py run mobs target/skyline/plans.json --scene factory --population 6000 --workers 1 4 8 --runs 3 --terrain local --bodies parallel --paths parallel
python3 tools/skyline_bench.py compare target/skyline/live.json target/skyline/plans.json
```

Repeat with `--paths serial` and also at 1500. Tick 21 is the median
of 15 observations. Other time columns use all ticks, in ms. The final
column counts ticks exceeding the 20 TPS budget.

| Tick 21 | Start | Mode | Workers | p50 | p95 | p99 | Max | >50 ms |
|---:|---:|---|---:|---:|---:|---:|---:|---:|
| 13.86 | 1500 | live | 1 | 10.90 | 12.52 | 14.64 | 19.91 | 0 |
| 14.27 | 1500 | live | 4 | 11.23 | 16.15 | 17.53 | 22.62 | 0 |
| 13.92 | 1500 | live | 8 | 10.64 | 12.09 | 13.94 | 16.94 | 0 |
| 14.17 | 1500 | serial | 1 | 11.00 | 12.77 | 14.92 | 19.72 | 0 |
| 14.08 | 1500 | serial | 4 | 10.78 | 12.64 | 14.66 | 16.93 | 0 |
| 14.15 | 1500 | serial | 8 | 10.72 | 12.40 | 14.14 | 17.15 | 0 |
| 13.96 | 1500 | parallel | 1 | 10.97 | 12.76 | 14.67 | 17.66 | 0 |
| 13.91 | 1500 | parallel | 4 | 10.75 | 12.28 | 13.82 | 14.95 | 0 |
| 13.96 | 1500 | parallel | 8 | 10.76 | 12.73 | 15.36 | 19.80 | 0 |
| 77.34 | 6000 | live | 1 | 53.70 | 64.17 | 80.54 | 102.73 | 961 |
| 76.50 | 6000 | live | 4 | 51.57 | 62.89 | 80.88 | 146.96 | 844 |
| 75.15 | 6000 | live | 8 | 50.25 | 58.77 | 75.15 | 81.84 | 646 |
| 77.42 | 6000 | serial | 1 | 54.04 | 63.02 | 77.42 | 103.72 | 978 |
| 79.62 | 6000 | serial | 4 | 51.95 | 61.15 | 79.62 | 85.41 | 861 |
| 76.97 | 6000 | serial | 8 | 50.68 | 66.94 | 77.32 | 104.70 | 702 |
| 77.73 | 6000 | parallel | 1 | 53.44 | 61.15 | 77.73 | 94.60 | 951 |
| 77.55 | 6000 | parallel | 4 | 51.42 | 62.29 | 77.57 | 100.27 | 810 |
| 74.37 | 6000 | parallel | 8 | 50.13 | 60.86 | 75.11 | 94.54 | 623 |

At 6000, eight workers cut median tick 21 by 0.78 ms versus live.
The median snapshot rose from 1.44 to 2.78 ms and the loop fell from
59.56 to 57.27 ms. Four workers took 1.05 ms longer than live.
The median of repeat means changed by less than 1% at both widths.
The 1500 four-worker control includes a slow second process (14.09 ms
median of repeat means versus 10.85 and 10.77). Retain the outliers.

The dense workload used 244/256 predictions on tick 20, 252/265 on
tick 21, 65/69 on tick 40 and 57/62 on tick 41. Between ticks 28 and
39 inclusive, all 569 predictions were unused. This motivated checking
the actual goal cooldown.

### Correctness

Separate runs with two repeats, `MOB_TICK_BENCH_TRACE=1`, local
terrain and body verification compared one worker, four with the
server grid, eight forced serial and four and eight with path
verification. All 16 checkpoints per fixture agreed. Live recomputation
matched 3720 accepted results, comparing every node, path type, target,
distance and reachability including missing paths.

| Fixture | Initial mobs | Final hash | Verified results across both widths |
|---|---:|---|---:|
| Factory | 6000 | `23edceb800d4b894` | 2472 |
| Factory | 1500 | `d1c95200194868c0` | 424 |
| Contacts | 1500 | `bbf60ccb1bf8fa05` | 416 |
| Flat | 1500 | `c86906415f925c1f` | 408 |

The cross-chunk regression test checks changed goals, reach, mob
position and a new wall after preparation. These are synthetic
workloads. They do not measure client frames, actual mods or chunk
streaming.

## Cooldown filter · 4c8a88c

Plain release, executable SHA-256
`e3438c2340eac791e2eb48a80164497bf94952020ef780bf40253329cb8ca820`.
Same procedure and options as df3ece8. The planner additionally checks
for an idle melee goal whose own start cooldown has elapsed. The hint
does not invoke can_use. A skipped prediction still runs the live search.

| Tick 21 | Start | Mode | Workers | p50 | p95 | p99 | Max | >50 ms |
|---:|---:|---|---:|---:|---:|---:|---:|---:|
| 14.73 | 1500 | live | 1 | 11.51 | 14.52 | 17.53 | 23.13 | 0 |
| 14.74 | 1500 | live | 4 | 11.27 | 13.45 | 15.57 | 24.45 | 0 |
| 15.43 | 1500 | live | 8 | 11.58 | 13.44 | 15.35 | 17.93 | 0 |
| 14.95 | 1500 | serial | 1 | 11.58 | 14.25 | 18.30 | 23.46 | 0 |
| 15.77 | 1500 | serial | 4 | 11.52 | 16.99 | 18.31 | 23.59 | 0 |
| 14.92 | 1500 | serial | 8 | 11.24 | 13.22 | 15.70 | 25.81 | 0 |
| 14.95 | 1500 | parallel | 1 | 11.60 | 13.37 | 15.72 | 19.80 | 0 |
| 14.36 | 1500 | parallel | 4 | 11.15 | 12.89 | 14.52 | 26.03 | 0 |
| 14.65 | 1500 | parallel | 8 | 11.31 | 13.81 | 16.66 | 28.90 | 0 |
| 81.94 | 6000 | live | 1 | 55.66 | 66.80 | 83.15 | 95.12 | 1008 |
| 74.85 | 6000 | live | 4 | 51.16 | 65.56 | 82.54 | 149.66 | 785 |
| 78.70 | 6000 | live | 8 | 52.93 | 73.79 | 87.78 | 102.91 | 868 |
| 79.20 | 6000 | serial | 1 | 54.50 | 66.56 | 79.20 | 90.85 | 1002 |
| 79.49 | 6000 | serial | 4 | 51.78 | 68.40 | 84.34 | 113.97 | 829 |
| 77.42 | 6000 | serial | 8 | 50.79 | 61.17 | 79.20 | 91.83 | 691 |
| 79.82 | 6000 | parallel | 1 | 53.93 | 63.13 | 76.22 | 90.15 | 971 |
| 78.09 | 6000 | parallel | 4 | 52.42 | 59.85 | 76.45 | 87.06 | 879 |
| 76.53 | 6000 | parallel | 8 | 51.80 | 68.14 | 77.57 | 90.32 | 809 |

Per dense repeat, 642 predictions yielded 608 uses (94.7%) versus
618 uses from 1221 predictions (50.6%) previously. Ticks 20 and 21
retained all 496 uses. Ticks 40 and 41 used 59/63 and 53/58. The ten
remaining uses lost to filtering fall back to live search. No other
tick launched searches in the batch. Across the same five verification
configurations the four fixtures retained the hashes above. All 3680
accepted results matched live searches (2432 dense, 424 smaller factory,
416 contacts, 408 flat).

### Decision

Keep the planner experimental. At 6000, parallel versus live reduced
eight-worker tick 21 by 2.17 ms and raised four-worker tick 21 by
3.24 ms. Parallel versus serial batch preparation reduced median
snapshot time at that tick from 4.81 to 2.83 ms on eight workers and
5.62 to 4.08 ms on four. The extra preparation competes with the
savings in the ordered loop. Four-worker overruns rose from 785 to
879 even though p99 fell. At 1500 all ticks met budget, but eight-worker
p99 increased from 15.35 to 16.66 ms.

Host variation limits conclusions. Even without planning, the dense
eight-worker tick 21 process medians were 75.6, 82.0 and 80.3 ms.
The one-worker controls bypass the batch, yet their median repeat
means differed by up to 3.53% relative to live. Avoid attributing the
full change in tail latency to the planner. Before expanding it, split
remaining searches by caller and node count, and measure post-loop
event handling on ticks 20 and 21.
