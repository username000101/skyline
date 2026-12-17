# Mob and chunk baselines · e81326b

Clean release build, Windows x64, Ryzen 7 5700G, 16 logical processors,
rustc 1.100.1, prepared 26.3 resources, seed 1234. The [runner](benchmarks.md)
ran each suite separately. Three processes per configuration, rotating the
starting worker count. Reproduce from the measured revision with fresh output paths.

```sh
python3 tools/skyline_bench.py run chunks target/skyline/chunks-new.json --workers 1 2 4 8
python3 tools/skyline_bench.py run mobs target/skyline/mobs-new.json --workers 1 2 4 8
```

Median ± median absolute deviation in milliseconds. Each generation sample
covers 256 proto chunks and each decoration sample covers 196 interior centers.
Each mob sample averages 80 fixture ticks. Five repeats per process give
15 averages per worker count, with initial population 1,500 and spawning off.

| Requested workers | Proto batch | Decoration batch | Mob fixture per tick | Creature loop per tick, median |
|---:|---:|---:|---:|---:|
| 1 | 897.38 ± 15.14 | 164.39 ± 8.38 | 9.482 ± 0.080 | 8.195 |
| 2 | 618.98 ± 59.83 | 100.90 ± 2.00 | 9.504 ± 0.151 | 8.184 |
| 4 | 375.73 ± 2.38 | 59.57 ± 1.45 | 9.724 ± 0.058 | 8.295 |
| 8 | 238.93 ± 4.32 | 41.44 ± 1.37 | 9.607 ± 0.134 | 8.257 |

**[Chunks](chunks-e81326b.json).** Eight workers gave 3.76× proto throughput
and 3.97× decoration throughput relative to one. Separate checks matched both
terrain and decorated SHA-256 snapshots across all four configurations. This
fixture excludes live streaming, lighting queues, GPU uploads and frame timing.

**[Mobs](mobs-e81326b.json).** All 60 repeats ended with 1,495 mobs and digest
`c86906415f925c1f`. This checks kind, rounded position and health. The
creature loop alone took about 86% of the fixture tick at one and eight workers.
There was no measured speedup. The small difference at eight workers is
comparable to the observed dispersion. The fixture concentrates mobs in a
roughly 113 × 113 block area. Its report does not say how often the planner
formed independent groups or fell back to serial execution.

**Next experiment.** Count [planner outcomes](parallelism.md) and actual
groups per tick for the dense fixture and separated herds at equal population.
Keep the same RNG mode, then compare ownership and crossing events before
changing scheduling. Measure frame tails separately on a live exploration route.
