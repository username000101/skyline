# Spatial query experiment · b9aa4e0

The [active creature loop](parallelism.md) updates the snapshot after each
turn. [SeenGrid](../../crates/horizon-client/src/mobs/seen_grid.rs) restores
candidate indices to snapshot order before a caller filters them. Every slot
belongs to one column. When more than four lists contribute at least 64
indices in a snapshot of at most 4,096 slots, the new code marks the indices
in a 512-byte stack bitset and enumerates them in ascending order. Other
queries keep their previous merge or sort. The limits bound scratch space
and avoid scanning many words for short lists. They are initial tuning choices.

## Direct measurement

Windows x64, Ryzen 7 5700G, rustc 1.100.1, Cargo release. Compare the grid
from `09824f2` (same runtime as `e81326b`) with `b9aa4e0`. The temporary
standalone driver compiled the actual grid module against horizon-core. It
did not include AI or the remainder of the client. Eight paired processes
alternated execution order. Each timed 11 batches and reported the median.
Below are medians of those process medians, in µs per 1,500 queries.

| Horizontal half-width | Before | After |
|---:|---:|---:|
| 0.5 | 121 | 135 |
| 8 | 709 | 611.5 |
| 16 | 2,122.5 | 1,020.5 |
| 32 | 6,342.5 | 2,205.5 |

To reproduce, start a u32 at 1234. For each of 1,500 positions draw x then z,
updating the state with `s = 1664525*s + 1013904223` modulo 2³² and using
`(s >> 8) * 112 / 16777216 - 56`. Build a grid of boxes with half-width
0.3, y from 64 to 66. For each width query at every position in input order,
reuse one output vector and pass it to `std::hint::black_box`. All four ordered
index checksums matched. Small queries warrant tracking given the slower
0.5 result. This case does not enter the bitset path.

## Whole fixture

Run [Skyline Bench](benchmarks.md) with the same [fixture](baseline-e81326b.md).
Use the original executable matching the archived SHA-256 and the new release
executable. Alternate the pair at each requested worker count, rotate the
starting count on each of three rounds and repeat with the opposite pair order.
The first series had substantial variation. Keep both series. These are medians
of 30 per-repeat means per configuration, in ms per fixture tick.

| Requested workers | Original | Candidate |
|---:|---:|---:|
| 1 | 8.339 | 8.172 |
| 2 | 8.159 | 8.069 |
| 4 | 8.112 | 8.143 |
| 8 | 8.220 | 8.207 |

All 240 repeats matched the baseline digest and end count. The first
one-worker comparison was 33% slower, the reversed comparison 1.7% faster.
The pooled figures cannot establish a reliable overall improvement. The
separate query results support the bounded path for wide searches only.
Measure query width and candidate count distributions in the active loop
before extending it. No change to scheduling, threading or tick rate.
