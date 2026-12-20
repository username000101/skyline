# Skyline optimization inventory

The reference release for this inventory is 26.3 at `110e213`. Keep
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
| Instrumentation | Keep isolated seeded fixtures, serial controls and per-tick hashes. The 64-slot sweep experiment stays benchmark-only. | [Runner](benchmarks.md), [sweeps](sweeps-db5eac0.md), compare identical inputs and build settings |

The [last long comparison](nav-3d3b9a0.md) recorded 148 over-budget
ticks on eight workers versus 385 ordered in 6000 samples, with a higher
p99. Reopen ticks 157–230 before increasing dispatch. The convoy is a
synthetic workload. It does not establish Create compatibility. Chunk
generation and scheduled ticks have [baselines](audit.md) and separate
validation requirements. Seeded terrain, redstone and farm behavior
remain release checks even when no optimized file appears in a diff.
