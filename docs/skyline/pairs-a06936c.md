# Moving contacts across factory seams

## Decision

Keep the parallel broad phase as an adaptive job. On this workload the
extra snapshot work paid for itself in the ordered loop. Scope the result
to this synthetic factory and CPU. Sustained 20 TPS remains open.

[The planner](../../crates/horizon-client/src/mobs/seen_grid/pairs.rs)
expands each snapshot box by velocity clamped to 1.25 blocks per axis
and 0.25 padding. Workers search columns with an extra 1.51 horizontal
margin for the other box, intersect the envelopes and sort by slot.
Lists scanning over 512 entries fall back. The live turn accepts a list
only for a contained query with no dirty tiles. Publishing a box outside
its envelope dirties every 4-block tile it occupies, including both
sides of a seam. Aliases cause extra fallbacks. Oversized updates disable
the plan. Rebuilding the grid invalidates all lists.

The same lists serve ordinary pushes and movement against solid entities
when at least 24 potentially solid slots exist. Only the live turn tests
actual eligibility and applies effects. No 64-target limit applies to this
path. A test covers a moving target at slot 79 across X = −16 and an
unexpected arrival that must take precedence in slot order.

The existing scheduler tests pairs 48 ticks into a 103-tick recheck
interval on shared plans, after the terrain trial. Six of the previous
24 passes must cost at least 25 ms unless pairs are already enabled.
The same ten alternating pairs and six wins over 3% decide a switch.
Ordered execution, unavailable workers and opaque mods keep their gates.

## Reproduction

Clean `a06936c`, runtime `c55b184`, Windows x64, Ryzen 7 5700G, 16 logical
CPUs, Rust 1.100.1, [prepared resources](collision-d77eaa1.md). Release SHA-256
`c7cf150a9c157a7b0a050c1b6ee228cbb80176c1033470aaba08a4e732679b12`.

```sh
python3 tools/skyline_soak.py target/skyline/pairs-audit --audit --workers 8 4 --convoy --compare-pairs
python3 tools/skyline_soak.py target/skyline/pairs-time --workers 8 4 --convoy --compare-pairs
```

The factory starts with 6000 mobs including 120 opposing pairs driven
by velocity across six chunk boundaries through carriage lanes. Seed
1234, spawning off, 20 warmup ticks and two 3000-tick repeats per fresh
process. Run ordered, grid, pairs, adaptive 8, adaptive 4. Then repeat
pairs and grid in reverse using the same two `skyline_bench.run_once`
calls with 8 workers, indexed hits, convoy, scheduler unset and
`pairs=True` then `False`. These arms share the same fused grid with
terrain, body and path jobs off. Ordered uses the serial tick override
and server grid. Timing includes traffic drive and excludes observation.

## Results

Milliseconds, pooled individual ticks and nearest ranks. Verification
is excluded. The two fixed arms include the reverse runs.

| Arm | Ticks | Mean | p50 | p95 | p99 | Max | >50 ms |
|---|---:|---:|---:|---:|---:|---:|---:|
| Ordered | 6000 | 53.27 | 51.75 | 83.71 | 87.62 | 107.04 | 4179 |
| Grid 8 | 12000 | 49.57 | 50.26 | 80.59 | 84.13 | 106.27 | 6254 |
| Pairs 8 | 12000 | 37.60 | 32.72 | 55.11 | 74.14 | 93.20 | 928 |
| Adaptive 8 | 6000 | 38.16 | 33.20 | 56.13 | 72.97 | 85.08 | 535 |
| Adaptive 4 | 6000 | 39.12 | 33.72 | 59.17 | 76.54 | 87.38 | 733 |

Grid and pairs means were 49.69 and 37.67 ms initially, then 49.45 and
37.52 ms in reverse. Snapshot means rose from 0.79 to 1.26 ms while
the creature loop fell from 41.27 to 29.47 ms. Whole tick means fell
24.2%. The four-worker adaptive arm also includes the other scheduled
jobs. Only the fixed eight-worker comparison isolates contact planning.

All audited trajectories agreed with ordered execution. Verification
compared the exact intersecting slot sequence against live queries
24663391 times with forced pairs on shared ticks, 6380609 times with
adaptive 8 and 3122558 with adaptive 4. These counts include empty
queries. All repeats ended at `7bbb9c10e2bf1a30` with 3988 entities.
Each had 77163 driven crossings, 38736 end-of-tick partner overlaps,
453 horizontal collision flags, 8997 assembly crossings, 825424 block
writes, 40 press stops, 8 releases, 14661 cross-chunk stops and 48 steps.
Flags do not identify a particular obstacle. This tests moving blocks
and mobs without rendering, streaming or actual Create rigid bodies.
