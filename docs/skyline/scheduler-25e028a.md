# Adaptive entity preparation · 25e028a

The [game scheduler](../../crates/horizon-client/src/game/mobs/creatures/scheduler.rs)
chooses optional snapshot jobs independently for each dimension. The inherited
tick setting still controls pool availability and RNG selection. The server
owns goal selection, gameplay changes and the 20 TPS clock.

## Decisions

* Start with the [measured cutoffs](entities-a495c46.md). Ordered keeps
  the existing snapshot behavior. Starts adds the grid, ID index, ground
  refreshes and pursuit starts. Bodies adds the fluid, fire and eye probes.
  Pursuits also prepares retries for moving melee targets.
* Keep extra jobs off below 2048 mobs or four lanes. Four through seven
  lanes may try Starts. Eight may try all modes. Forced serial, registered
  native mods and unavailable helpers bypass learning. Drop history after
  aborted passes, lane changes or a population change of more than 20%
  relative to the last reset. Losing one mob at 6000 no longer changes
  the schedule on its own.
* Time from before snapshot preparation through return from the borrowed
  tick, including the live work and retention. Normalize by starting mob
  count. This interval excludes deferred event delivery. After 24 ticks
  try a neighboring level for ten pairs, alternating AB and BA. Keep the
  candidate only if it saves more than 3% in at least six pairs. Wait
  103 ticks before another trial to vary the phase relative to periodic
  AI. Try both directions when there are two neighbors.
* An ordered level starts a trial only after six of its last 24
  measured passes consumed at least half the tick budget (25 ms).
  Keep checking during the waiting period so a change of work can
  qualify even without a change of population.
* Back off early after eight consecutive non-trial ticks using fewer
  than one in four prepared paths or body measurements. Zero requests
  do not count as wasted searches. Start another settling window after
  a backoff. Timing and counters can change work placement only.
* These thresholds are engineering choices, not universal hardware limits.
  Trials pay for exploration. The paired test targets typical cost and
  does not guarantee a lower p99. Modes are cumulative, so a body job
  and a pursuit retry cannot be tuned fully independently.

## Correctness

Four scheduling tests in the normal build cover cost reversal at constant population, lane
changes, a single stall, a shrinking population, unused answers and a
reset during exploration. Six combat tests also passed. Verification
used `--scheduler verify --indexed-hits`, 20 warmup ticks, two 80-tick
repeats and trace hashes every ten ticks. One, four, eight and forced
serial at eight lanes agreed at all 16 checkpoints per fixture.

| Scene | Start | Accepted paths at 4 | At 8 | Repeat hash |
|---|---:|---:|---:|---|
| factory | 6000 | 2660 | 9844 | 23edceb800d4b894 |
| factory | 4096 | 1746 | 2964 | 02582d84e9383b90 |
| contacts | 2400 | 0 | 0 | 60869c361052dcab |
| flat | 1500 | 0 | 0 | c86906415f925c1f |

The checked runs compared 17214 accepted routes with ordered A* and
81504 indexed combat slots with a linear scan. Neither the one-worker
nor forced serial runs used any optional jobs. At 4096 on four lanes the two
verified repeats used the grid for 34 and 70 ticks respectively while
retaining the same checkpoints. Verification adds overhead, so these
choices are not timing evidence. Timing with
verification is excluded from all performance comparisons.

## Factory timings

Windows x64, Ryzen 7 5700G, rustc 1.100.1, [26.3 resources](collision-d77eaa1.md).
Release `mob-tick-bench`, seed 1234, spawning disabled, 20 warmup ticks.
Each repeat resets scheduler history. Compare the same executable with
the old static selection and with adaptive dispatch. Both use indexed
hits. The benchmark overrides the inherited setting to enable helpers.

```sh
python3 tools/skyline_bench.py run mobs target/skyline/static.json --scene factory --population 6000 --workers 1 4 8 --runs 4 --scheduler static --indexed-hits
python3 tools/skyline_bench.py run mobs target/skyline/adaptive.json --scene factory --population 6000 --workers 1 4 8 --runs 4 --scheduler adaptive --indexed-hits
python3 tools/skyline_bench.py compare target/skyline/static.json target/skyline/adaptive.json
```

Measured via interleaved `run_once` calls. Rotate [1, 4, 8] left
by the zero-based round, run static first when round plus original
width index is even and adaptive first otherwise. Each row pools
1600 ticks from four processes with five 80-tick repeats each.
Tick 21 is the median of 20 observations. All times in ms.

### First trial · 32c8cef

SHA-256 `0a5b151324adb71abc4cd1294befd477a2c758e7f9fd38a5a10501e52bd59525`.

| Tick 21 | Start | Mode | Workers | p50 | p95 | p99 | Max | >50 ms |
|---:|---:|---|---:|---:|---:|---:|---:|---:|
| 68.65 | 6000 | static | 1 | 52.09 | 62.95 | 73.18 | 94.88 | 1192 |
| 63.00 | 6000 | static | 4 | 52.60 | 63.79 | 75.31 | 88.53 | 1255 |
| 57.27 | 6000 | static | 8 | 51.01 | 60.14 | 75.18 | 90.56 | 1016 |
| 67.48 | 6000 | adaptive | 1 | 51.92 | 70.55 | 83.97 | 129.81 | 1152 |
| 61.40 | 6000 | adaptive | 4 | 52.02 | 62.29 | 74.67 | 95.12 | 1147 |
| 56.30 | 6000 | adaptive | 8 | 50.88 | 60.32 | 73.05 | 106.07 | 1003 |

At eight lanes the median of repeat means changed by −0.22%, less
than variation in the one-worker control. On four lanes the number
of overruns fell but the worst tick rose. At eight lanes the static
policy switched from pursuits to bodies after tick 50. Adaptive kept
pursuits except for ten trial ticks per repeat.

### Why add a pressure check

For long trials use the isolated release example with `--scene flat
--mobs 2400 --warmup 20 --ticks 300 --repeats 1 --spawning off
--seed 1234`, eight workers, `MOB_TICK_BENCH_INDEXED_HITS=1` and
`MOB_TICK_BENCH_SCHEDULER=static` or `adaptive`. Alternate the first
mode across four pairs of fresh processes. Hash `341de7b02504f5c9`.
Before the check the scheduler tried the grid on 120 of 1200 ticks
and prepared zero routes. Static and adaptive p50 were 17.84 and
18.10 ms, p99 were 27.85 and 30.98 ms. Neither exceeded 50 ms.

Do not pool the 300-tick dense trials. Factory at 6000, contacts at
3000 and flat at 4096 produced different final hashes even in
static controls. The archived ae6e508 executable with forced serial
ticks also diverged between repeats by the tick 100 factory and tick
130 contacts checkpoints. The 2400 flat scene matched all 30 trace
checkpoints across two repeats of the archive, static and verified
adaptive runs. The [example](../../crates/horizon-client/examples/mob_tick_bench.rs)
documents long-repeat divergence. This remains unresolved.

### Final trial · 25e028a

SHA-256 `aa719f0b9ca07fc4ea96957396c943cf8e8a88efa0c9d4ff91d5e9275903c028`.

| Tick 21 | Start | Mode | Workers | p50 | p95 | p99 | Max | >50 ms |
|---:|---:|---|---:|---:|---:|---:|---:|---:|
| 71.85 | 6000 | static | 1 | 55.88 | 72.76 | 83.08 | 106.11 | 1375 |
| 64.90 | 6000 | static | 4 | 55.62 | 74.32 | 85.29 | 98.06 | 1373 |
| 62.53 | 6000 | static | 8 | 55.23 | 77.17 | 91.68 | 111.15 | 1285 |
| 72.48 | 6000 | adaptive | 1 | 55.48 | 72.77 | 84.44 | 98.07 | 1376 |
| 63.96 | 6000 | adaptive | 4 | 54.34 | 69.69 | 82.24 | 117.65 | 1221 |
| 61.41 | 6000 | adaptive | 8 | 55.30 | 73.90 | 88.44 | 108.99 | 1229 |

The final factory test used 1364 Starts and 236 Ordered ticks at four
lanes. One of 20 repeats kept Ordered after its trial. At eight lanes
it used 1400 Pursuits and 200 Bodies ticks. The one-lane control stayed
Ordered. The median of repeat means changed +0.94%, −1.59% and −0.16%
at one, four and eight lanes. The four-lane maximum rose from 98.06 to
117.65 ms. The eight-lane p50 was effectively unchanged. Fewer overruns
in both series are encouraging, but neither establishes a general
speedup or sustained 20 TPS. Compare within each series, since even
the unchanged one-lane control drifted between sessions.

All 1200 adaptive ticks on the 2400-mob flat fixture stayed Ordered
after the pressure check. Both modes stayed below the 50 ms budget.

| Mode | p50 | p95 | p99 | Max |
|---|---:|---:|---:|---:|
| Static | 17.03 | 23.26 | 27.02 | 34.30 |
| Adaptive | 17.00 | 22.55 | 28.81 | 34.45 |
