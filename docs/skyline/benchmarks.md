# Running Skyline benchmarks

The [runner](../../tools/skyline_bench.py) uses Python 3.10+ and Cargo.
Run from the repository root. On Windows with uv, replace `python3` with
`uv run --no-project python` or use the Python executable from `uv python find`.

## Long mob runs

Use fresh output directories and prepared resources. Run verification
and timing separately. Both commands compare a forced ordered run with
adaptive runs in fresh processes, with two 3000-tick repeats per process.

```sh
python3 tools/skyline_soak.py target/skyline/geo-audit --audit --workers 8 4
python3 tools/skyline_soak.py target/skyline/geo-time --workers 8 4
```

Defaults are factory, 6000 initial mobs, seed 1234, 20 warmup ticks and
spawning off. Change workload with `--scene`, `--population`, `--ticks`
and `--repeats`. Both modes compare the final hash, population and
contact and machinery counters. Audit also checks every trajectory hash
and enables scheduler verification. See [results and scope](soak-a81f053.md).

Add `--convoy --compare-pairs` for [moving contact trials](pairs-a06936c.md).
The first worker count runs the extra comparisons. The timed grid and
pairs arms hold other optional jobs off. Verification uses scheduler jobs
and rechecks every accepted contact query against current grid contents.

Use `--compare-pushes` with `--convoy` to hold pair planning on and
compare final sweeps on matching repeat and tick numbers. See
[results and limitations](pushes-df01630.md). Timing output lists the
slowest 1% of individual samples and separately ranks tick numbers
exceeding 50 ms in every repeat by their fastest sample. Nested phase
durations overlap. Never add them together.

Use `--convoy --compare-nav` for [navigation batches](nav-b055ac0.md).
The first worker count runs two additional fixed configurations with
pair planning and filtered paths enabled. The runner compares request
and hit counts on each tick and reports reused invalidation decisions.
Add `--audit` to recheck those decisions against the live linear scan.
Use `--split-nav` to include requests alone and checks alone. Each
`nav_phases` row records prediction, request construction and parallel
search wall time in ns, then the candidate count before truncation.
The [paired comparison](nav-3d3b9a0.md) uses the first 355 ticks of
each repeat, including ticks without work.

## Collect and compare

```sh
python3 tools/skyline_bench.py run scaling target/skyline/base.json
python3 tools/skyline_bench.py run ticks target/skyline/queue.json
python3 tools/skyline_bench.py summary target/skyline/queue.json
```

Each `run` command builds the requested locked release example before collection.
Each series defaults to three fresh processes per configuration. Set `--runs N`
to change it. Use a new output filename each time. The runner refuses to
overwrite an existing report. Keep reports outside tracked source directories.

Collect the candidate on the same host after changing the implementation.
Keep the benchmark workload fixed. Use an otherwise idle machine, stable power
settings and repeat in reverse order when results are close.

```sh
python3 tools/skyline_bench.py run scaling target/skyline/candidate.json
python3 tools/skyline_bench.py compare target/skyline/base.json target/skyline/candidate.json
python3 tools/skyline_bench.py compare target/skyline/base.json target/skyline/candidate.json --fail-over 10
```

The table pools all timed samples for a workload and worker count. It shows
the sample count, median and median absolute deviation (MAD) in microseconds.
Speedup divides this report's one-worker median by its current row median.
Delta compares each candidate median to the same row of the base. Positive
values indicate longer execution. Variation across samples includes repeat
noise within a process. These batch statistics do not measure frame tails.

Mob reports also store individual wall times and matching phase spans in
`tick_samples_ns` with `tick_columns`. The timer includes factory movement,
blocks, items, mobs and observations. It excludes warmup, trace hashing,
span collection and reporting. Summary and comparison output give nearest
rank p50, p95, p99, maximum, ticks above 50 ms and the slowest tick's
nested spans. Avoid adding nested spans together. Older reports retain
their batch statistics.

| Exit | Meaning |
|---|---|
| 0 | Valid report or comparison within the requested limit |
| 1 | At least one median slowed by **more than** the explicit percentage limit |
| 2 | Build or run error, invalid data, inconsistent outcomes or incompatible comparison |

Without a threshold, comparisons are informational. A threshold flags a change
for investigation. Short operations are especially sensitive to timer resolution.

## Workloads

| Suite | Unit of one timed sample | Correctness check |
|---|---|---|
| `scaling` | 2,048 synthetic turns or 108,800 noise points, nine samples per row | The [Rust probe](scaling.md) compares every output with its serial reference. |
| `ticks` | Collection or dispatch per step at 0, 10,000 or 500,000 due events | [LevelTicks fixture](audit.md) checks counts and collection order. |
| `mobs` | Mean time per fixture tick over 80 ticks, five repeats per process | Repeat hashes and entity counts must agree across repeats, processes, workers and compared revisions. |
| `chunks` | Time to generate 256 proto chunks or decorate 196 interior centers | A separate untimed run per worker count hashes both snapshots before collecting timings. |

The last two suites require prepared 26.3 resources. The default directory is
`.local/horizon-client/26.3`. Override it with `--resources DIR`.

```sh
python3 tools/skyline_bench.py run mobs target/skyline/mobs.json --workers 1 2 4 8
python3 tools/skyline_bench.py run chunks target/skyline/chunks.json --workers 1 2 4 8
```

Worker lists start at one and increase. The default selects powers of two up
to eight within the host CPU count. Chunks accept higher explicit counts up to
the host count. Each round rotates the starting configuration. Every child
runs in fresh temporary directories with private homes, audio and launcher
updates disabled. The timeout is 15 minutes per benchmark process.

For mobs, parallel mode stays on even at one worker to keep the same RNG
policy. Requested workers are an upper bound. The [active creature loop](parallelism.md)
still visits mobs serially. The fixed fixture has 1,500 initial mobs, spawning
off, seed 1234 and 20 warmup ticks. Its digest covers kind, rounded position
and health. It cannot certify callback order or item ownership.

For [exclusive turn timings](turns-a4d32f4.md), use a separate output file.

```sh
python3 tools/skyline_bench.py run mobs target/skyline/turns.json --turn-profile --workers 1 2 4 8 --runs 4
python3 tools/skyline_bench.py summary target/skyline/turns.json
```

The optional `mob-turn-profile` feature includes the mob fixture. Each
`repeats_detail` entry contains a `turn_profile` object with exclusive
`ns_per_tick` and total `calls` over the repeat. A scope pauses the parent
timer until it returns, including early exits. Use the plain build for
regression numbers. Comparison requires matching instrumentation.

Each phase now includes `samples` with one [exclusive nanoseconds, calls]
pair per tick. Use `summary report.json --turn-ticks 19 20 21 22` for
one-based medians by worker count. `PathSearch` covers Finder::find.
`GridQuery` times candidates and any_in, including callbacks. `Spatial`
times nearby iterator construction. `Sight` times line_of_sight_for.
`Sensors` and `VillagerBrain` refer to villager logic. Profiling on
the ordered thread excludes worker time. Compare plain whole ticks
to assess a transfer of work to the snapshot.

Since [ba8a194](movement-ba8a194.md), six exclusive `Move*` stages
split out `do_move`. The remaining `Travel` timer excludes them. The
summary sums stages within each repeat before taking the median. It
also totals the repeat-level `movement` counters by worker configuration.
Only moves that reached scene resolution contribute to these counters.
Original twelve-phase reports remain readable. Comparing profiles with
different sets of timers is rejected.

With `--turn-profile`, use `--descent reference` to force the original
resolver, `--descent fast` for normal dispatch (default) or `--descent verify`
to check every shortcut against the resolver. Verification runs are excluded
from performance comparisons. The blocked resolution time is part of
`MoveResolve`. See [grounded descents](descent-2360a7a.md).

Use `--serial-grid` to match the game's ordered grid construction. Without
this flag, the mob benchmark tries the [fused grid](sweeps-db5eac0.md)
at 1,024 or more creatures with four or more lanes and no native mods.
The summary adds snapshot and remaining index times within each repeat
before taking the median. It also reports helper builds per measured tick.
Use `--sweeps` with the fused grid and `--scene contacts` to precompute
motion candidates. The hit count measures uses of a valid candidate mask,
including empty masks. It does not count physical impacts. Old grid reports
now show the combined timing too. The original grid-only span remains in JSON.

Use [`--terrain cached`](terrain-ca2dc84.md) to prepare ground movement
masks on snapshot workers. `--terrain verify` runs the scene resolver on
every accepted move and rejects mismatches. Verification samples cannot
enter timing comparisons. `--terrain serial` and `--terrain rebuild`
recompute the same masks every tick on one worker or the tick pool.
All require the fused grid. With the terrain flag omitted, the normal
scene resolver and existing stationary descent shortcut remain active.
Summaries count masks built and moves resolved over measured ticks.

Use `--scene factory` for [moving gates, carriages and beams](factory-125e441.md).
Compare `--serial-grid` (game order), `--terrain cached` (global invalidation)
and `--terrain local` (section invalidation) in separate runs. Use
`--terrain local-verify` to check every accepted displacement against the
scene resolver. The runner excludes verification from timing comparisons.
The factory summary includes actual block writes, assembly crossings,
press stops and releases. The `factory_motion` span includes fixture drive
work and is already included in the whole tick.

Use `--population 1500` (default) or `--population 6000` for the
[tick latency workload](ticks-17d2cfd.md). Add `--bodies parallel` to
batch living environment reads on the fused snapshot pool, or
`--bodies serial` for a single-helper control. Omit the option for live
reads. Use `--bodies verify` for live cross-checks outside timing
comparisons. Batch modes require the fused grid and can be combined
with `--terrain local`.

Use [`--paths parallel`](routes-4c8a88c.md) for speculative ground
routes on snapshot workers. Use `--paths serial` to run the batch on
one helper or omit the option to search on demand. All batch modes
require the fused grid. `--paths verify` recomputes accepted routes
on the cursor and is excluded from timing comparisons. Per-tick
`path_counts` pairs count searches prepared and results used. A result
can be used multiple times. Factory runs since df3ece8 notify the
path cache of moving blocks. Repeat the control when changing versions.

Use [`--paths refresh`](refresh-2c671b7.md) to include active walk
paths and parallelize candidate selection. `refresh-serial` uses one
helper for the expanded batch. `--indexed-hits` independently enables
validated slot lookups during deferred combat. Combine it with
`--paths refresh-verify` to check accepted paths and indexed lookups
against the ordered implementations. `combat_lookups` counts validated
index hits. With `--turn-profile`, inspect `summary FILE --turn-ticks
20 21 22`. Each repeat's `work` rows include ordered `searches`
(calls, heap pops, max pops in one search, ns), `events` (calls, ns)
and `post_ns` by stage. Event handlers are inside dispatch.

Use [`--paths melee`](melee-ae6e508.md) for selected player targets,
ground surface adjustment and running attack retries. Compare with
`--paths refresh` and `--paths melee-serial` using the same index
setting. `--paths melee-verify` checks each reused result against
live A* and also verifies indexed hits when enabled.

The [integrated tick trials](entities-a495c46.md) use `--paths starts`
for starts plus ground refreshes and `--paths filtered` to include
active pursuits with a moving target or an unset previous position.
Use `--paths filtered-verify` to check reuse and exclude those times
from comparisons. Game cutoffs do not constrain explicit benchmark
requests. Select `--indexed-hits` and body preparation independently.

Use [`--scheduler adaptive --indexed-hits`](scheduler-25e028a.md) for
game dispatch, `--scheduler static --indexed-hits` for the previous
cutoffs or `--scheduler verify --indexed-hits` to validate reuse.
These modes own grid, body and path selection. Omit the manual job
options. Each repeat's `dispatch` lists the mode actually used per tick.
The summary counts ticks per mode. Ordered still permits the base
snapshot job. Verification runs are excluded from timing comparisons.

Use `--scene contacts` to exercise [chunk-edge contacts](contacts-c534ac4.md).
The default scene remains `flat`. Comparisons require matching scenes, end
states and contact counts. Only the profiler accepts `--descent`.

```sh
python3 tools/skyline_bench.py run mobs target/skyline/contact-control.json --scene contacts --turn-profile --descent reference --workers 1 2 4 8
python3 tools/skyline_bench.py run mobs target/skyline/contact-fast.json --scene contacts --turn-profile --descent fast --workers 1 2 4 8
python3 tools/skyline_bench.py compare target/skyline/contact-control.json target/skyline/contact-fast.json
```

For chunks, the fixture uses seed 1234, center (0, 0), size 16 and warmup.
Snapshot runs consume temporary disk space. Only hashes persist. A changed
serialization can also change the hash. Inspect differences before attributing
them to terrain. This is a conservative comparison guard, not a requirement
for future Skyline save formats. The timings exclude snapshot writing.

## Report provenance

Versioned JSON keeps the raw records, commit, dirty flag, binary SHA-256,
host and Rust version. The runner checks the recorded host fields, suite,
worker matrix and process count before comparing. For resource suites it also
checks the contents of `facts.json` and the `worldgen` tree. Use identical
remaining assets. A dirty flag means the commit alone cannot reproduce a build.
The binary hash may differ between revisions. Keep the runner and fixture
versions fixed across an experiment.

The original unversioned baselines are readable with `summary` only.

```sh
python3 tools/skyline_bench.py summary docs/skyline/scaling.json
python3 tools/skyline_bench.py summary docs/skyline/level-ticks-dcb5252.json
python3 -m unittest discover -s tests -p test_skyline_bench.py
```
