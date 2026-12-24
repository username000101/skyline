# Tick-end receipts and Anvil return flights

Revision `172f10cdca`, macOS x86_64 release, eight workers, seed 1234.
The [fringe experiment](fringe-a3afda8.md) uses 6,000 factory entities
and a separate terrain view moving at 80 blocks/s. Changes are confined
to the benchmark. Keep the optional cap disabled by default.

## Time spent in the extra pass

`--batch 8` accepts up to eight completions per streaming update in the
server's extra pass, counting already deferred work first. Older messages
stay ahead of new arrivals. Multiple updates can fit into one pass.
The ordinary tick, between-tick service, background owner and destination
drain keep their previous receipt policy.

Two ordinary and two loaded server runs per configuration, 3,000 ticks
each. Percentiles use passes with at least one update. The 2 ms limit
controls starting more work. It allows a wait or update to finish later.

| Cap | Passes | Largest batch | p99 ms | Maximum ms | >2 ms | >3 ms |
|---|---:|---:|---:|---:|---:|---:|
| Unlimited | 3,216 | 34 | 2.099 | 2.942 | 2,706 | 0 |
| 8 | 6,931 | 8 | 2.110 | 7.602 | 5,962 | 3 |

The slowest unlimited pass spent 2.471 ms in waits, including one
1.909 ms wait. The slowest capped pass (loaded, tick index 764) received
26 results over ten updates. Its slowest update received one result and
spent 5.823 ms in `plan_update` out of 5.841 ms. The two other capped
passes above 3 ms also peaked on one-result updates, spending 3.988 and
2.709 ms in planning. This includes applying completions, relighting edits
and planning unloads. Wall time alone cannot distinguish work from thread
descheduling. The earlier 20.76 ms outlier did not recur.

Host load changed sharply. The two unlimited loaded runs had median work
of 28.9 and 91.1 ms after subtracting artificial padding, with 0 and 85
misses. With the cap, medians were 33.0 and 33.6 ms and both missed zero.
The ordinary capped server missed 98 then zero. Background owners missed
zero throughout. Do not infer a speedup or a reliable time bound from
these sequential suites.

## Persistent terrain

Disk mode uses an isolated Anvil SaveDir and the Persistent generator.
Full evictions go to the writer, partial columns follow normal proto saves.
Repeated requests are expected when reloading. Duplicate decoration and
overlapping order changes still fail. The four moving 3,000-tick audit runs
accepted 3,544, 3,598, 3,539 and 3,598 saved full columns respectively.
These counts include loads served from pending writes. After settlement,
the fixture saves the destination synchronously and opens a fresh reader
to check every block, biome cell and light value against memory across
113 columns. This covers terrain only. Player data, entity persistence,
mod callbacks and a full game restart remain untested.

The loaded disk audit missed 36 arrivals on the server and zero on the
background owner. Its longest extra pass was 4.986 ms, including 4.886 ms
in planning for six completions. Audit timing includes extra verification
overhead and is separate from the table.

Across disk and memory, eight short and twenty long moving runs agreed
within each route on the set of decorated centres, the order of overlapping
writes and destination blocks and light. The short and long routes covered
1,282 and 8,632 centres respectively. The 2,896-tick disk outbound replay
matched the 3,000-tick destination digest `6e65ca17471aeaab`. The long
disk audit matched ordered factory replay on every tick, ending at
`19e352dfde27946f`.

## Reproduction

```sh
for mode in disk drain; do
  python3 tools/skyline_flight.py "target/skyline/batch-short-$mode" --pipeline --return-mode "$mode" --audit --ticks 300 --batch 8
done
for cap in 0 8; do
  python3 tools/skyline_flight.py "target/skyline/batch-time-$cap" --pipeline --return-mode drain --batch "$cap"
done
python3 tools/skyline_flight.py target/skyline/batch-long-disk --pipeline --return-mode disk --audit --batch 8
python3 tools/skyline_flight.py target/skyline/batch-first --outbound-of target/skyline/batch-long-disk/4-pipeline.json
```

In each raw flight, `drain_passes` rows contain tick index, duration,
total wait, maximum wait, update count, accepted count, maximum batch,
slowest update count and slowest update duration. Matching `drain_stages`
rows contain that update's accepted count followed by view advance, planning,
commit preparation and submission with retirement. Durations are nanoseconds.
Next split planning by completion kind and compare thread CPU with wall
time before adjusting the pass budget.
