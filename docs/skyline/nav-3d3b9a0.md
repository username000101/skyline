# Navigation costs and scheduler probes

## Reproduction

The [earlier convoy](nav-b055ac0.md) showed a 0.396 ms increase in the
first 355 ticks with both navigation jobs enabled. Use the same Ryzen
7 5700G, Windows x64, Rust 1.100.1, [resources](collision-d77eaa1.md)
and 6000-mob convoy. The fixture uses seed 1234, 20 warmup ticks,
spawning disabled and two fresh worlds per process. Each fixed run
uses eight workers, contact planning and filtered paths.

```sh
python3 tools/skyline_soak.py target/skyline/split --convoy --split-nav --ticks 355 --workers 8
python3 tools/skyline_soak.py target/skyline/audit --convoy --audit --workers 8 4 --compare-nav
python3 tools/skyline_soak.py target/skyline/time --convoy --workers 8 4 --compare-nav
```

Release SHA-256 values for the instrumented baseline and revised build

* `94abbd0` — `9ff9e199b5243464af53cc8baeb76545165ce194b7da54ab4f0c5f7579d4cf5b`
* `3d3b9a0` (runtime `2847b93`) — `1c2f4632933276b999937da51ae8468177f4e1a41012781d3fa274340b07eef3`

The commands expose the configurations. For the paired early runs use
`skyline_bench.run_once` with the same arguments as the runner. Run old
fixed both, new fixed both, old adaptive, new adaptive, new control,
new requests, new checks, then reverse that order. Pool four repeats
per row (1420 samples). The old executable was saved before rebuilding.
The long timing run uses the runner order. The long audit omitted the
fixed control and also compared with the earlier ordered trajectory.
Audit durations are excluded. Percentiles use nearest ranks.

## First 355 ticks

The first diagnostic series on `94abbd0` ran control, requests, checks,
both and the reverse. Only 21 ticks per repeat reached 128 candidates.
On batches with 128–191 candidates parallel preparation took 49.8 µs
against 56.8 µs in control. Checks lowered mean prediction time from
401 to 300 µs across all ticks. The combined mean tick still rose
from 48.304 to 48.540 ms. These timings motivated reducing repeated
work on the server and balancing the searches.

The revised live fallback computes the route area once per scan and
skips delayed paths immediately. Prediction also hoists the area out
of its linear scan. Worker searches now split down to two requests
instead of eight. Each destination can have a different search cost.
The fixed control includes these common improvements.

The paired series below measures worker stages in µs per tick and
whole ticks in ms. Prediction includes candidate selection and any
speculative route checks. Requests covers input construction. Search
covers the A* batch. Live validation happens later inside the turn.
The fixed switches isolate end-to-end effects including live work.
Stage times overlap server work and cannot be summed into tick costs.

| Mode | Prediction µs | Requests µs | Search µs | Mean ms | p95 | p99 | Max | >50 ms |
|---|---:|---:|---:|---:|---:|---:|---:|---:|
| Old both | 290.55 | 39.78 | 713.58 | 45.769 | 50.145 | 61.423 | 78.290 | 74 |
| Control | 287.40 | 38.84 | 646.08 | 46.159 | 49.910 | 55.833 | 82.999 | 68 |
| Requests only | 288.36 | 37.68 | 644.02 | 45.491 | 48.806 | 51.305 | 56.624 | 43 |
| Checks only | 281.60 | 39.46 | 646.01 | 44.922 | 48.202 | 51.105 | 55.588 | 33 |
| Both | 285.12 | 39.11 | 635.38 | 45.220 | 49.956 | 53.710 | 61.470 | 70 |
| Old adaptive 8 | 293.69 | 31.08 | 647.04 | 43.752 | 47.888 | 59.253 | 71.174 | 26 |
| Adaptive 8 | 297.02 | 32.29 | 619.01 | 43.715 | 48.097 | 51.442 | 64.140 | 24 |

Both fixed pairs improved their mean over the old binary. Checks alone
had the lowest fixed mean. The request job changes only a few µs in
the aggregate, so whole-tick differences cannot all be attributed to
that job. The adaptive mean improved in one order and worsened in the
other. The pooled p99 improved while p95 rose slightly. Pursuit planning
ran on 335 of 355 turns per repeat, up from 325. Timing includes all
runtime changes together.

## Long runs


Two 3000-tick repeats per mode, pooled milliseconds. Early is the
mean for ticks 1–355. Repeated counts tick numbers over 50 ms in
both repeats.

| Mode | Early | Mean | p50 | p95 | p99 | Max | >50 ms | Repeated |
|---|---:|---:|---:|---:|---:|---:|---:|---:|
| Ordered | 50.464 | 35.494 | 33.062 | 50.470 | 54.079 | 101.690 | 385 | 119 |
| Fixed control | 53.412 | 36.557 | 33.920 | 53.146 | 60.019 | 143.095 | 552 | 200 |
| Fixed both | 48.926 | 36.567 | 34.524 | 49.058 | 52.812 | 81.374 | 210 | 39 |
| Adaptive 8 | 48.576 | 35.301 | 33.418 | 47.365 | 62.084 | 79.140 | 148 | 24 |
| Adaptive 4 | 49.295 | 36.281 | 34.203 | 49.578 | 53.678 | 69.287 | 253 | 81 |

The fixed early regression did not recur. Over the whole run the fixed
means were almost identical. Adaptive 8 had the fewest overruns and a
higher p99 than ordered. Its second repeat had 62 ticks above 60 ms,
all between ticks 157 and 230 with pursuit planning enabled. The
creature loop averaged 55.74 ms out of 66.57 ms for those samples.
Only six ticks exceeded 60 ms in the first repeat, at ticks 237–403.
The data does not establish a cause or sustained 20 TPS. Profile that
loop before widening the admission rules.

All audit trajectories matched the ordered run and the earlier
`b055ac0` ordered reference on every tick. The fixed and two adaptive
audits rechecked 5,155,348 route decisions. Fixed timing arms matched
per-tick request and hit counts (66,756 requests and 55,578 hits).
All long runs matched final hash `7bbb9c10e2bf1a30`, population 3988
and the earlier contact and factory counters including 77,163 driven
crossings and 14,661 cross-chunk stops. This covers the measured mob
state and fixture activity only.
