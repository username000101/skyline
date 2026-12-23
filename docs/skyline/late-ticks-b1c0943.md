# Late factory ticks on 26.4.1

This reanalysis uses the [original measurements](versions-4b107e5-b1c0943.md)
at `4b107e5` and `b1c0943`. Each release has two adaptive eight-worker
processes, with 2,645 measured ticks each after excluding ticks 1–355.
The 50 ms budget is strict. Exactly 50 ms counts as on time.

| Version | Run 1 over | Run 2 over | Same tick over twice | Mean extra ms | Of which creature loop |
|---|---:|---:|---:|---:|---:|
| 26.3 | 18 | 12 | 0 | 15.79 | 13.71 |
| 26.4.1 | 7 | 37 | 0 | 18.30 | 16.93 |

Each difference compares an overrun with the same tick in the other
process of that release. It measures the gap conditional on a slow tick,
not the effect of upgrading. On 26.4.1 the creature loop accounts for
92.5% of that gap. Snapshot and preparation together add 0.14 ms.
The outer mob timer includes the loop, so their times must not be added.

Run 1 missed ticks 361–364, 368, 383 and 949. All 37 misses in run 2
fell between 1090 and 1329 inclusive. Those 37 ticks averaged 53.94 ms
against 33.73 ms in run 1. Dispatch modes agreed on all 44 misses and
throughout the 240-tick interval. Navigation reuse counts also agreed.
The original timing runs did not record individual AI or movement costs.

| 26.4.1 mean ms | 850–1089 | 1090–1329 | 1330–1569 |
|---|---:|---:|---:|
| Eight workers, run 1 | 34.49 | 32.98 | 32.25 |
| Eight workers, run 2 | 34.48 | 42.78 | 33.64 |
| Four workers, run 1 | 34.54 | 33.88 | 32.50 |
| Four workers, run 2 | 35.52 | 34.89 | 34.43 |

The middle interval was selected after observing the spike. Keep all
samples in the release results. These data do not establish a scheduler
regression or identify a cause such as OS preemption.

## Reproduction and follow-up

Use the release procedure with eight workers. For each version separately,
collect the two raw mob JSON objects in run order. From the repository root
use the following with the raw objects in `runs`.

```python
from tools.skyline_soak import budget_profile, check

reference = None
for raw in runs:
    reference = check(raw, 3000, 1, False, reference)
rows = [raw["repeats_detail"][0] for raw in runs]
print(budget_profile(rows, start=356))
```

Repeat attempts from driver checkout `d229e45762` on Windows failed with
`0xC0000005` in both release binaries at 3,000 and 1,350 requested ticks.
No partial timings were included. One preflight identity check failed
transiently. Ten subsequent binary digest checks and three worldgen key
checks per release matched the archived metadata. Investigate process
stability with a crash trace and an ordered control before additional
paired timings. No link between these failures and the original slow
ticks has been established.

### Retry from driver 901fde7a94

The same archived binaries and resource keys matched before and after the
retry. Of two adaptive 26.3 attempts, one completed with the expected hash
`7bbb9c10e2bf1a30`, population and contact counters. Over ticks 356–3000
it recorded 19 misses, mean 30.31 ms, p95 40.93 ms, p99 48.24 ms and
maximum 92.11 ms. Keep this unpaired sample separate from the table.

The other 26.3 attempt and all three adaptive 26.4.1 attempts exited
with `0xC0000005`. A 26.4.1 ordered control with one worker, serial grid
and serial pushes also exited with that code. The failure can occur
without adaptive scheduling. The exit code alone cannot establish
whether these crashes share a cause.

### Last Windows runs before moving hosts

After a memory settings rollback, driver checkout `b77270c7a8` ran the
same archived binaries. Both eight-worker 26.4.1 runs finished with the
expected final state and activity counters. Each missed five ticks after
355. Across 5,290 late ticks the mean was 29.96 ms, p95 38.39 ms, p99
43.68 ms and maximum 90.63 ms. No misses occurred in 1090–1329. The
first 355 ticks contributed another 32 and 2 misses, respectively.

Both 26.3 attempts failed with `0xC0000005`. Repeated reads of unchanged
resource files sometimes returned different bytes. Treat these numbers
as diagnostic only. They do not establish a performance improvement or
identify the failing component. Rebuild and repeat on the new host.

## macOS follow-up

The 44 late misses did not recur. Keep the adaptive scheduler thresholds.
This closes the investigation for this fixture. The original Windows
failures remain unexplained. The host changed and the 26.4.1 Rust sources
and Cargo manifests were unchanged since the release comparison.

| Version | Ticks | Samples | Mean ms | p95 | p99 | Max | Over 50 ms |
|---|---|---:|---:|---:|---:|---:|---:|
| 26.3 | 1–3000 | 6000 | 28.404 | 40.557 | 43.265 | 64.183 | 2 |
| 26.4.1 | 1–3000 | 6000 | 27.734 | 40.322 | 42.860 | 54.979 | 1 |
| 26.3 | 356–3000 | 5290 | 26.796 | 29.314 | 36.803 | 64.183 | 2 |
| 26.4.1 | 356–3000 | 5290 | 26.058 | 29.024 | 36.153 | 40.115 | 0 |
| 26.3 | 1090–1329 | 480 | 27.127 | 28.569 | 29.253 | 30.250 | 0 |
| 26.4.1 | 1090–1329 | 480 | 26.456 | 27.817 | 29.226 | 31.337 | 0 |

The windows overlap. On 26.3 ticks 2314 and 2315 missed only in the first
run. On 26.4.1 tick 209 took 44.445 and 54.979 ms with the same pursuits
dispatch. The creature loop accounted for 9.476 ms of the 10.534 ms gap.
Five additional fresh 26.4.1 processes with the same settings truncated
to 355 ticks took 43.328–44.966 ms on tick 209. Their only miss was
tick 69 at 50.290 ms in the third process. These 1,775 samples are
excluded from the table.

### Reproduction on macOS 26.7.5 x86_64

Use the [release procedure](versions-4b107e5-b1c0943.md#reproduction)
with rustc 1.100.1, separate release builds at `4b107e56a5` and
`11a10e49e2` and eight adaptive workers. Binary SHA-256 prefixes were
`db0fd4d0e9e3` and `229fb4e6b51b`. Before timing, compare one 3,000-tick
26.4.1 ordered run (one worker, serial grid and pushes) with one eight-worker
`verify` run using `audit=True`. All 3,000 trajectory hashes matched.
Exclude these runs from timings. Run the four timed processes sequentially
in 26.3, 26.4.1, 26.4.1, 26.3 order with audit off. Pool the samples by
version and use `skyline_bench.tick_stats` for nearest-rank percentiles.

Every long run matched the corresponding release's final hash and entity
count. All recorded 77,163 crossings, 38,736 meetings and 453 blocked moves.
This benchmark does not include live chunk streaming or a full server tick.
