# Resuming Skyline

Use `codex/skyline` for Java 26.4.1 (protocol 779, DataVersion 5141).
The 26.4.1 candidate and resource worktrees are merged. The local
lightweight tag `skyline-26.3-baseline` points to
`4b107e56a5d648d29da4e32f4e4c7061d579ec24`. If absent after cloning,
recreate it with `git tag skyline-26.3-baseline 4b107e56a5`.

## Development checkpoint

We checked the playable build at `0544ae488b` (26.4.1). The macOS x86_64
release client opened a creative overworld with seed 1234 on an RX 6800
using Metal, seven workers and `HORIZON_PARALLEL_TICK=1`. The client accepted
player input. This was a manual smoke test. There is no paired Horizon
versus Skyline FPS result from that session.

The run started at render distance 10 and changed to 128, with simulation
distance 12. [IntegratedServer follow_distances](../../crates/horizon-client/src/game/world/integrated.rs)
also sets the streaming radius to the render distance. A circular footprint
grows from 317 to 51,433 columns before margins. That is a geometry estimate.
Actual generation, residency, LOD coverage and frame cost need measurement.

### Start with world generation

1. Reproduce the isolated baseline on the current host with prepared
   resources and a fresh output path.

   ```sh
   python3 tools/skyline_bench.py run chunks target/skyline/worldgen-baseline.json --workers 1 4 8
   ```

   The [historical release comparison](versions-4b107e5-b1c0943.md#chunk-generation)
   on a Ryzen 7 5700G measured 212.21 ms for 256 terrain columns and
   39.98 ms for 196 interior decoration centres at eight workers.
   These are batch medians. Lighting, mesh construction and GPU upload
   were outside those timers.
2. Profile the [generator](../../crates/horizon-world/src/worldgen.rs)
   and [terrain adapter](../../crates/horizon-client/src/vanillagen.rs).
   Separate density and noise evaluation, biomes, structures, carving and
   decoration. Trace which work the [LOD source](../../crates/horizon-client/src/vanillagen/lod.rs)
   and [LOD scheduler](../../crates/horizon-client-render/src/lod.rs)
   already avoid. Choose the first optimization from measured costs.
   SIMD, reuse of intermediate samples and GPU generation remain ideas.
3. Compare fresh exploration and a warm return at 16, 32, 64 and 128
   chunks on the same route, seed, resolution, simulation distance and
   frame settings. Record the revision, hardware, available memory,
   worker count, frame and tick p50/p95/p99/max, terrain ready on arrival,
   memory, meshing and upload times. Check seeded terrain and decoration
   across worker counts before timing. Use the isolation rules in
   [AGENTS.md](../../AGENTS.md) for all game runs.

### Return to streaming

The [optimization inventory](optimizations.md) separates live paths from
experiments. Background ownership, return history, ordered view departures
and bounded tick-end receipts remain in the flight fixture. No live save
or mod integration was enabled.

* [Ordered departures](fringe-a3afda8.md) preserved overlapping write
  order and reduced the largest sampled retained chunk and proto data
  from 65.16 to 30.92 MiB on the reversal route. This excludes the rest
  of the process. Background arrivals stayed ready in the timed runs.
* [Latest reproduction commands and traces](batches-172f10c.md#reproduction)
  target `172f10cdca`. The 300- and 3,000-tick checks covered 1,282 and
  8,632 decoration centres. The long disk replay matched the first visit
  on 113 columns. The fresh Anvil reader checked blocks, biome cells and
  light. Full restarts, saved entities, player state and mods remain open.
* Resume at [Streaming::plan_update](../../crates/horizon-client-render/src/streaming.rs)
  and [bench_batch](../../crates/horizon-client-render/src/streaming/flight_return.rs).
  In the 7.602 ms pass at tick index 764, a single-result update spent
  5.823 ms in planning. Separate thread CPU and wall time, tag completion
  types, then split result application, relighting edits and unload planning.
  Keep the cap optional. Host load varied and eight results did not guarantee
  the 2 ms budget. Bound pending view growth without losing ordered moves.
  Repeat the [first-visit and reversal checks](return-b1f6124.md) on more
  seeds and routes before live integration.

### Return to entity simulation

The live work covers adaptive preparation, collision queries, movement,
navigation and combat. The [macOS follow-up](late-ticks-b1c0943.md#macos-follow-up)
found zero overruns in 5,290 late ticks and matching ordered and parallel
trajectories for 3,000 ticks. Keep the current scheduler thresholds.
If the early slowdown returns, isolate ticks 157–230 in the creature loop
and compare [path preparation and validation](nav-3d3b9a0.md). Use the
convoy commands below. The synthetic factory does not establish Create
compatibility or full-server timing.

## Fresh checkout

1. Follow [native build prerequisites](../native-client.md) and install
   Python 3 and JDK 25. Run `git config core.hooksPath .githooks`.
2. Regenerate resources from the pinned release. Leave the old machine's
   `target/`, `.local/`, worktree metadata and Python caches behind.
   The version store contains absolute paths. Use a fresh private
   `HORIZON_VERSIONS` for [future ports](version-ports.md).
3. From the repository root, set `MC_DIR` to a launcher directory with
   the pinned client and assets, and `SERVER_JAR` to the official 26.4.1
   server jar. See [import options](../native-client.md) for split Prism
   layouts. The asset index number alone did not identify the right file
   on the previous host.

```sh
cargo run --locked --release -p horizon-prepare -- --root "$PWD" --prepare --minecraft-dir "$MC_DIR" --server-jar "$SERVER_JAR"
python3 -m unittest tests.test_skyline_bench tests.test_skyline_port tests.test_version_port tests.test_port_regen tests.test_port_report tests.test_port_harness tests.test_port_publish
```

## First measurements

Start with a clean checkout. Use fresh output directories for each run.
Check ordered and parallel trajectories before timing. The second command
disables per-tick audit hashing and includes an ordered control.

```sh
python3 tools/skyline_soak.py target/skyline/new-host-audit --convoy --workers 8 4 1 --audit
python3 tools/skyline_soak.py target/skyline/new-host-timing --convoy --workers 8
```

For a version comparison, prepare 26.3 separately in a detached worktree
at the baseline tag. Follow the [paired release procedure](versions-4b107e5-b1c0943.md)
on the same host. Compare ticks 1–355 and 356–3000 separately. Keep the
1090–1329 interval as a diagnostic. Check the [late tick results](late-ticks-b1c0943.md)
before changing scheduler thresholds. If a crash recurs, capture a stack
trace and the exact binary revision. Continue from the
[development checkpoint](#development-checkpoint) once replay passes.
