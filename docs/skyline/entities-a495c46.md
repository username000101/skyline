# Entity tick integration · a495c46

## Game paths

* The normal tick validates deferred hit slots against the live mob ID and
  bounds on every lookup, with a linear fallback after removal or reordering.
  No equipment or damage callback is cached.
* Node insertion and cell classification in A* use one hash table entry
  operation per lookup. This is shared by Stroll and MoveToTargetSink.
  Stroll consumes RNG to choose its position and the sink consults current
  brain memory. Keep those decisions and their searches in order.
* On dense populations the snapshot helpers build the spatial grid and
  first-slot ID index concurrently. The borrowed tick uses the same index
  for its initial turn and retains its existing rebuild after a listener
  changes the list. This removes the planner's second mob position table.
* For running ground attacks, schedule only when the countdown reaches
  zero on this turn and the last target was unset or moved at least one
  block in 3D. A stationary random retry runs on demand. Check again for
  at least 32 requests after filtering. The live cursor still validates
  the world, destination, body, search budget and path reuse.
* A body job measures fluids and fire contact and can exclude a blocked
  eye when the surrounding cells are air. Bounds, eye, slot and world
  changes invalidate results. The server applies currents, damage and
  teleports. Terrain masks and swept solid candidates remain experiments
  with separate validation requirements.

## Verification

Run the focused library tests with prepared 26.3 data, including the
villager farming, bed POI and reputation fixtures. This host had the
client-only Prism import. Java fixtures used the official server JAR
verified against the pinned version manifest and extracted with
`lab.unpack_server`. All 161 selected tests passed. The six combat
and alert tests passed without benchmark features. Thirty runner and
version path tests passed.

Compare two repeats per scene, 80 ticks each, with trace checkpoints
every ten ticks. Use one worker, four with serial grid, eight forced
serial, four with filtered verification and eight with filtered and
body verification. Enable indexed hit checking in the automatic modes.
The small cases force the jobs for verification even below the game
cutoff. All 16 checkpoints per fixture matched across schedules.

| Scene | Start | Plans per parallel width | Uses per width | Body hits at 8 | Repeat hash |
|---|---:|---:|---:|---:|---|
| factory | 6000 | 11706 | 10980 | 959174 | 23edceb800d4b894 |
| factory | 1500 | 892 | 862 | 240000 | d1c95200194868c0 |
| contacts | 1500 | 360 | 344 | 240000 | bbf60ccb1bf8fa05 |
| flat | 1500 | 360 | 344 | 239700 | c86906415f925c1f |

Verification compared 25060 accepted paths with live A* and 41472
combat lookups with live scans. On the dense factory the [old melee
batch](melee-ae6e508.md) prepared 12850 paths per repeat for 5542
uses. The filter prepared 5853 for 5490 uses (54.5% fewer preparations,
99.1% of the previous use count). Tick 21 retained 545 uses for 554
preparations. A result can be used more than once.

## Release timing

Windows x64, Ryzen 7 5700G, rustc 1.100.1, [26.3 resources](collision-d77eaa1.md).
Factory seed 1234, spawning off, 20 warmup ticks, five 80-tick repeats
per process with a reset, four rounds. No verification or turn timers.
These release examples exercise the game algorithms with explicit
switches. They do not measure rendering, real Create or world loading.

* prior uses the archived ae6e508 example with `--serial-grid`, matching
  the previous game dispatch. SHA-256
  `6c928e844287c4f4afeb6b7992eb6be62b7228564a6afda3cf0c37298132d771`.
* ordered uses the new executable with `--serial-grid --indexed-hits`.
  Serial grid keeps the existing parallel snapshot when eligible.
* starts uses `--indexed-hits --paths starts` including navigation
  refreshes. filtered uses `--indexed-hits --paths filtered` including
  moving pursuits. Both add `--bodies parallel` only at width eight.
  Width one bypasses all extra jobs in both modes.

New executable SHA-256
`752ee6e37b12fda7565f02a7e8a3722c96f84790dfe1b819cbd422ada762a9f2`.
Reproduce one configuration with the command below. Use a distinct
output for each arm. The runner requires a single body mode per report,
so collect four and eight separately with a one-worker control.

```sh
python3 tools/skyline_bench.py run mobs target/skyline/filtered-eight.json --scene factory --population 6000 --workers 1 8 --runs 4 --indexed-hits --paths filtered --bodies parallel
```

Measured via `skyline_bench.run_once`. Start with 6000 then use only
prior and ordered for 1500. Rotate [1, 4, 8] left by the zero-based
round, then add round and original width index modulo arm count to
[0, 1, 3, 2] or [0, 1]. Validate each record with `normalize` and
the prior result signature. Times in ms, 1600 ticks pooled per row,
20 observations for the tick 21 median.

| Tick 21 | Start | Mode | Workers | p50 | p95 | p99 | Max | >50 ms |
|---:|---:|---|---:|---:|---:|---:|---:|---:|
| 14.24 | 1500 | prior | 1 | 10.94 | 18.20 | 21.09 | 25.83 | 0 |
| 13.86 | 1500 | prior | 4 | 10.67 | 12.76 | 15.13 | 17.85 | 0 |
| 13.52 | 1500 | prior | 8 | 10.50 | 12.82 | 15.06 | 18.55 | 0 |
| 13.24 | 1500 | ordered | 1 | 10.42 | 12.58 | 15.28 | 18.67 | 0 |
| 13.71 | 1500 | ordered | 4 | 10.54 | 13.15 | 16.63 | 21.96 | 0 |
| 13.90 | 1500 | ordered | 8 | 10.72 | 13.83 | 16.70 | 30.63 | 0 |
| 76.24 | 6000 | prior | 1 | 52.10 | 65.14 | 77.19 | 89.46 | 1147 |
| 75.87 | 6000 | prior | 4 | 50.51 | 61.48 | 75.48 | 99.46 | 912 |
| 77.22 | 6000 | prior | 8 | 51.42 | 70.65 | 86.78 | 118.91 | 1012 |
| 66.16 | 6000 | ordered | 1 | 51.51 | 72.50 | 91.98 | 108.11 | 1009 |
| 66.08 | 6000 | ordered | 4 | 49.96 | 71.78 | 79.09 | 103.77 | 793 |
| 63.66 | 6000 | ordered | 8 | 50.11 | 74.68 | 95.49 | 133.46 | 813 |
| 66.10 | 6000 | starts | 1 | 52.01 | 85.23 | 91.92 | 121.73 | 965 |
| 58.57 | 6000 | starts | 4 | 50.37 | 60.30 | 66.23 | 77.77 | 878 |
| 56.22 | 6000 | starts | 8 | 49.84 | 62.23 | 83.43 | 102.51 | 773 |
| 65.65 | 6000 | filtered | 1 | 52.29 | 87.70 | 96.73 | 114.33 | 1068 |
| 59.69 | 6000 | filtered | 4 | 50.08 | 60.64 | 77.34 | 112.38 | 814 |
| 54.78 | 6000 | filtered | 8 | 49.48 | 63.84 | 79.08 | 98.29 | 707 |

At 6000 and eight workers the median of tick 21 fell by 29.1% versus
prior and 13.9% versus ordered. The four per-process medians were
78.2, 80.9, 75.8, 74.9 ms for prior and 54.8, 54.7, 58.9, 54.8 ms
for filtered. The snapshot rose from 0.91 to 5.33 ms but the entity
loop fell from 59.86 to 43.55 ms. Median tick 20 fell from 65.60 to
46.95 ms, tick 22 from 56.86 to 50.97 ms.

The host showed substantial variation. At width one starts and
filtered perform the same work as ordered, yet p95 ranges from 72.50
to 87.70 ms. At 1500 p99 rose at four and eight workers, and p50
rose 0.22 ms at eight. The additional grid and planner are off at
that population. Avoid extrapolating these timings to all worlds.

## Cutoff check and game decision · f07a3cd

Repeat ordered, starts and filtered for three rounds (1200 ticks per
row) at 6000 with four workers, then 4096 with four and eight. Rotate
the three arms by round plus width index and alternate the first two
widths on round two. Use `run_once` with population 4096 directly for
the intermediate size. Every repeat matched its fixture hash.

| Tick 21 | Start | Mode | Workers | p50 | p95 | p99 | Max | >50 ms |
|---:|---:|---|---:|---:|---:|---:|---:|---:|
| 41.60 | 4096 | ordered | 4 | 32.44 | 39.13 | 49.97 | 67.38 | 12 |
| 42.36 | 4096 | ordered | 8 | 32.39 | 38.08 | 42.87 | 57.71 | 3 |
| 37.56 | 4096 | starts | 4 | 32.81 | 39.86 | 49.35 | 52.84 | 9 |
| 34.64 | 4096 | starts | 8 | 31.99 | 37.11 | 41.39 | 47.07 | 0 |
| 38.53 | 4096 | filtered | 4 | 32.67 | 37.26 | 42.46 | 69.24 | 1 |
| 35.34 | 4096 | filtered | 8 | 31.89 | 39.29 | 54.39 | 63.36 | 17 |
| 67.98 | 6000 | ordered | 4 | 52.06 | 61.56 | 69.48 | 92.82 | 872 |
| 59.93 | 6000 | starts | 4 | 51.43 | 59.89 | 70.86 | 87.33 | 828 |
| 62.47 | 6000 | filtered | 4 | 51.30 | 59.34 | 71.19 | 118.48 | 845 |

Use the shared grid, ID index, navigation refreshes and pursuit starts
from 4096 mobs on four or more lanes, with body jobs from eight lanes.
Only enable movement-filtered retries from 6000 mobs on eight or more
lanes. Starts gave a lower tick 21 median and p99 than filtered in both
four-worker trials at 6000. The tradeoff at 4096 was mixed. At eight
workers starts eliminated overruns in this sample while filtered had 17.
At four workers filtered had fewer overruns, but a worse maximum.
These cutoffs are provisional and based on one host. The game still
requires an available pool and no registered native mods, and honors
forced serial ticks. Simpler combat lookups and A* entry reuse do not
depend on helpers.

The final cutoff change selects among measured modes in the game build.
The ordinary build and six game tests passed after that change.
Separately, selecting the matching modes in the release example reproduced
all 16 serial trace checkpoints at 4096 (02582d84e9383b90) and 6000
(23edceb800d4b894). This does not certify full mod parity, frame times
or sustained 20 TPS under the dense workload.
