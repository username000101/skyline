# Carrying Skyline across Minecraft releases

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
review areas matched. The files changed in the candidate have no
intersection with the fork changes from main through `110e213`.
This verifies source retention only.

| Revision | Result |
|---|---|
| `c3ca6d3` | Updated the research lock, version constants, packet IDs and entity tracking. Three command generators initially failed. |
| `b5edb6f` | Separated command registration from live parsing. Compared all 2475 paths and node data with the official report excluding permissions and order. The order comes from live registration. Retained dedicated commands absent in the integrated Rust probe. |
| `3dd697b` | Rebased 12 existing packet numbering tables through the two official reports. The 1.21.6 module reuses another table. Kept unknowns unmapped and scoped login renames to clientbound traffic. Checked wire fixture IDs against the target report. |
| `a49606a` | Exported structured suggestions from the registration tree. All 133 paths and provider objects matched the independent data generator report, including three ordered literal lists. |

To reproduce the manual steps on a fresh candidate, apply the three
post-generation commits in order. The candidate's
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

## Remaining release gates

1. **Resource exporters.** The server exporter build reported 32 Java
   errors across eight files. Start with VanillaCommandParseOracle
   (12) and VanillaBlockLandingOracle (9). Then update block behavior,
   heightmaps, player health, gameplay facts, movement registry and
   placement. Inspect `.local/exporters/*/server.log` in the candidate.
   Rebuild resources with the target tools, verify the asset index and
   run the existing parity harnesses without dropping oracles.
2. **Commands.** The LAN consumer still reads only provider names.
   Connect the generated `LITERAL_SUGGESTIONS` table to the protocol
   779 command codec. Carry the values, argument encoding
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
