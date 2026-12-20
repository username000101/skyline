# Ground navigation under convoy traffic

The [previous run](pushes-df01630.md) identified repeated overruns in
the first 355 ticks. Batching helped the later phase in this experiment.
The early phase and worst stalls remain open.

## Reproduction

Clean revision `b055ac0`, runtime `fe99382`, Ryzen 7 5700G (16 logical
processors), Windows x64, Rust 1.100.1, [resources](collision-d77eaa1.md).
Release executable SHA-256
`aafa05dad36101781838d412b59ae45a3aa782f2c66dc5fbfff6a95e328aadec`.

```sh
python3 tools/skyline_soak.py target/skyline/nav-audit --audit --workers 8 4 --convoy --compare-nav
python3 tools/skyline_soak.py target/skyline/nav-time --workers 8 4 --convoy --compare-nav
```

The [factory convoy](pairs-a06936c.md) starts with 6000 mobs, seed 1234,
spawning off and 20 warmup ticks. Each process runs two 3000-tick repeats.
Timing order was ordered, fixed control, fixed batch, adaptive 8, adaptive 4,
then fixed batch and fixed control again. To repeat the last two processes
on Windows, run this from the repository root with the same executable.

```python
from tools import skyline_bench as b, skyline_soak as s

exe = b.ROOT / "target/release/examples/mob_tick_bench.exe"
reverse = []
for legacy in (False, True):
    raw = b.run_once(exe, "mobs", b.lab.RESOURCES, 8, scene="factory",
                     population=6000, ticks=3000, repeats=2, indexed_hits=True,
                     convoy=True, pairs=True, paths="filtered", legacy_nav=legacy)
    reverse.append(raw["repeats_detail"])
print(s.check_navigation(reverse[1], reverse[0]))
```

Both fixed arms use eight workers and the same parallel A* solver.
`MOB_TICK_BENCH_LEGACY_NAV=1` disables parallel ground request preparation
and reuse of route invalidation decisions together. Adaptive runs can
change jobs during a repeat. Only the fixed comparison isolates this
change. Audit samples are excluded from timing.

## Tick time

Milliseconds, pooled nearest-rank percentiles. The last column counts
ticks strictly over the 50 ms budget.

| Mode | Samples | Mean | p50 | p95 | p99 | Max | Over |
|---|---:|---:|---:|---:|---:|---:|---:|
| Ordered | 6000 | 38.774 | 36.255 | 55.892 | 59.598 | 86.579 | 750 |
| Adaptive 8 | 6000 | 36.269 | 34.442 | 48.862 | 52.902 | 63.091 | 200 |
| Adaptive 4 | 6000 | 36.129 | 33.990 | 49.476 | 54.120 | 88.174 | 255 |
| Fixed control | 12000 | 36.760 | 34.658 | 50.337 | 54.626 | 73.846 | 711 |
| Fixed batch | 12000 | 35.982 | 33.821 | 50.004 | 54.834 | 84.994 | 602 |

Fixed mean time fell 2.1%. The first pair averaged 36.996 and 35.595 ms
for control and batch respectively. The reverse pair averaged 36.524 and
36.369 ms in the same columns. The magnitude varied with run order.
The maximum rose in both pairs and pooled p99 rose by 0.21 ms.

| Mean ms by tick number | 1–355 | 356–3000 | Tick 21 alone |
|---|---:|---:|---:|
| Ordered | 55.803 | 36.488 | 72.200 |
| Adaptive 8 | 48.277 | 34.657 | 55.732 |
| Adaptive 4 | 49.607 | 34.320 | 73.063 |
| Fixed control | 49.865 | 35.001 | 57.388 |
| Fixed batch | 50.261 | 34.065 | 62.653 |

The early fixed mean increased in both pairs. Tick 21 has only four
samples per fixed arm. Separate the two optimizations in a follow-up
before changing thresholds. This synthetic workload cannot establish
sustained 20 TPS in a modded world.

## Behavior checks

Every audited tick matched the previous ordered convoy trajectory for
mob order, identity, kind, position, velocity, health and grounded state.
The fixed audit arms agreed per tick on 66,756 requests and 55,578 hits
in total. Fixed batch reused 2,453,392 invalidation checks across 5940
ticks. Including adaptive 8 and 4, verification compared 4,987,214
decisions with live scans. Reuse counts include negative decisions.
The two timed pairs also matched request and hit counts tick by tick.

All repeats matched the earlier final hash `7bbb9c10e2bf1a30`, population
3988 and fixture counters. These include 77,163 driven crossings, 38,736
meetings, 453 blocked flags, 8997 assembly crossings, 825,424 writes,
40 press stops, 8 releases, 14,661 cross-chunk stops and 48 steps.
The trajectory and counter checks cover only the recorded state.
