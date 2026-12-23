# Background terrain receipt under overload

Keep the independent terrain owner experimental. It removed all missed
arrivals in this fixture, but the short return trip fails terrain equality
and the overloaded runs show a small increase in tick cost.

Revision `eda05a7f30`, macOS x86_64, Rust release, seed 1234, eight workers,
6,000 factory entities, radius six. The [turn route](turns-6ada10f.md)
moves one column every four ticks. The loaded cases pad ticks to at least
52 ms for 256 ticks out of every 512. The clock stays at 20 logical TPS.

A separate thread owns the isolated terrain world and drives the existing
streamer, including decoration and lighting. The tick thread sends the latest
view and reads a shared snapshot of lit columns without waiting for generation.
The test excludes live world edits, persistence, mods, rendering and networking.
An arrival checks the current column on the first tick of entry.

## Paired timings

Two fresh processes per case in forward then reverse order. Each measured
3,000 ticks. Misses and ticks without a lit current column are per run,
identical across repeats. Tick work pools both runs and subtracts measured
padding. Each loaded run deliberately pads 1,536 ticks to at least 52 ms.

| Owner | Load | Misses / 749 | Unlit ticks | Mean ms | p95 ms | p99 ms | Max ms | Work >50 ms / 6000 |
|---|---|---:|---:|---:|---:|---:|---:|---:|
| Server | Ordinary | 0 | 0 | 29.24 | 43.36 | 48.01 | 58.58 | 35 |
| Background | Ordinary | 0 | 0 | 29.53 | 42.65 | 47.16 | 62.15 | 33 |
| Server | Loaded | 43 | 95 | 29.00 | 41.83 | 44.90 | 62.31 | 8 |
| Background | Loaded | 0 | 0 | 29.45 | 42.33 | 46.07 | 70.73 | 17 |

The mailbox measures time from enqueue to receipt. Execution and subsequent
application are outside that interval. Results below pool messages from both
loaded runs. The faster consumer also completed more work before time ran out.

| Result | Server mean ms | Server ≥25 ms / total | Background mean ms | Background ≥25 ms / total |
|---|---:|---:|---:|---:|
| Proto | 26.917 | 15221 / 28122 | 0.012 | 0 / 28276 |
| Decoration | 23.174 | 10301 / 21997 | 0.012 | 0 / 24518 |
| Finish | 22.412 | 8146 / 18153 | 0.012 | 0 / 21098 |
| Light view | 5.549 | 2862 / 24701 | 0.016 | 0 / 48806 |
| Lighting | 11.818 | 8606 / 35875 | 0.013 | 0 / 60171 |

## Correctness and reproduction

```sh
python3 tools/skyline_flight.py target/skyline/pipeline-time-eda05a7 --pipeline
python3 tools/skyline_flight.py target/skyline/pipeline-audit-eda05a7 --pipeline --audit
python3 tools/skyline_flight.py target/skyline/pipeline-settled-eda05a7 --pipeline --ticks 300 --audit
python3 tools/skyline_flight.py target/skyline/pipeline-repeat-eda05a7 --pipeline --ticks 300
```

All four long audit trajectories matched ordered replay on every tick
(final hash `19e352dfde27946f`). All twelve long moving runs agreed on
`57ab1a4b3d598baa` across the final 113 columns. The destination check
drains outstanding jobs outside the measurement and hashes the whole disk
without further streaming updates. It cannot certify terrain left behind.

Both 300-tick commands failed the destination check after the reversal,
centred at (32, 22). Factory hashes agreed (`900a03b5a6174400`). Loaded
server runs produced `05b97d69a62ece72` and all background runs produced
`4740bfd41f7af6df`. Blocks differed in 31 columns and light in (27, 19).
Even the two ordinary timed server runs disagreed on blocks in (30, 18),
(30, 19) and (31, 18), with matching light and 988 evictions each.
The JSON reports retain coordinates and separate block and light hashes.

Next trace the first differing decoration writes, rank reassignment and
eviction/regeneration on this return trip. Require both route lengths to
agree before considering integration with the live server.
