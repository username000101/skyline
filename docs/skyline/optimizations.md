# Skyline optimization inventory

The current baseline is [26.4.1](version-ports.md). The original
optimization reference is 26.3 at `110e213`. Keep
logical 20 TPS, turn order, RNG draws and externally visible effects.
An optimization can be carried as source without being proven on a new
release. Each row describes what to recheck after a port.

| Area | Live behavior and fallback | Evidence to repeat |
|---|---|---|
| Snapshot and scheduler | Overlap read-only preparation with climb checks. Repair changed rows, keep the server as writer. Small loads, missing helpers and opaque native mods bypass adaptive work. Compare cost at the dimension level. | [Scheduler](scheduler-25e028a.md), [burst probes](nav-3d3b9a0.md), lane changes, aborted passes and ordered replay |
| Spatial queries and contacts | Preserve snapshot order in broad queries. Use density and feedback for contact pairs, validate candidates against current positions, preserve impulse order per target. | [Grid](grid-b9aa4e0.md), [convoy](pairs-a06936c.md), [final pushes](pushes-df01630.md), duplicate IDs, removals and chunk crossings |
| Terrain and movement | Ground descent shortcut and validated section-local masks. Invalidate on relevant edits, fall back on uncertain shapes and movement. | [Descent](descent-2360a7a.md), [factory](factory-125e441.md), [long runs](soak-a81f053.md), step-ups, negative seams and changing blocks |
| Body environment | Prepare independent fluid, eye and fire queries. Keep state mutation and dependent effects ordered. | [Body trials](ticks-17d2cfd.md), fluid heights and exposure on moving boundaries |
| Navigation | Prepare ground requests, split A* work and validate target, terrain, body and limits. Check ordered writes and current route area before reusing a refresh. | [Navigation](nav-3d3b9a0.md), path oracles, 21st tick, first 355 ticks, delayed paths and changed targets |
| Combat | Validate slot identity before indexed lookup. Preserve damage and deferred event order. | [Integration](entities-a495c46.md), live removals, knockback, enchantments and counterattacks |
| World generation | Retain generated terrain, seed and decoration order across worker counts. Forward queue ranking, a separate terrain owner, first-eligible decoration order and in-memory return history are confined to the flight benchmark. | Compare terrain and decoration snapshots before timing. Exercise scheduled ticks and redstone. Run `skyline_flight.py` with `--stress` for ranking and `--pipeline` for completion latency, turns, overload and destination blocks and light. Compare `--return-mode both`, `fringe` and `drain` at 300 and 3000 ticks. Check first-visit terrain, overlapping writes, repeated requests, pending views and retained heap samples. Compare tick-end batches with `--batch 0` and `--batch 8` in drain mode. |
| Storage | Preserve quart samples and the target of biome-only retrogen. Distinguish resolved block palettes from noise biomes. | Check upgrades on copies, reopen, compare ready columns and continue unfinished decoration. Use `--pipeline --return-mode disk --ticks 300 --audit` for isolated Anvil terrain reloads. |
| Network | Preserve negotiated chunk layout across dimensions, including block-resolution biome updates. | Check packet and palette parity, then join an official server and count loaded chunks. |
| Distant terrain | Level-zero leaves have no children. Missing completion entries mean incomplete. A parent inside the near seam cannot supply a backdrop. Queue priorities still use the live camera. | Run the renderer LOD tests including incremental selection, coverage and turn priorities. Compare [view expansion](worldgen-ebf8d7b.md#capturing-the-return), per-crossing plan time, frame tails and visible coverage. |
| Instrumentation | Keep isolated seeded fixtures, serial controls and per-tick hashes. The 64-slot sweep experiment stays benchmark-only. | [Runner](benchmarks.md), [client view expansion and return](../../tools/skyline_view.py) with and without distant terrain, [sweeps](sweeps-db5eac0.md), [paced flight](../../tools/skyline_flight.py) with generation and light, compare identical inputs and build settings |

The [26.4.1 measurements](versions-4b107e5-b1c0943.md) supersede earlier
timings for new work. The [26.3 navigation comparison](nav-3d3b9a0.md) recorded 148 over-budget
ticks on eight workers versus 385 ordered in 6000 samples, with a higher
p99. Reopen ticks 157–230 before increasing dispatch. The convoy is a
synthetic workload. It does not establish Create compatibility. Chunk
generation and scheduled ticks have [baselines](audit.md) and separate
validation requirements. Seeded terrain, redstone and farm behavior
remain release checks even when no optimized file appears in a diff.
