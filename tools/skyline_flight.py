"""Pair a paced factory control with a moving server view at 20 logical TPS."""
import argparse
import json
from pathlib import Path

if __package__:
    from . import skyline_soak as soak
else:
    import skyline_soak as soak

bench = soak.bench


def position(step):
    """32 columns east, 32 out along +Z and 32 back, then repeat."""
    cycle, offset = divmod(step, 96)
    return cycle * 32 + min(32, offset), max(0, min(offset - 32, 96 - offset))


def summarize(row, period, pump="tick", stress=None):
    """Count first arrivals separately from ticks spent waiting in a dark column."""
    flight = row.get("flight")
    ticks = row["tick_samples_ns"]
    bench.require(flight and flight["ticks_per_chunk"] == period and
                  len(flight["start_delay_ns"]) == len(ticks), "Missing paced fixture")
    stats = bench.tick_stats(ticks)
    del stats["worst"]
    stats["late"] = sum(delay + sample[0] > 50_000_000 for delay, sample in
                        zip(flight["start_delay_ns"], ticks, strict=True))
    bench.require(flight.get("pump", "tick") == pump, "Unexpected pump mode")
    if "idle" in flight or pump != "tick":
        idle = flight.get("idle", [])
        bench.require(len(idle) == len(ticks) and all(
            len(s) == 4 and all(type(x) is int and x >= 0 for x in s)
            and (s[0] or not (s[2] or s[3])) and (pump != "tick" or not any(s))
            for s in idle), "Invalid between-tick samples")
        stats.update(idle_calls=sum(s[0] for s in idle), wait_ns=sum(s[1] for s in idle),
                     idle_update_ns=sum(s[2] for s in idle), spills=sum(s[3] > 0 for s in idle),
                     spill_max=max(s[3] for s in idle), start_max=max(flight["start_delay_ns"]))
    samples = flight["samples"]
    if period == 0:
        bench.require(not samples, "Control streamed terrain")
        return stats
    bench.require(bool(flight.get("turns")) == bool(stress), "Unexpected route")
    if stress:
        loaded = stress in ("loaded", "ahead")
        bench.require(flight["pressure"] == loaded and flight["lead"] == (stress == "ahead")
                      and flight["destination"], "Unexpected stress mode")
        bench.require(len(flight["z"]) == len(ticks) and len(flight["padding_ns"]) == len(ticks)
                      and all(0 <= pad <= ticks[i][0] and
                              (ticks[i][0] >= 52_000_000 if loaded and i % 512 < 256 else pad == 0)
                              for i, pad in enumerate(flight["padding_ns"])), "Invalid load windows")
    bench.require(len(samples) == len(ticks) and all(
        ((x, flight["z"][i]) == position(i // period) if stress else x == i // period)
        and 0 <= update <= ticks[i][0] and type(lit) is bool
        and 0 <= ahead <= flight["radius"] and min(pending, removed) >= 0
        for i, (x, update, lit, ahead, pending, removed) in enumerate(samples)
    ), "Incomplete flight or invalid route")
    arrivals = samples[period::period]
    if stress:
        for label, legs in (("corner", (0, 1)), ("reverse", (2,))):
            window = [s for i, s in enumerate(arrivals)
                      if i >= 32 and i // 32 % 3 in legs and i % 32 < 6]
            stats[label] = (sum(not s[2] for s in window), len(window))
        stats["unpadded_over"] = sum(t[0] - pad > 50_000_000 for t, pad in
                                     zip(ticks, flight["padding_ns"], strict=True))
    stats.update(arrivals=len(arrivals), missed=sum(not s[2] for s in arrivals),
                 dark_ticks=sum(not s[2] for s in samples),
                 empty_ahead=sum(s[3] == 0 for s in samples),
                 queued_max=max(s[4] for s in samples), evicted=sum(s[5] for s in samples),
                 update_max=max(s[1] for s in samples))
    return stats


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("output", type=Path)
    parser.add_argument("--workers", type=int, default=8)
    parser.add_argument("--ticks", type=int, default=3000)
    parser.add_argument("--period", type=int, default=4, help="Ticks per 16 blocks")
    parser.add_argument("--audit", action="store_true", help="Compare ordered and verifying trajectories")
    pumps = parser.add_mutually_exclusive_group()
    pumps.add_argument("--pump", choices=("tick", "server", "guarded"), default="server",
                       help="Moving view cadence (default server, tick reproduces d0d1a96)")
    pumps.add_argument("--compare-pumps", action="store_true",
                       help="Compare tick-only, server and 1 ms reserve on identical routes")
    pumps.add_argument("--stress", action="store_true",
                       help="Turns, alternating 52 ms load and forward ranking with server cadence")
    args = parser.parse_args()
    if not (1 <= args.workers <= 8 and args.period > 0 and args.ticks > 8 * args.period):
        parser.error("Use 1–8 workers and fly beyond the initial view at a positive period")
    if args.stress and args.ticks <= 65 * args.period:
        parser.error("Fly at least one step past the reversal")
    exe = bench.build("mobs")
    meta = dict(revision=bench.command("git", "rev-parse", "HEAD"),
                dirty=bool(bench.command("git", "status", "--porcelain")),
                binary=bench.digest(exe), resources=bench.resource_key(bench.lab.RESOURCES))
    args.output.mkdir(parents=True, exist_ok=False)
    reference = None
    periods = [0, args.period] if args.audit else [0, args.period, args.period, 0]
    runs = [(p, args.pump if p else "tick") for p in periods]
    if args.compare_pumps:
        moving = [(args.period, mode) for mode in ("tick", "server", "guarded")]
        runs = [(0, "tick"), *moving] if args.audit else moving + moving[::-1]
    cases = [(p, pump, None) for p, pump in runs]
    if args.stress:
        moving = [(args.period, "server", stress) for stress in ("turns", "loaded", "ahead")]
        cases = [(0, "tick", None), *moving] if args.audit else moving + moving[::-1]
    destinations = set()
    for i, (period, pump, stress) in enumerate(cases):
        ordered = args.audit and not period
        mode = None if ordered else "verify" if args.audit else "adaptive"
        raw = bench.run_once(exe, "mobs", bench.lab.RESOURCES, args.workers,
                             scene="factory", population=6000, ticks=args.ticks, repeats=1,
                             convoy=True, indexed_hits=True, audit=args.audit, ordered=ordered,
                             serial_grid=ordered, serial_pushes=ordered, scheduler=mode,
                             flight=period, pump=pump, stress=stress)
        report = dict(meta, workers=args.workers, raw=raw)
        label = "control" if not period else pump if args.compare_pumps else "flight"
        path = args.output / f"{i}-{stress or label}.json"
        path.write_text(json.dumps(report), encoding="utf-8")
        reference = soak.check(raw, args.ticks, 1, args.audit, reference)
        row = raw["repeats_detail"][0]
        stats = summarize(row, period, pump, stress)
        if stress:
            destinations.add(row["flight"]["destination"])
        print(path.name, reference[0], stats, flush=True)
    bench.require(len(destinations) <= 1, "Destination block or light digest diverged")
    bench.require(meta["resources"] == bench.resource_key(bench.lab.RESOURCES)
                  and meta["binary"] == bench.digest(exe), "Inputs changed during flight")


if __name__ == "__main__":
    main()
