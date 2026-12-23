# Between-tick streaming at 80 blocks/s

The [earlier flight](flight-d0d1a96.md) advanced streaming once per tick.
The integrated server calls [wait_for_next_server_tick](../../crates/horizon-client/src/game/world/levels.rs)
after ticking. Its [pump_chunks](../../crates/horizon-client/src/game/administration/commands/pregen.rs)
collects worker results and schedules dependent work while time remains.
For an active view this loop waits at most 5 ms at a time and calls
`update_world`. The benchmark mirrors the cadence with `Streaming::update`
on an isolated terrain world. It omits game hooks, saves, networking,
meshing and display. These numbers measure readiness in that fixture.

## Paired timings

At `6bb2205ca5`, two fresh 3,000-tick processes per mode on macOS 26.7.5
x86_64, rustc 1.100.1 release, seed 1234, factory convoy, 6,000 mobs,
eight workers, radius six. One column east every four logical ticks.
Times in ms, pooled nearest ranks, no audit hashing.

| Cadence | Misses / 1498 arrivals | Mean | p95 | p99 | Max | Over 50 ms | Late finishes |
|---|---:|---:|---:|---:|---:|---:|---:|
| Once per tick | 386 | 29.199 | 41.758 | 45.158 | 155.163 | 19 | 52 |
| Server | 0 | 28.856 | 41.529 | 44.707 | 56.181 | 8 | 13 |
| Stop 1 ms early | 0 | 29.214 | 42.813 | 47.026 | 157.026 | 28 | 59 |

Overruns measure tick work. Late finishes also include the delay at tick
start. Between-tick updates and waits are timed separately. The server
cadence spent 0.867 ms per tick on extra updates excluding waits. It
finished an update past the next deadline 729 times, by at most 0.345 ms.
Reserving 1 ms removed those spills but did not improve p99 start delay
(4.416 vs 4.283 ms). The slowest runs varied considerably. Keep all
samples and avoid attributing isolated stalls to the reserve.

With server cadence all six columns directly ahead were lit on 5,997
ticks and five were lit on the other three. There is no evidence for
changing directional priority in this workload. Keep the game scheduler
unchanged. The flight CLI now defaults to server cadence.

## Separate trajectory check

Ordered control and three verifying runs agreed on every factory tick,
including 77,163 crossings and final hash `19e352dfde27946f`. This checks
the factory trajectory, not terrain content. Audit hashing consumes time
before the next deadline. In that run the server cadence missed 41 of
749 arrivals and the reserve missed 23. Every such miss followed at least
24 consecutive ticks with zero between-tick updates. The runs had different
delays, so these counts cannot rank the two policies under overload.

## Reproduction

```sh
python3 tools/skyline_flight.py target/skyline/pump-time --compare-pumps
python3 tools/skyline_flight.py target/skyline/pump-audit --compare-pumps --audit
```

The timed order is tick, server, guarded, then reversed. The audit starts
with an ordered control without terrain. In each repeat's `flight` object,
`idle` records calls, wait time, update time and deadline spill per tick
in nanoseconds except for the call count. `start_delay_ns` records the
next tick's actual delay at its own index. Check `flight.pump` when
comparing reports. Older reports without it used tick-only cadence.
