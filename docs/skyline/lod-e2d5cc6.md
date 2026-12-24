# LOD planning at chunk boundaries

On 26.4.1 the [release timeline](worldgen-ebf8d7b.md#capturing-the-return)
identified repeated planning at radius 128 even with reduced far detail.
Use the same Ryzen 7 5700G, RX 6800, 16 GiB, Metal, 1280×720 offscreen,
seven workers and seed 1234. These comparisons use the fast profile on
both sides. Do not mix them with release numbers.

## Change and checks

Compare `1e45b9f494` (A) with `e2d5cc6c78` (B) in
[lod.rs](../../crates/horizon-client-render/src/lod.rs). Reserve space from
a similarly sized plan. Level-zero tiles cannot split and unsampled ones
already default to incomplete. Walk the level index directly and evaluate
newly covered columns in the same bottom-up pass. An ancestor contains
its child, so if the child's nearest point lies inside the seam its
ancestor cannot serve as a backdrop. Test this with the plan camera while
keeping live-camera priority and the existing queue order.

All 137 regular LOD tests and all five daily resource tests passed.
The new queue test compares priorities against an explicit parent and
grandparent walk across a negative-coordinate boundary, with stale data
and the camera moving inside the new chunk. Existing incremental selection
checks compare visible tiles against recursive selection.

## Reproduction

Build each revision in its own checkout with the same resources, or keep
a separate copy of A's executable before building B. Pass the corresponding
executable as GAME. Use a fresh directory per command. The runner records
its own HEAD, so identify the game by its digest when reusing builds.

```sh
cargo build --offline --locked --profile fast -p horizon-game -j 6
GAME=target/fast/horizon-client
python3 tools/skyline_view.py target/skyline/trace-B --game "$GAME" --distances 128 128 --lod 2048 --profile
cargo run --offline --locked -p horizon-perf-format --example view_trace -- target/skyline/trace-B/0-128.hzperf
python3 tools/skyline_view.py target/skyline/plain-B1 --game "$GAME" --distances 128 --lod 2048
```

- A SHA-256 `7165ea6df7fb11db94c728a62a7f39cc203a3c4645d7eff4e05d0316b085aeac`
- B SHA-256 `6ef6b1dcc75d2273a0cb5b923ad68b7d75d4ad1c314c08fc281c023222e23f1d`

## Profiled returns

Each immediate return took 16 seconds and crossed 32 boundaries. Times
in ms. Plan and wanted are separate parts of LOD update. Count is the
number of plan rebuilds exceeding 30 ms. Endpoint chunks and active tiles
show that different runs can complete different amounts of background work.

| Run | Plan total | Plan p50 | Plan max | Count | Wanted total | LOD update total | Frame p99 | Chunks | Tiles |
|---|---:|---:|---:|---:|---:|---:|---:|---:|---:|
| A1 | 1706 | 49.35 | 129.11 | 32 | 761 | 3238 | 117.02 | 7103 | 7159 |
| A2 | 1401 | 42.48 | 69.71 | 28 | 558 | 2614 | 101.57 | 7599 | 7715 |
| B1 | 1631 | 50.70 | 74.37 | 31 | 432 | 2580 | 126.66 | 5759 | 6906 |
| B2 | 1178 | 38.53 | 67.43 | 18 | 415 | 2506 | 90.32 | 7222 | 7877 |

Combined over the two returns, time in lod_wanted fell from 1319 to
847 ms (36%). Plan time fell from 3108 to 2809 ms (10%). B1 had the
worst frame p99 and fewest loaded chunks. These small samples leave
substantial uncertainty about frame pacing and throughput.

## Unprofiled flights

Separate fresh worlds in A, B, B, A order. Times in ms, RSS in GiB.
Each return immediately follows its outward leg.

| Run | Leg | p50 | p95 | p99 | Max | >50 | Chunks | Active tiles | RSS |
|---|---|---:|---:|---:|---:|---:|---:|---:|---:|
| A1 | Out | 6.39 | 18.46 | 65.21 | 106.78 | 42 | 3853 | 5151 | 1.78 |
| A1 | Back | 14.43 | 62.33 | 114.57 | 183.28 | 48 | 7083 | 7917 | 2.48 |
| B1 | Out | 5.92 | 26.5 | 55.12 | 141.68 | 29 | 3630 | 5132 | 1.7 |
| B1 | Back | 13.53 | 50.43 | 95.33 | 120.53 | 39 | 6769 | 8315 | 2.4 |
| B2 | Out | 5.75 | 29.21 | 60.32 | 246.5 | 28 | 3584 | 4819 | 1.71 |
| B2 | Back | 11.89 | 46.05 | 86.05 | 128.94 | 36 | 6572 | 7613 | 2.36 |
| A2 | Out | 6.24 | 21.02 | 62.93 | 136.29 | 45 | 3800 | 5207 | 1.78 |
| A2 | Back | 14.38 | 71.53 | 145.16 | 201.77 | 63 | 6674 | 7947 | 2.4 |

Both unprofiled B returns had lower p95 and p99. Frames over 50 ms
fell from 111 to 75 across the two returns. Outbound p95 went up in
both B runs, and B2 had a 246.50 ms frame. Mean return-end chunks fell
from 6878.5 to 6670.5 (3.0%). Near terrain was still loading at every
endpoint. These data do not establish an overall throughput improvement.

Next split lod_plan into tree construction, residency changes, selection
and neighbour invalidation. Repeat on a fixed set of ready tiles and
measure time to a settled view separately. Keep immediate returns to
catch frame spikes while loading. Check outbound tails and near terrain
progress before moving any more work into the background.
