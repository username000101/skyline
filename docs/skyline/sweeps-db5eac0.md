# Fused snapshot and movement sweeps

**Decision.** Keep both trials in the benchmark. Removing the second pool
dispatch did not produce a repeatable improvement across scenes and lane
counts. With sweep planning, preparation cost increased in every dispatched
pair at 1,500 mobs. The ordered loop did not recover that cost.

## Controls

Windows x64, Ryzen 7 5700G, 16 logical CPUs, rustc 1.100.1, release,
same [resources and isolation](collision-d77eaa1.md). Each comparison
uses a single executable with turn profiling off.

* `72cdd0d` compares server grid construction with grid construction in the
  snapshot scope. SHA-256 `8dbbf49fbf73a516d729a764dbbe2398d68e04158ed6291530f0dc1e648ca957`.
* `db5eac0` compares the fused grid alone with the fused grid plus sweeps.
  SHA-256 `1d39edc48d676d8d4e9fc8412aed6e741c9b6b23abfc179b17cff1c790c31414`.

Use the first two commands at the first revision. Repeat with flat and
fresh filenames. Use the last two at the second revision.

```sh
python3 tools/skyline_bench.py run mobs target/skyline/server.json --scene contacts --workers 1 2 4 8 --runs 4 --serial-grid
python3 tools/skyline_bench.py run mobs target/skyline/fused.json --scene contacts --workers 1 2 4 8 --runs 4
python3 tools/skyline_bench.py run mobs target/skyline/control.json --scene contacts --workers 1 2 4 8 --runs 4
python3 tools/skyline_bench.py run mobs target/skyline/planned.json --scene contacts --workers 1 2 4 8 --runs 4 --sweeps
```

Recorded runs interleaved arms using the [previous rotation](collision-d77eaa1.md),
seed 1234, spawning off, 20 warmup ticks, five 80-tick repeats per process.
Cells show medians over 20 repeat means, control → trial. Prep sums
`creature_snapshot` and `creature_collision_prepare` within each repeat.
Moving work between those spans makes either one misleading on its own.

| Trial | Scene | Lanes | Prep µs | Whole tick ms |
|---|---|---:|---:|---:|
| Fused | contacts | 4 | 379.9 → 393.1 | 10.563 → 11.092 |
| Fused | contacts | 8 | 343.7 → 341.6 | 10.955 → 10.698 |
| Fused | flat | 4 | 383.6 → 378.9 | 10.218 → 10.709 |
| Fused | flat | 8 | 328.9 → 332.1 | 10.191 → 10.137 |
| Sweeps | contacts | 4 | 397.2 → 492.6 | 10.153 → 10.361 |
| Sweeps | contacts | 8 | 335.2 → 417.3 | 10.010 → 10.217 |

Identical paths at one and two lanes varied from −2.94% to +1.57% in
whole-tick medians. Sweep preparation increased by 20.8–28.0% across
the eight dispatched pairs. The ordered loop medians rose from 8.688 to
8.825 ms at four lanes and 8.657 to 8.747 ms at eight lanes.

### Dense check

Six repeat means per arm, trial/control/control/trial, three repeats of
40 ticks after 10 warmup ticks with 6,000 mobs per process. Use the
same isolated release example. For fused trials set
`MOB_TICK_BENCH_SERIAL_GRID=1` only in controls. For sweep trials leave
that variable unset and set `MOB_TICK_BENCH_SWEEPS=1` only in trials.

| Trial | Scene | Lanes | Prep µs | Whole tick ms |
|---|---|---:|---:|---:|
| Fused | contacts | 4 | 1611.9 → 1596.0 | 52.115 → 52.421 |
| Fused | contacts | 8 | 1201.2 → 1236.3 | 49.748 → 50.911 |
| Fused | flat | 4 | 1597.2 → 1625.8 | 49.874 → 50.706 |
| Fused | flat | 8 | 1203.0 → 1207.2 | 47.871 → 47.380 |
| Sweeps | contacts | 4 | 1738.8 → 1893.3 | 54.529 → 53.860 |
| Sweeps | contacts | 8 | 1235.6 → 1425.0 | 51.484 → 51.528 |

## Safety and scope

The worker builds the grid from collected snapshot rows before returning.
The server repairs rows changed by climbing and updates their grid entries.
The optional [sweep planner](../../crates/horizon-client/src/mobs/seen_grid/sweeps.rs)
uses the same pool to test velocity-expanded boxes padded by half a block
against 24–64 potentially solid boxes. A bit represents a solid slot.
At movement time the actual inflated sweep must fit completely inside
the planned region and slot order must match. Every moved or resized
solid re-enters consideration for all later turns, even within one cell.
Rebuilds clear the plans. Exact intersection, collision eligibility,
vehicle checks, block resolution and position writes remain ordered.

Both revisions matched the [earlier fixture digests and contact counts](collision-d77eaa1.md).
The 1,500-mob traces agreed at all 16 checkpoints per scene across one lane,
four with and without the helper, and eight with and without serial override.
Sweeps were consumed 2,323,200 times per dispatched contact configuration
across 1,600 measured ticks. Flat traces had zero uses. These checks cover
selected state and fixture outcomes, with no claim of full vanilla parity.

Next measure the cost of candidate enumeration separately from exact
resolution. The current planner scans every solid for every mover and
adds a counter on each accepted plan. A smaller spatial query may avoid
that work. Keep live collision checks as the reference.
