# Final pushes and repeatable tick overruns

## What changed

In the [previous convoy run](pairs-a06936c.md) all 60 slowest adaptive
eight-worker samples occurred by tick 356. The creature loop averaged
66.63 ms of their 76.49 ms. Large levels starting with a shared plan
now try contacts from the first snapshot. Automatic preparation checks
for at least eight rows per occupied column on average. Subsequent
contact trials can turn this off.

After a successful pass the remaining pushes of distinct surviving
entities are independent. Shared processing requires a prepared grid,
at least four lanes, unchanged roster identity, distinct IDs and a
queue indexed by at least 256 target IDs. The server lends only motion
fields. Helpers read the pending lists and add each target's impulses
in order, preserving rounding and sync flags. Retired targets are
discarded at completion. Mid-turn delivery and interrupted passes
keep the existing behavior.

## Reproduction

Runtime and benchmark `df01630`, analysis `a89af0a`. Release SHA-256
`55e7171fb83a5faab9037a3d0a4378e2c37f653490ec756d790c65e1850aa73c`.
Same Windows Ryzen 7 5700G, Rust 1.100.1, [prepared resources](collision-d77eaa1.md)
and [convoy](pairs-a06936c.md). Factory, 6000 initial mobs, seed 1234,
spawning off, 20 warmup ticks, two 3000-tick repeats per process.

```sh
python3 tools/skyline_soak.py target/skyline/impulse-audit --audit --workers 8 4 --convoy --compare-pushes
python3 tools/skyline_soak.py target/skyline/impulse-time --workers 8 4 --convoy --compare-pushes
```

Audit trajectories matched the previous ordered reference in all five
arms. All long runs ended at `7bbb9c10e2bf1a30`, 3988 entities, 77163
driven crossings, 38736 partner overlaps and 453 horizontal collision
flags. These checks cover selected mob state and contact counters.
They cannot certify all hidden state or a real Create installation.

## Timing

Milliseconds, nearest ranks on 6000 ticks per row. The fixed eight-worker
arms both force contact planning with optional AI and terrain jobs off.
Only the final sweep policy differs. The adaptive arms include all jobs.
The last column counts distinct tick numbers above 50 ms in both repeats.

| Arm | Mean | p50 | p95 | p99 | Max | >50 ms | Both |
|---|---:|---:|---:|---:|---:|---:|---:|
| Ordered | 39.56 | 35.31 | 59.92 | 73.62 | 107.80 | 912 | 198 |
| Fixed, serial pushes | 33.45 | 31.37 | 47.22 | 58.71 | 78.72 | 141 | 9 |
| Fixed, shared eligible | 33.78 | 30.99 | 45.62 | 59.72 | 209.86 | 128 | 1 |
| Adaptive 8 | 35.02 | 32.68 | 47.60 | 55.77 | 177.79 | 177 | 18 |
| Adaptive 4 | 34.71 | 32.41 | 47.96 | 55.04 | 198.84 | 187 | 29 |

On the 884 matching ticks where the fixed candidate dispatched, the
final sweep averaged 139.03 µs serial and 122.62 µs shared. Shared won
629 times. The worst fixed tick (991 in repeat two) used a serial
sweep lasting 54.3 µs. The worst adaptive eight-worker tick (2134 in
repeat two) spent 168.49 ms in the creature loop and 43.3 µs on a
serial sweep. Neither spike repeated at the same tick.

For the first 500 ticks repeat the same fixed calls to
`skyline_bench.run_once` with `pairs=True`, `convoy=True`,
`indexed_hits=True`, eight workers, scheduler unset, and toggle
`serial_pushes`. A means eligible and B means serial. Four repeats
per process in order AB yielded 129.59 vs 128.73 µs on 1764 matched
sweeps and 51.81 vs 42.09 ms per tick. Eight fresh one-repeat processes
in order ABBA BAAB yielded 124.00 vs 140.63 µs on 1764 matched sweeps
and 44.08 vs 43.00 ms per tick. All short endpoints were
`59c5db7add9f91c5`.

The small sweep saving varies and does not establish a whole-tick
speedup. Avoid expanding the gate. The host also ran the ordered
control faster than in the previous session. Changes between sessions
cannot isolate the effect of early planning. For adaptive eight workers
the last repeated overrun occurred on tick 355, for four on tick 341.
Prioritize the early creature loop and investigate isolated stalls
separately. Sustained 20 TPS remains open.
