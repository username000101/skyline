# Paced factory and flight

This historical fixture only updated once per tick. The server already
processes completed jobs between ticks. See the [cadence comparison](pump-6bb2205.md)
before interpreting misses. With the current driver, append `--pump tick`
to each command below to reproduce this historical cadence.

At `d0d1a96d01` on macOS 26.7.5 x86_64, 26.4.1 sustained the 20 TPS
schedule for most ticks even when the moving view ran ahead of the light
pipeline. At 80 blocks/s both timed runs missed the same 193 of 749
arrivals. On the first 374 arrivals, 80 blocks/s missed 89 and a separate
40 blocks/s run missed zero. This compares the same route prefix.

| Workload | Ticks | Mean ms | p95 | p99 | Max | Over 50 ms | Late finishes | Missed arrivals per run |
|---|---:|---:|---:|---:|---:|---:|---:|---:|
| Factory | 6000 | 27.692 | 40.261 | 42.818 | 49.235 | 0 | 0 | — |
| Factory + 80 blocks/s | 6000 | 28.815 | 41.666 | 44.645 | 53.400 | 2 | 2 | 193 / 749 |
| Factory + 40 blocks/s | 3000 | 28.674 | 41.731 | 44.349 | 51.450 | 1 | 2 | 0 / 374 |

Tick times include one streaming update and factory work. They exclude
sleep, audit hashes and report collection. A late finish includes delay
from the scheduled tick start. The two 80 blocks/s overruns were ticks
21 and 37 in the second run. The streaming update itself averaged 0.218 ms
and peaked at 2.409 ms. Worker time overlaps the tick.

## What the fixture measures

The fixed 6,000-entity factory and a second world share one process.
The second world uses the production Streaming coordinator, VanillaTerrain
and lighting. The radius-six disk at the origin is lit before timing.
The view advances east one chunk every four or eight ticks. At the first
update in each new column we check for a resident, lit chunk. Missing
and present-but-unlit columns both count as misses. Of the 193 misses
at high speed, 159 were ready one tick later, 23 two ticks later and
five three ticks later. Six stayed unready for the entire four-tick visit.

This isolates CPU contention and the coordinator's update cadence.
The fixture does not simulate a moving player in the factory world,
server work between ticks, disk saves, network delivery, meshing or GPU
uploads. A missed arrival does not establish a visible stall in the client.
Compare earlier adoption of completed jobs during idle tick time before
changing worker counts. Track time spent there and the next tick's start
delay to catch costs moved out of the measured tick.

## Reproduce

Use the prepared resources, rustc 1.100.1, release profile, seed 1234,
eight workers and fresh output directories. Each process runs 20 factory
warmup ticks then 3,000 measured ticks. The audit compares ordered control
with verifying flight. Every trajectory sample agreed. All runs finished
with hash `19e352dfde27946f`. Timings exclude audit runs.

```sh
python3 tools/skyline_flight.py target/skyline/flight-audit --audit
python3 tools/skyline_flight.py target/skyline/flight-time
python3 tools/skyline_flight.py target/skyline/flight-slow --period 8
```

The timing command runs control, flight, flight, control in fresh processes.
Pool samples by condition and use nearest ranks. The slow row above uses
one additional flight only, equivalent to the first flight of the final
command. The control and high-speed pair used the same binary.
