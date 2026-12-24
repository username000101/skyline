# Skyline

Skyline is a performance fork of Horizon. The name acknowledges its origin.
The first target is a smooth flight over a busy factory while new terrain loads
and moving structures cross chunk boundaries. Test small machines as well as
many-core hosts. Keep a working single-worker path.

**World generation and distant terrain.** The [generator and client profiles](worldgen-ebf8d7b.md)
cover structure contention and view expansion. The [LOD comparison](lod-e2d5cc6.md)
tracks planning costs at chunk crossings. The
[development checkpoint](handoff.md#development-checkpoint) lists the
next measurements and where to resume streaming and simulation work. [Fresh checkout](handoff.md#fresh-checkout)
covers resource preparation.

## Evidence so far

[26.3 and 26.4.1 release measurements](versions-4b107e5-b1c0943.md) compare
factory ticks and chunk generation on one, four and eight workers.
The [macOS replay and timings](late-ticks-b1c0943.md#macos-follow-up)
found zero overruns in 5,290 late ticks on 26.4.1. Keep the scheduler
thresholds. [Between-tick streaming](pump-6bb2205.md) kept all 1,498
arrivals ready at 80 blocks/s in paired timings. [Turns under overload](turns-6ada10f.md)
reproduced 43 missed arrivals per run with either queue ranking. The
[background terrain experiment](pipeline-eda05a7.md) removed all 43 misses
but failed terrain equality after a short reversal. Keep it benchmark-only.
[Return replays](return-b1f6124.md) matched both first visits after keeping
evicted terrain and the first decoration ranks. [Ordered departures](fringe-a3afda8.md)
kept overlapping jobs in order and reduced sampled cache data. Tick-end
service recovered the timed server arrivals but exceeded its soft budget.
[Capped receipts and Anvil returns](batches-172f10c.md) passed terrain
replay. A single completion can still exceed the pass budget. The
[streaming follow-up](handoff.md#return-to-streaming) remains open.

Start with the [optimization inventory](optimizations.md) for active
paths, fallbacks and the checks to repeat after a version change.
The [26.4.1 port](version-ports.md) is the development baseline on
`codex/skyline`. The 26.3 reference is tagged `skyline-26.3-baseline`.
The [mod API decision](mod-jobs.md)
keeps ordered Horizon callbacks and adds opt-in compute to the plan.

**Status** — Phase 1 has [resource-backed baselines for mobs and chunks](baseline-e81326b.md).
The [first spatial query experiment](grid-b9aa4e0.md) improved broad queries
in isolation. [Parallel creature preparation](snapshot-6fff0fd.md) reduced
preparation time on four and eight lanes. Whole ticks were slightly slower
on both configurations. The [ordered turn profile](turns-a4d32f4.md) ranks
movement first. The [movement profile](movement-ba8a194.md) attributes
54% of `do_move` to scene resolution on the flat fixture. A [grounded
descent shortcut](descent-2360a7a.md) reduced median fixture tick time.
The [contact fixture](contacts-c534ac4.md) checks solid collisions and
half-block steps across chunk boundaries. [Solid slot filtering](solid-0e4cce5.md)
uses the current grid before reading distant snapshot entries.
The [collision grid experiment](collision-d77eaa1.md) stays in the benchmark.
It slowed preparation at 1,500 mobs and gave mixed tick times at 6,000.
[Fusing the grid with the snapshot and planning movement sweeps](sweeps-db5eac0.md)
preserved fixture outcomes. Neither trial consistently improved whole ticks.
Sweeps remain confined to the benchmark. The later dense tick path
builds the grid alongside the identity index.
[Parallel terrain checks for grounded movement](terrain-ca2dc84.md) reduced
median whole ticks by 1.96–5.08% against the server-grid control on two
static fixtures. [Local invalidation on a moving factory](factory-125e441.md)
cut mask builds by 78–83% relative to global invalidation. Test frame
tails, changing registries and real mod interactions before game use.
[Individual factory ticks and parallel environment checks](ticks-17d2cfd.md)
show fewer dense eight-worker overruns and mixed four-worker results.
The [tick 21 profile and ground pursuit trial](routes-4c8a88c.md)
found a burst of A* requests. The [caller and event profile](refresh-2c671b7.md)
led to parallel navigation refreshes and checked combat lookups.
[Melee pursuit planning](melee-ae6e508.md) reduced
the dense tick 21 peak but produced many unused paths on later ticks.
[Entity tick integration](entities-a495c46.md) enables checked combat
slots in game. The movement filter cut dense preparations by 54.5%.
[Adaptive scheduling](scheduler-25e028a.md) uses the cutoffs for initial
placement and then compares measured work within each dimension.
[Long runs and adaptive terrain](soak-a81f053.md) cover the fixture RNG
fix and verified grounded movement across 3000 ticks. The scheduler now
tests section-local masks between AI trials. [Moving contacts](pairs-a06936c.md)
add a separate parallel search for push and solid candidates, verified on
opposing factory traffic. The older 64-slot sweep mask remains experimental.
[Final pushes and tick tails](pushes-df01630.md) cover early contact
planning on dense levels and per-target impulse application.
[Navigation batches](nav-b055ac0.md) improved mean convoy time mainly
after tick 355. [Separate request and route measurements](nav-3d3b9a0.md)
cover the revised fallback, search splitting and scheduler probes.
Investigate the intermittent creature-loop slowdown on ticks 157–230.
Validate real worlds and other CPUs before widening dispatch.
The [initial audit](audit.md)
and [entity and terrain audit](parallelism.md) cover the inherited paths.
The [benchmark runner](benchmarks.md) collects and compares four suites.
The [scaling probe](scaling.md) and scheduled tick queue run without local game
data. Full-world profiling and ranking of end-to-end costs remain open.
The [Horizon file map](../architecture.md) describes the inherited code.
The designs below are proposals unless identified as decisions.

## Decisions and limits

| Area | Contract | Reject a change if… |
|---|---|---|
| Time | Keep 20 logical ticks per second at normal speed. Reduce work within the 50 ms interval. Decouple input, display and background work. | Simulation speed depends on hardware or frame rate. |
| Technical play | Preserve event order where observable, including redstone, pistons, hoppers, fluids, collisions, spawn caps, random ticks and farm output. | A working contraption breaks, duplicates items unexpectedly or changes timing. |
| Terrain | Match the reference version for a given seed and settings, including structures, decorations and chunk borders. | Worker count, traversal order or task cancellation changes generated content. |
| Presentation | Keep the default appearance and controls familiar. Track input latency as well as frame times. | A speedup silently reduces quality, draw distance or simulated work. |
| Implementation | Permit alternate algorithms, caches, data layouts, heuristics and encodings. Require repeatable observable outcomes for fixed inputs. | A race, stale cache or approximation leaks into gameplay. |

Keep reference RNG draws and numeric behavior wherever they affect these outcomes.
Byte equality of native files or internal state is outside the contract. Preserve
byte checks at boundaries that require exact encodings. Keep existing parity
fixtures. For a historical quirk, record a reproducer, affected builds, practical
use in farms or machinery and migration impact before deciding case by case.
Until decided, preserve the current behavior. Distance alone cannot justify
skipping a loaded farm's simulation.

## Proposed architecture

1. **Schedule by dependencies.** Build on the existing background and tick pools.
   Describe reads, writes, shared counters, RNG and callbacks for each phase.
   A chunk is a spatial index. A task may cover several chunks or part of one.
   Split dense independent work, batch small jobs and measure scheduling overhead.
   Keep blocking I/O off latency-sensitive workers.
2. **Preserve causality.** Compute independent results on immutable inputs.
   Apply effects in logical order, invalidating and recomputing stale results.
   Keep dependent chains ordered within the tick. A single end-of-tick merge
   cannot handle a later operation that must observe an earlier write.
   Assign one owner per moving entity during handoff. Test crossings, collisions,
   unloads and cancellation for missed or duplicate updates.
3. **Bound streaming work.** Track terrain dependencies across neighbors. Prioritize
   visible and approaching chunks, age queued work to avoid starvation, bound
   memory and discard obsolete results by generation. Budget mesh uploads against
   measured frame slack. Track time to visible terrain so deferral cannot hide stalls.
4. **Support demanding mods.** Preserve synchronous Horizon contracts.
   Prototype [owner-validated compute jobs](mod-jobs.md) alongside them.
   Explore local coordinates, spatial indices and
   reusable meshes for moving assemblies. Transform bounds into world space for
   contacts and join interacting groups when needed. Let mods declare access,
   validate it through scoped APIs and retain ordered callbacks for opaque hooks.
   Large airships are a stress scenario. Support for specific third-party mods
   has not been established.
5. **Separate interoperability.** Eventually default to versioned Skyline storage
   and networking. Evaluate section-level reads, incremental writes, crash
   recovery, compression, prioritized streams and deltas against existing paths.
   Choose codecs and transport after measurement. Extend the mod API for storage,
   registries, codecs, generation and session behavior where needed. Move existing
   adapters incrementally into optional **Skyline Bridge** modules for server
   connections and world import. Account for prediction, inventories and collision
   rules. Import into a new destination, retain originals and report unsupported
   data. Consider export and resource packs separately. Seed fidelity remains
   a core requirement even without Bridge.

## Roadmap and exit criteria

The phases track workstreams. Simulation experiments are already in
progress alongside measurement. Current priority order follows.

1. **Generation and distant terrain.** Profile terrain and decoration,
   inspect the existing LOD paths and measure frame times at 16, 32, 64
   and 128 chunks. Preserve seed fidelity and technical play.
2. **Streaming and simulation.** Resume the [open experiments](handoff.md#return-to-streaming)
   before integrating the benchmark terrain owner into the live game.
3. **26.4.1 compatibility.** Extend [port coverage](version-ports.md)
   to authenticated sessions, packet and command parity, technical
   contraptions and seeded world generation at matched tick counts.
4. **Mod prototype.** Measure one bounded assembly query alongside the
   existing API. Keep ordered fallback for unknown listeners until owner
   transfer, cancellation and interference tests pass.
5. **Independence.** Resume native formats and Bridge after the version
   boundary and mod contracts have reproducible coverage.

| Phase | Deliverable | Evidence to advance |
|---|---|---|
| 0 · Audit | Map execution, rendering, mods, storage, licensing and current benchmarks. | Reproducible baseline, ranked measured costs and a selected first experiment. |
| 1 · Measurement | Reuse existing capture and benchmark tools. Add missing workloads and regression checks. | Repeatable on one and many workers with variance and correctness checks. |
| 2 · Streaming | Address measured generation, meshing, allocation and upload stalls. | Better tail frame times at equal quality and comparable terrain availability. |
| 3 · Simulation | Extend independent tick phases and deterministic cross-boundary work. | Lower busy-world MSPT with matching outcomes and no material small-host regression. |
| 4 · Mods | Keep Horizon hooks and add bounded snapshot jobs. | Stress tests for interacting structures, opaque hooks, late jobs and ownership transfer. |
| 5 · Independence | Native formats, Bridge, separate launcher and branding. | Recovery, migration and interoperability tests, independent packaging and reviewed notices. |

Keep changes small and independently revertible. Record tests, hardware,
comparison revision and trade-offs with each optimization. Revisit priorities
when the evidence changes. No target FPS or speedup is promised.
