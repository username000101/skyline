# Turns under controlled overload

Forward ranking did not rescue any of the 43 missed arrivals per loaded
flight. Keep it confined to the benchmark. With ordinary server cadence
the route including turns had no missed arrivals in either timed run.

## Paired timings

Revision `6ada10ff02`, macOS x86_64, Rust release profile, seed 1234.
Each row covers two fresh processes of 3,000 measured ticks with the
6,000-entity factory, eight workers and a separate radius-six moving view.
Arrival counts are **per run** and agreed between runs. Timing columns
pool both runs and subtract only the measured artificial delay.

| Route | Misses / 749 | After 90° / 90 | After 180° / 48 | Mean ms | p99 ms | Work over 50 ms / 6000 |
|---|---:|---:|---:|---:|---:|---:|
| Turns | 0 | 0 | 0 | 28.992 | 45.062 | 7 |
| Overload | 43 | 11 | 0 | 29.226 | 45.076 | 4 |
| Overload + forward rank | 43 | 11 | 0 | 29.099 | 44.986 | 3 |

The view advances one column every four logical ticks (80 blocks/s at
20 TPS). Each cycle runs 32 columns east, 32 along +Z and 32 back along
−Z. Count the first six arrivals after each change of direction. The
turn columns are subsets of the total. The reversal retraces terrain
just visited, so its result need not generalize to a fresh area.

Overload holds the owner thread busy until at least 52 ms from tick start
for 256 ticks, then allows 256 recovery ticks, repeating from tick one.
This models a shortage of time between ticks, not system-wide CPU saturation.
Including the delay, each loaded run exceeded 50 ms on 1,536 ticks by
design. No ticks were skipped. Of the 43 misses, 34 occurred during
pressure and nine during recovery, within the first 25 ticks of a recovery
window. Each loaded run spent 95 ticks in missing or unlit columns.

All four loaded runs missed the exact same arrivals. In 171 of those
172 events the preceding 24 ticks had no between-tick streaming update.
The benchmark ranks generation candidates and queued jobs by the smaller
of their normal rank and one plus squared distance to a point three
columns along the last movement. It adds no tickets and leaves decoration
dependencies intact. Inspect time spent waiting for the owner at generation,
decoration and light boundaries before considering a change to the live game.

## Reproduction

```sh
python3 tools/skyline_flight.py target/skyline/turn-time --stress
python3 tools/skyline_flight.py target/skyline/turn-audit --stress --audit
```

Timed order is turns, loaded, ahead, then reversed. The separate audit
compares an ordered control with three verifying runs. Factory trajectories
matched on every tick, with final hash `19e352dfde27946f` and 77,163
crossings. Audit hashing adds work and its timings are excluded. Audit
misses were 9, 75 and 75 respectively. All nine moving views agreed on
the settled block and light digest `57ab1a4b3d598baa` for the final
113 columns. This check covers the destination disk only. There is no
rendering, disk delivery or network in this fixture.
