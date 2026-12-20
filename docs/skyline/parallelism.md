# Entity and terrain audit

Source base `923cee8`. This is a static trace of the runtime and benchmark
paths. The [component measurements](scaling.md) are separate from live profiles.

## Entities

**Correction after tracing the benchmark build.** The active
[creature tick](../../crates/horizon-client/src/game/mobs/creatures/mod.rs)
calls [tick_borrowed_creatures](../../crates/horizon-client/src/game/mobs/creatures/borrowed_tick.rs).
It walks a cursor in snapshot order, publishes each changed entry and updates
the spatial index before later turns. It can pause for callbacks and rebuild
views. Worker settings do not dispatch these turns to independent groups.

As of [6fff0fd](snapshot-6fff0fd.md), the server can check climbing while
tick helpers build the initial ordered snapshot. All writes and repairs
finish before the cursor starts. The turn dependencies below still apply.

The [first grid experiment](collision-d77eaa1.md) used a second join.
The [fused experiment](sweeps-db5eac0.md) builds the grid on a snapshot
worker after the ordered collection finishes, in the same scope as climbing.
The caller repairs changed slots and builds the remaining indexes. Optional
movement sweeps use conservative candidate sets. Turns see immediate
grid updates and callback repairs remain ordered.

The [initial game dispatch](entities-a495c46.md) builds both grid and ID index
in the shared snapshot scope from 4096 mobs with four or more lanes.
The existing no-mod and helper availability checks apply. The ordered
fallback builds both indexes on the server. Dense jobs include pursuit
starts and ground refreshes, plus body measurements from eight lanes.
From 6000 mobs with at least eight lanes, also predict retries for
moving targets. No job advances a goal or consumes random numbers.

[Adaptive scheduling](scheduler-25e028a.md) uses those thresholds on
cold start. Each dimension compares adjacent modes over paired ticks
and backs off if prepared work goes unused. The outer parallel tick
setting, helper availability and mod gates retain priority. A scheduling
trial cannot change the logical tick rate or choose an RNG stream.

The [terrain experiment](terrain-ca2dc84.md) divides immutable floor and
clearance checks by chunk and feet height within the snapshot scope.
Workers write separate masks. The server checks the live sweep, world
change cursor, border and entity contacts before accepting a result.
The global control invalidates every mask on any chunk mutation.
[Local mode](factory-125e441.md) checks section identity for each cached
chunk and feet height, including mid-turn writes. The [scheduler](soak-a81f053.md)
can try local masks while holding the AI plan fixed. A pass builds at most
`max(64, rows / 8)` new masks. An incomplete sweep uses the ordered resolver.
The grid belongs to one game with a fixed collision registry.

[Moving entity contacts](pairs-a06936c.md) use a separate trial later in
the same interval. Workers find potential intersections for each slot.
The ordered turn checks actual boxes and publishes movement, including
resizes within a cell. Escaping a predicted envelope marks the destination
tiles for live queries until the next rebuild. Damage, passenger and team
rules, push caps, RNG and impulses due before a turn stay on the server.
Large initial shared plans start with contacts enabled. Automatic contact
planning requires eight rows per occupied grid column on average.

[Final pushes](pushes-df01630.md) can share the tick pool after retention.
The owner touches the roster and lends disjoint velocity and sync fields.
All additions to one target preserve event order. A resumed roster,
ambiguous IDs, unavailable grid, small queue or interrupted pass retains
the existing ordered or deferred delivery semantics.

The [living environment trial](ticks-17d2cfd.md) uses the same snapshot
scope to batch water and lava depths, eye immersion, fire contact and
clearance in air. Indexed Rayon ranges preserve mob order. The server
checks the slot, ID, bounds, eye height and world mutation cursor before
reuse. Mounts, hooks and stale inputs use live queries. Recheck geometry
after possible teleports and use full suffocation checks for non-air.
Currents, damage, particles, RNG, AI and publication stay ordered.

[Parallel ground pursuits](routes-4c8a88c.md) run independent walk
searches for idle mobs with a known target and an eligible melee goal.
The selector timer is a scheduling hint. Only a matching live request
can use a prepared path. Flying start draws and opaque hooks stay on
the server. The shared block path cache requires update notifications.
Reordering queries around raw writes can expose stale entries even if
the world did not change during the worker pass.

The [refresh experiment](refresh-2c671b7.md) also considers active
walk paths. Workers select candidates from immutable state and run
independent searches. After the strict 20-tick cooldown, pending or
delayed recomputations qualify directly. Up to 512 block writes can
also predict a refresh. This limit affects speculation only. Eligible
pursuits take priority. Preserve input order for the 1024-candidate
cap. The server checks the terrain cursor, body, destination, horizontal
step cost and search limits before reuse. A miss runs the usual search.
Selector decisions, RNG and navigation updates remain ordered. Deferred
combat reuses the tick ID index with live slot validation.

[Batched navigation](nav-b055ac0.md) prepares ground search inputs in
parallel from 128 candidates. For 32 to 512 writes, workers also save
the route invalidation decision. A sorted copy narrows the X range
before the exact 3D test. Reuse requires the same ordered list of live
collision changes and the same route midpoint and radius at the mob's
turn. A mismatch falls back to the ordered scan. Verification repeats
that scan for both positive and negative decisions.

The [revised scheduler](nav-3d3b9a0.md) defers one downward trial
from Pursuits or Starts by 103 ticks when six of the last eight passes
each took at least 25 ms and used at least 75% of 32 or more requests.
The next probe remains mandatory under sustained load. Wasted-work
backoff and independent terrain and contact trials still apply.

[Melee planning](melee-ae6e508.md) also handles a running pursuit when
its timer is at most one, including reduced selector turns. A player
position on the snapshot is only a prediction. Target selection,
visibility tests, retry draws, attack cooldowns and strikes stay ordered.
The same ground search maps airborne goals to the surface in both paths.

The [client manifest](../../crates/horizon-client/Cargo.toml) marks
`upstream-parallel-mobs` as source retention only, incompatible with typed
residency. The benchmark enables `mob-tick-bench`. The island design in items
1–4 below is reference material only. Its thresholds, counters and RNG scheme
cannot explain the observed timings. Do not enable it as a shortcut.

1. [Islands::plan and islands_why](../../crates/horizon-client/src/game/creatures/mob_islands.rs)
   require at least two lanes, 256 mobs and 256 ticking mobs. A native mod,
   hooked build, seed replay, mod effect, certain between-turn doses or
   unbounded reach can force ordered execution. Planning also has a work limit.
2. The planner groups conservative reach boxes by 16-block columns. Perception,
   village claims, explicit links and raids join groups across columns. A
   component with **more than 75%** of ticking mobs rejects the parallel plan.
   The heaviest remaining islands go first to the lightest group. Weight counts
   ticking mobs, so unequal AI costs can still leave one long-running group.
3. Up to eight lanes, capped by hardware, process sorted members. The server
   runs one group. `run_threads` starts scoped OS threads for the others on each
   grouped pass. This differs from reusable helpers used by
   [parallel maps](../../crates/horizon-client/src/parallel.rs). A foreign read of
   a later mob uses its frozen state. An earlier mob must publish before the
   reader can continue. A pool that parks all workers waiting for unscheduled
   predecessors can deadlock. Preserve progress and unwind guards in any trial.
4. [Group turns](../../crates/horizon-client/src/game/creatures/mob_group.rs)
   use per-turn level RNG derived from ID and game time with parallel mode on.
   Villagers have a separate policy too. [OrderedDraws](../../crates/horizon-core/src/random/ordered.rs)
   tracks progress even without shared draws. Do not attribute all waiting to
   RNG. Compare forced-on with one worker against forced-on with more workers.
   Compare off separately for gameplay effects. Verify mode repeats supported
   grouped work on a serial copy and logs discrepancies. Inspect the logs.
5. [Dropped items](../../crates/horizon-client/src/game/entities/ahead.rs)
   precompute moves on copies with a 256-item threshold, then validate them
   during ordered merges. Remote play, a listening round or any native mod
   disables this path. [Boats](../../crates/horizon-client/src/game/entities/boats/mod.rs)
   have their own ordered loop with rider authority and removal checks.

**Moving assemblies.** [EntitySections](../../crates/horizon-client/src/game/modding/entity_sections.rs)
observes committed position writes. With listeners, a move out and back produces
two transitions, even inside one tick. Track section Y too. A single final
position hash would miss both. Test simultaneous crossings at negative and
positive boundaries, teleport, removal and nested callbacks. Compare ordered
records of tick, entity, old section and new section, plus inventory and final
ownership. First measure a no-mod control, inert native mod and listener on the
same route. Keep callbacks ordered unless the API can prove independence.

Measure the active loop's preparation, spatial lookups and ordered publication
separately. Compare separated groups with one dense group at equal population.

## Streaming

**First investigation — separate worker capacity from dependency stalls.**
[Streaming](../../crates/horizon-client-render/src/streaming.rs) limits each
streamer to the shared pool size. GenerationScan merges overlapping player
rows, reuses a ranked plan and filters loaded, pending and failed coordinates.
An out-of-range completion can still consume worker time before being dropped.

| Stage | Admission in the inspected path | What to record |
|---|---|---|
| Load or generate | 3 × workers × scale | Disk hits, generated protos, stale results and oldest queued age |
| Decorate | 2 × workers × scale | Ready centres, blocked predecessors, missing neighbors and time waiting |
| Light | 4 × workers × scale | Neighbor readiness and completion bursts |
| Mesh | 32 × workers less meshing and upload backlog | Completed bytes, backlog, time until visible and frame tails |

Scale follows the rounded update gap in periods, clamped to 1–8. These are
in-flight limits, not dedicated threads. Increasing scale after a long gap can
admit more work. Measure whether that helps catch up or increases backlog.

Decoration respects ranked dependencies and reserves a 3×3 neighborhood.
Already finished neighbors can require snapshots. [Vanilla generation](../../crates/horizon-client/src/vanillagen.rs)
prepares nine protos for the worker and handles saved biome cells. Retain the
ordering across cancellation, reloads and boundaries. Use [job totals](../../crates/horizon-client-render/src/streaming/job_stats.rs)
and [queue counts](../../crates/horizon-client-render/src/streaming/queue_census.rs)
alongside timestamps. Summed worker durations cannot establish wall-clock delay.

Run the same route cold, warm and with a reversal. Keep seed, settings and
distance fixed. Compare terrain, biomes and structures at identical coordinates,
including border columns. Reject shorter frames purchased by delaying visibility.

## Existing seams and decision

[Chunk storage](../../crates/horizon-chunk-store/src/lib.rs) accepts opaque
records above a VFS. Encoding and compression are separate concerns. The
[protocol adapter](../../crates/horizon-protocol/src/adapter.rs) already maps
versions and connection states. Neither proves replaceability through a mod.
Keep Bridge work separate from these measurements.

Prioritize the active loop and blocked decoration time before changing
lane counts or queues. See the [resource-backed baseline](baseline-e81326b.md).
