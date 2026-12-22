# Carrying Skyline across Minecraft releases

## Current development baseline

Merge `a121ee3` promoted 26.4.1 at `5c7f384` to `codex/skyline`.
The local tag `skyline-26.3-baseline` preserves `4b107e5`. Start future
ports from the current development tip. The trial instructions and
intermediate results below describe the historical upgrade.

* The full client loaded 81 chunks on the official 26.4.1 server over
  offline loopback after `7fbdc48`. Ordered, adaptive and verification
  convoy replays agreed at every measured tick on that revision.
* At `b1c0943`, saved biomes survived migration and reopening on copies
  of Vanilla and Skyline worlds. The official server read the transferred
  chest, stairs and repeater. On a partially generated border, 66 new
  ore blocks matched Vanilla by position and type. Fluid, leaf and
  surface comparisons still need matched simulation durations.
* [Release measurements](versions-4b107e5-b1c0943.md) cover 48,000
  timed ticks and 60 chunk generation runs. The merged checkout's resource
  digest matched the candidate. A fresh world and its reopened copy each
  loaded 81 chunks and saved at DataVersion 5141.

Before a public release, verify authenticated play, remaining packet and
command cases, resource consumers, redstone, farms and seeded generation.

## Policy

Keep the last validated version on the main fork branch. Start a fresh
candidate from a recorded, committed Skyline revision. This carries the
optimized Rust code, tests and measurement tools together. Regeneration
updates data-driven outputs. The [Horizon pipeline](../version-ports.md)
does not translate changed Java behavior into equivalent optimized Rust.
Review each proposed change against [the inventory](optimizations.md).

The fork defaults `regen` and `port` to HEAD. Record the base hash and
reuse it on retries. The tool rejects the source checkout, a dirty
candidate or a candidate missing that ancestor. Use a distinct branch
and directory for each release. An ancestor check cannot detect a later
revert. Inspect the base-to-candidate diff too. Never discard work to
retry a generator. Commit fixes first. Keep generated reports and all
game data outside the tracked tree. No publication is part of this flow.

## Carrying optimizations into the next candidate

Use the driver from the source checkout. Set `HORIZON_VERSIONS` to an
absolute private store. Set `OLD` to the current pin, `NEW` to the
target release and `CANDIDATE` to the path printed by regeneration.
Start from a clean, committed Skyline checkout.

The driver verifies pinned client and server jars against `research-lock.json`.
It generates reports under `VERSION/datagen/SERVER_SHA1/reports` in the
private store. A checkout can retain another release's `.local/datagen`
after a branch switch. Run `prepare OLD` again if an older pinned record
points there. On Windows, regeneration also checks existing candidate
report files before reusing them. Keep any local edits and use a fresh
candidate if the reports differ.

```sh
python3 tools/version_port.py port "$NEW" --base HEAD
python3 tools/version_port.py report "$OLD" "$NEW" --worktree "$CANDIDATE"
```

The candidate inherits the fork through Git ancestry. The report combines
Vanilla classes, mapped Rust files, registries, version facts and worldgen
data with the **actual committed diff** from the base to the candidate tip.
This includes manual repairs after regeneration. Renames appear as removal
and addition so a moved optimization is visible even if its new name falls
outside the inventory. Check the implementation when a path changes.
An unchanged path alone cannot prove compatibility.

The default report looks up the worktree and base in `regen.json`. Without
a candidate, it still shows Vanilla matches and labels the missing comparison.
For a separate checkout with no regeneration record, supply both
`--worktree PATH` and `--base OLD_COMMIT`. The two commits must pin the
requested versions and the base must be an ancestor. Regenerate the report
after committing repairs. A generator failure leaves a report and a nonzero
exit code from `port`.

Once target resources are prepared, run individual groups from the plan.
Execution always requires an explicit clean worktree. The report alone
never starts builds or benchmarks.

```sh
python3 tools/version_port.py report "$OLD" "$NEW" --worktree "$CANDIDATE" --run-skyline replay
python3 tools/version_port.py report "$OLD" "$NEW" --worktree "$CANDIDATE" --run-skyline parity chunks
```

* `replay` checks ordered and verifying convoy trajectories. `timing`
  measures adaptive runs separately with audit hashes disabled.
* `contacts` adds pair planning and final pushes. `navigation` splits
  request preparation and route checks. `chunks` checks snapshots on
  1, 4 and 8 workers before measuring. These groups follow matched areas.
* `parity` selects a short first pass by affected area. The broader inferred
  harnesses remain in `report.json` under `skyline.<area>.harnesses`.
  Full target parity, real connections, migration on copies and comparisons
  against the old release remain separate checks.

Each invocation writes to a fresh directory under
`diff-OLD-NEW/skyline/COMMIT/`. The first failed group stops the run.
The Markdown and JSON reports show only the latest matching result per
group for the same base, clean revision, versions and command. Recheck
after local toolchain or resource changes. No group authorizes a merge.

## Reproduce the 26.4.1 trial

Use the Skyline driver at `dd916be` or later, Python 3, Java 25 and
the repository Rust toolchain. Run in an isolated environment following
AGENTS.md. Set `HORIZON_VERSIONS` to an absolute private store, here
`.local/skyline-versions`, and `HORIZON_SHARED_LOCAL` to the absolute
source checkout's `.local`. On Windows the downloaded candidate gets
its own reports and lab files without requiring directory symlinks.
The old version used a separate verified download because the local
game import lacked the server jars expected by the pinned fast path.

```sh
python3 tools/version_port.py prepare 26.3 --download -j 4
python3 tools/version_port.py prepare 26.4.1 -j 4
python3 tools/version_port.py diff 26.3 26.4.1
python3 tools/version_port.py report 26.3 26.4.1
# Create once for a fresh trial. For the existing candidate skip this line.
git worktree add -b codex/skyline-26.4.1 "$CANDIDATE" e1e60a6
python3 tools/version_port.py regen 26.4.1 --base e1e60a6 --worktree "$CANDIDATE"
# Run report even after a nonzero generator result.
python3 tools/version_port.py report 26.3 26.4.1
```

In the version store, `diff-26.3-26.4.1/report.md` lists the review
areas and ranked items. Its `report.json` includes a `skyline` object.
[Rules](../../tools/skyline_port.py) match added, changed, removed and
both ends of moved classes by outer class name or mapped Rust path.
They include inner classes, suggested harnesses and block-state changes
even without matching Java methods. The links are deliberately broad.
A hit requires review. Absence of a hit cannot authorize a merge.
The existing upstream issue ranks are unchanged.

## Candidate record

Base `e1e60a6` on 26.3. Local branch `codex/skyline-26.4.1`.
The 26.4.1 manifest identifies protocol 779, world version 5141,
resource pack 104.0 and data pack 129.0. The comparison found 562
added, 184 removed, 32 moved and 2754 changed classes. All seven
review areas matched. At `bce3c19`, comparing changed paths since
`e1e60a6` with `origin/main...e1e60a6` found two overlaps. The command
tree exporter selection changed in `tools/port_regen.py` and the bench
gained a dedicated stack in `mob_tick_bench.rs`. Neither change alters
the simulation scheduler.

| Revision | Result |
|---|---|
| `c3ca6d3` | Updated the research lock, version constants, packet IDs and entity tracking. Three command generators initially failed. |
| `b5edb6f` | Separated command registration from live parsing. Compared all 2475 paths and node data with the official report excluding permissions and order. The order comes from live registration. Retained dedicated commands absent in the integrated Rust probe. |
| `3dd697b` | Rebased 12 existing packet numbering tables through the two official reports. The 1.21.6 module reuses another table. Kept unknowns unmapped and scoped login renames to clientbound traffic. Checked wire fixture IDs against the target report. |
| `a49606a` | Exported structured suggestions from the registration tree. All 133 paths and provider objects matched the independent data generator report, including three ordered literal lists. |
| `fad079f` | Imported the face-occluding ice tag. Tested cross-block pairs for ice, brittle ice and frosted ice. |
| `56e19b5` | Updated the server exporters for command contexts, world sound sets, fluids, biome containers and health. |
| `8e0c9bf` | Added icicle landings and observed holder-based sound calls. Tested all 1311 blocks and 37,840 states. |
| `da00171` | Registered the new boolean sky occluder attribute used in both overworld dimension types. |
| `0cff2ff` | Read unified water and lava IDs, source, amount and falling flags. Preserve the existing five internal tick kinds. Regenerate block behaviours before running. |
| `308422b` | Recovered the grower name from each tree grower singleton. The removed Java field had disabled sapling growth. |
| `98d70c3` | Moved current and future save test inputs to 5141 and 5142. |
| `4060afe` | Run the mob benchmark with the game thread stack budget to prevent stack overflow on Windows. |
| `6914087` | Resolve terrain fill from the terminal material rule when the legacy default block is absent. |
| `d331dcf` | Decode the linear interpolation axes of all 21 shipped upscale density nodes. |
| `4127d18` | Resolve 42 parrot imitation pairs against the target registry. |
| `647b689` | Apply the strict below-heightmap filter used by nine mushroom placements. |
| `333a59c` | Support large icicles, large dripstone and ice crevasses. |
| `5ae114a` | Normalize structured command arguments to the local dispatcher's parser names and properties before assigning IDs. |
| `3590ef4` | Refresh server status tests and the entity metadata packet fixture (102 in the official report). |
| `2b245c7` | Give the acceptance test the original nonblocking listener, as in production. |
| `bce3c19` | Limit outstanding Windows sends during login configuration and restore the previous timeout on success. |

To reproduce the manual steps on a fresh candidate, apply the
post-generation commits from `b5edb6f` through `bce3c19` in order. The candidate's
`tools/rebase_packet_tables.py` is a one-time migration of 777 tables.
Its output is already committed. Do not apply it to migrated files.
At `a49606a` all six generators reproduced their committed outputs.
The report lists 872 review items, including six rank-one items.
These are triage categories and include the already regenerated version
facts. Neither the item count nor compilation measures gameplay parity.

The 26.3 tooling suite passed 117 tests. On both 26.3 and the protocol
port at `3dd697b`, `cargo test --locked -p horizon-protocol --lib`
passed 794 tests with 20 ignored per version. At `a49606a`, the four
command generator tests passed, as did the public tree and layer checks
and `cargo check --locked -p horizon-client --example mob_tick_bench --features mob-tick-bench`.

## Resource preparation and local parity

The initial server exporter compilation produced 32 errors in nine Java
files. After the fixes above, both exporter groups compiled and
`horizon-prepare` completed. Use the candidate as `--root`, the target
version store's `launcher` as `--minecraft-dir`, its `jars/server.jar`
as `--server-jar` and the verified asset store as `--assets-dir`.
Check the manifest's SHA-1 even if a launcher has the same index number.
The local Prism index 36 had a different digest. Reused 5396 matching
objects, fetched eight language files and imported the panorama, fonts,
two built-in packs and 145 language assets. The optional `sounds` import
validated 5232 files (384.8 MB). Audio playback was disabled during tests.

Run these checks in the candidate with the pinned client and server jars.
Each count is per side. The two comparisons target specific mechanics.

| Command | Result against both Java jars |
|---|---|
| `python3 tools/test_face_visibility_parity.py` | 2,968,378 face masks matched |
| `python3 tools/test_block_landing_parity.py` | 4,179,870 lines of landing events matched |

Also run `python3 tools/test_environment_attribute_modifier_parity.py`
against the client (8911 cases matched). With the target resources,
`cargo test --locked -p horizon-world --lib` passed 805 tests at
`98d70c3` with 271 ignored. This includes the seven growth cases that
failed before the grower fix. At `333a59c` the same suite passed 810
tests with 271 ignored. Check fluid tags, scheduled ticks, mod
lookups and save conversions separately. Retaining the engine's internal
fluid IDs does not establish wire or save compatibility.

The Java command oracle also parsed a six-input smoke corpus, including
`tick rate ` and `tick sprint ` with a trailing space. It returned the
expected literal completions. A Rust comparison is still pending.

## Generation and ordered replay

The feature fixtures at `333a59c` compare final block counts, a spatial
checksum and the next random draw against direct 26.4.1 server placement
with seed 1234. Use stone through Y=63 and origin (0,63,0) for the
crevasse. Add a ceiling from Y=84 and use (0,74,0) for both large
formations. These cases do not establish write order or whole-seed parity.

At `d331dcf`, the fast-profile mob benchmark ran the factory convoy
with seed 1234, spawning disabled, 6000 initial entities, 20 warmup ticks
and 3000 measured ticks. Run twice each with eight workers and indexed
hits, first ordered with a serial grid, then with the verify scheduler.
All four per-tick hash sequences matched. Final hash `7bbb9c10e2bf1a30`,
3988 entities, 77,163 convoy crossings, 38,736 meetings, 453 blocked
and 8997 factory crossings. Private results with binary hashes live in
`.local/convoy-d331dcf/{ordered,verify}.json`. This checks determinism
on that revision. Repeat on the final candidate before comparing timings.

## Local client check

Build the game separately from examples and test targets. Combining
the benchmark and game enabled test-only thread-local block metadata
and the integrated server could not access it. With isolated homes,
an absolute resource path and a fresh scratch game directory, run the
client twice on the same save (use the executable suffix on Windows).

```sh
cargo build --locked --profile fast -p horizon-game --bin horizon-client -j 6
"$CARGO_TARGET_DIR/fast/horizon-client" --offscreen --game-dir "$scratch" \
  --resources "$resources" --world SkylineTrial --seed 1234 --creative \
  --render-distance 3 --width 800 --height 450 --world-frames 40 --timeout-seconds 240
```

Check both exit codes, `saves/SkylineTrial/level.dat` and both logs.
An exit code of zero alone missed a dropped command tree in the first
trial. The resource loader reported 37,840 block states, 1686 items
and 68 biomes. On the `5ae114a` client, change the second invocation
to `--seed 4321` to distinguish loading from creating. The saved seed
remained 1234, level data reported 26.4.1 (5141), time advanced from 5
to 10 and six nonempty region files persisted. Neither run logged
skipped placed features or undecodable packets. All ten
`lan::commands::tests` passed. This exercises the internal codec only.

At `bce3c19`, `cargo test --locked -p horizon-client-lib --lib lan::`
passed 1055 tests with 81 ignored on Windows. The stalled configuration
test previously held a login slot for the full eight-second observation
window. It completed in 1.02 seconds with a one-second limit in isolation.
The rebuilt game passed both launches again at this revision. Seed 1234
persisted with version 5141, seven nonempty region files and time
advancing from 4 to 9. Frame-limited runs can save at different ticks.

## Historical checklist at bce3c19

1. **Resource consumers.** Implement `freezing` (target particle ID 31).
   The ignored `ambient_entity_effect` file has no target registry entry.
   Verify visual and audio behavior and keep existing parity oracles.
2. **Commands.** The LAN consumer still reads only provider names.
   Connect the generated `LITERAL_SUGGESTIONS` table to the protocol
   779 command codec. The target report contains 63 argument types
   versus 62 in the old codec, including split string variants, and five
   suggestion type IDs. Compare names and numeric IDs, then carry
   the values, argument encoding
   and permissions through the LAN codec. Verify integrated and
   dedicated trees, parse behavior and suggestions with live clients.
3. **Protocol, registries and saves.** Check login options and configuration
   commands, payload layouts, both directions and real sessions. Packet
   renumbering alone skips registry migration. There are 958 blocks with
   shifted state IDs, 35,723 → 37,840 states, 1658 changed item defaults,
   one new component type, three new save schemas and nine new fixes.
   Rebuild registry adapters and test upgrades on copies only.
4. **Gameplay and scaling.** Compare against 26.4.1 oracles and seeds,
   including redstone, farms and inter-chunk activity. Compare ordered
   and adaptive results *within* 26.4.1, then repeat the [benchmarks](benchmarks.md)
   on 1, 4 and 8 lanes with the same workload. Capture p95, p99, maximum,
   overruns, first 355 ticks and ticks 157–230. A different target release
   can legitimately change the old hash. No 26.4.1 performance or
   full-world parity result is available yet.
