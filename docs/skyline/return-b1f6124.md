# Terrain after a reversal

The isolated [flight fixture](pipeline-eda05a7.md) discarded evicted finals
and partially decorated neighbours. Rebuilding the same column next to
different neighbours changed its blocks. Reassigning unfinished decoration
jobs on each move also let the owner's polling cadence change the order of
overlapping writes. The game has its own persistent saves. This experiment
does not establish a save bug in a live world.

## Four controls

Revision `b1f61244c9`, macOS x86_64, release, seed 1234, eight workers,
6,000 factory entities, radius six, one column per four ticks. The 300-tick
audit ends at (32, 22) on the return leg. Counts compare the loaded server
and loaded background owner in the settled 113-column disk. Repeated jobs
are counts across the entire flight including settlement, server / background.

| Mode | Block differences | Light differences | Repeat generation requests | Repeat decorations |
|---|---:|---:|---:|---:|
| discard | 31 | 1 | 187 / 200 | 114 / 142 |
| restore | 37 | 5 | 0 / 0 | 0 / 0 |
| rank | 5 | 0 | 187 / 200 | 120 / 142 |
| both | 0 | 0 | 0 / 0 | 0 / 0 |

Restore retains full and partial columns within 44 columns on each axis,
including partial writes before the centre's own decoration. Full columns
go through lighting again. Rank appends newly eligible jobs in vanilla
ticket order, with a distance and coordinate tie-break for the fringe.
The default remains discard. All four modes are benchmark-only.

## First visit versus return

The outbound replay in `eeacab95bc` uses the same binary and resources,
stops a fresh background run on the outbound leg at the same tick phase
and drains the view before comparing blocks and light. The measurements
used the Python change before committing it on top of `b1f61244c9`.

* At tick 220 the original and combined modes both yielded
  `4eca14435e62347b`. On return at tick 300 the original background
  run differed in 71 columns for blocks and 12 for light. The combined
  mode matched the first visit in every column.
* At ticks 2896 and 3000 the combined mode yielded `6e65ca17471aeaab`
  at (256, 19). The old return digest `57ab1a4b3d598baa` differed in
  100 block columns and 24 light columns from this first-visit replay.

All four audit and eight timed moving runs with both changes agreed at
each destination. Ordered factory replay matched on every tick, ending
at `900a03b5a6174400` and `19e352dfde27946f` respectively.

## Remaining limits

The two timed 300-tick loaded server runs missed 36 of 74 arrivals each,
up from two with the old fixture. Loaded background runs missed zero.
The 3,000-tick timed runs below subtract measured padding and pool 6,000
ticks per row. The host showed large timing variation, including a 639 ms
tick. Do not infer a production speedup from the timing differences.

| Owner | Load | Misses per run / 749 | p95 ms | p99 ms | Work >50 ms |
|---|---|---:|---:|---:|---:|
| Server | Ordinary | 0, 29 | 48.41 | 60.40 | 246 |
| Background | Ordinary | 0, 0 | 51.48 | 71.87 | 355 |
| Server | Loaded | 79, 50 | 54.34 | 72.20 | 505 |
| Background | Loaded | 0, 0 | 51.62 | 59.66 | 420 |

No column requested generation or decoration twice in these combined runs.
The background owner restored 3,598 full and 1,097 partial columns per
long run. The two loaded server traces still reversed 353 and 205 overlapping
first-decoration pairs relative to the first ordinary server run. A job
can leave the active fringe before it runs and return from another direction.
A pair inversion alone does not imply changed blocks. Test these edges and
measure retained memory and server scheduling latency before integration.
The two disks do not prove whole-route or vanilla parity.

## Reproduction

The first three single-factor controls intentionally fail the destination
gate and retain their raw reports. Run each mode separately.

```sh
for mode in discard restore rank both; do
  python3 tools/skyline_flight.py "target/skyline/short-$mode" --pipeline --ticks 300 --audit --return-mode "$mode"
done
python3 tools/skyline_flight.py target/skyline/paired --pipeline --ticks 300 --return-mode both
python3 tools/skyline_flight.py target/skyline/long --pipeline --audit --return-mode both
python3 tools/skyline_flight.py target/skyline/time --pipeline --return-mode both
for run in short-discard short-both long; do
  python3 tools/skyline_flight.py "target/skyline/first-$run" --outbound-of "target/skyline/$run/4-pipeline.json"
done
```
