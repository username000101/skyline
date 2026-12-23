# Keeping decoration work at the moving boundary

Revision `a3afda86b9`, macOS x86_64 release, seed 1234, eight workers,
6,000 factory entities, radius six, 80 blocks/s. This extends the
[return experiment](return-b1f6124.md) in the isolated benchmark only.

## Ordering

A moving view could stop requesting an unfinished decoration job and
encounter it from the opposite direction later. The 300-tick control
(`both`) reversed 36 overlapping first-decoration pairs between the loaded
server and background owner. Their destination digests still matched.

`fringe` queues each move and lets the streamer advance once all departing
decoration centres are complete. The player keeps moving. The check covers
the circular view and the square neighbours required by full columns.
`drain` adds a server pass after simulation and before artificial padding.
The background owner operates independently in both cases.

Both variants passed the short audit. Across four moving long audit runs
and sixteen long timing runs the same 8,632 centres decorated exactly
once, with identical relative order for all overlapping pairs and no
repeated generation requests. Independent jobs may change order. Ordered
factory replay matched every audit tick (final hash `19e352dfde27946f`).
The destination digest was `4eca14435e62347b` at 300 ticks and
`6e65ca17471aeaab` at 3,000. The separate 2,896-tick outbound replay
matched the long return on all 113 columns. These checks cover one seed
and route. They do not establish parity with vanilla on arbitrary routes.

## Cost and timeliness

Each timed suite runs turns, background, loaded, pipeline and the reverse.
Values below cover two loaded server runs per mode, 3,000 ticks each.
Only measured artificial padding is subtracted. Service and wait time
are included. The suites ran sequentially and host load varied.

| Mode | Misses per 749 | Maximum queued moves | Mean ms | p95 ms | p99 ms | Max ms | Work >50 ms / 6000 |
|---|---|---|---:|---:|---:|---:|---:|
| fringe | 51, 55 | 11, 11 | 33.41 | 50.53 | 63.60 | 120.93 | 335 |
| drain | 0, 0 | 1, 1 | 34.21 | 48.95 | 51.93 | 163.60 | 120 |

Ordinary timed server runs and all timed background runs missed zero
arrivals. Average loaded server mailbox wait fell from 27.89 to 10.99 ms
for decoration and 20.40 to 9.46 ms for lighting. The extra pass averaged
1.12 ms per tick. Its 2 ms budget limits starting more work. A call
already running can overrun it, with one observed pass of 20.76 ms.
It only starts with results available and tick work below 49 ms. With
audit overhead the long loaded server still missed 29 arrivals, the
background owner zero. The short loaded audit missed 35 with drain and
36 without. Avoid relying on spare server time alone.

## Cache

Keep the existing 44-column per-axis limit and discard corners beyond
Manhattan distance 48. This covers the tested 32-column reversal and halo.
The largest sample of retained chunk and proto heap data in a loaded
background control (`both`, one 3,000-tick pipeline run) was 65.16 MiB
(1,404 full, 474 partial). With trimming it was 30.92 MiB (606 full,
264 partial) in the matching timed fringe runs. Samples use the existing
heap estimators every eighth view after pruning. They exclude map overhead,
live terrain, traces and worker scratch. This is a sampled cache estimate,
not peak process memory. Longer returns still require persistent storage.

## Reproduction

```sh
for mode in both fringe drain; do
  python3 tools/skyline_flight.py "target/skyline/short-edge-$mode" --pipeline --return-mode "$mode" --ticks 300 --audit
done
python3 tools/skyline_flight.py target/skyline/edge-audit --pipeline --return-mode drain --audit
for mode in fringe drain both; do
  python3 tools/skyline_flight.py "target/skyline/edge-time-$mode" --pipeline --return-mode "$mode"
done
python3 tools/skyline_flight.py target/skyline/edge-first --outbound-of target/skyline/edge-audit/4-pipeline.json
```

The full `both` command includes the single loaded background control used
above. Inspect `flight.return_stats` for the peak sample, maximum queued
moves and held passes. `flight.drain_stats` gives update count, cumulative
and maximum pass nanoseconds. Next isolate individual long updates and
test bounded batches, queue growth and persistence before live integration.
