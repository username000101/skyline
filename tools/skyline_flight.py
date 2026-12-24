"""Pair a paced factory control with a moving server view at 20 logical TPS."""
import argparse
import json
from pathlib import Path

if __package__:
    from . import skyline_soak as soak
else:
    import skyline_soak as soak

bench = soak.bench


def pipeline_stats(flight, background):
    """Measure completion-to-receipt latency separately from job execution."""
    stages = ["proto", "decorated", "finished", "light_view", "lit", "other"]
    times = flight.get("mailbox")
    bench.require(flight.get("mailbox_stages") == stages and times and len(times) == len(stages),
                  "Missing mailbox measurements")
    owner = flight.get("coordinator")
    bench.require(bool(owner) == background, "Unexpected terrain owner")
    result = {}
    if background:
        bench.require(len(owner) == 2 and all(type(n) is int and n > 0 for n in owner)
                      and not any(any(s) for s in flight["idle"]), "Invalid coordinator activity")
        result.update(coordinator_calls=owner[0], coordinator_ns=owner[1])
    for stage, (count, total, peak, slow) in zip(stages, times, strict=True):
        bench.require(all(type(n) is int and n >= 0 for n in (count, total, peak, slow))
                      and slow <= count and peak <= total <= peak * count
                      and slow * 25_000_000 <= total, "Invalid mailbox samples")
        if count:
            result[stage] = dict(count=count, mean_us=round(total / count / 1000, 2),
                                 peak_ns=peak, over_25ms=slow)
    bench.require(all(k in result for k in ("proto", "decorated", "finished", "lit")),
                  "Missing generation stages")
    return result


def drain_profile(view, limit):
    """Report the longest pass and its slowest update, including time outside that update."""
    passes, stages = view["drain_passes"], view["drain_stages"]
    bench.require(view["batch_limit"] == limit and len(passes) == len(stages)
                  and sum(p[4] for p in passes) == view["drain_stats"][0],
                  "Missing tick-end batches")
    peak = {}
    for p, stage in zip(passes, stages, strict=True):
        tick, ns, waits, wait_max, calls, total, largest, count, update = p
        bench.require(all(type(v) is int and v >= 0 for v in p + stage)
                      and len(stage) == 5 and stage[0] == count and sum(stage[1:]) == update
                      and wait_max <= waits <= ns - update and count <= largest <= total <= calls * largest
                      and (not limit or largest <= limit), "Invalid tick-end batch profile")
        if ns > peak.get("ns", 0):
            peak = dict(tick=tick, ns=ns, wait_ns=waits, longest_wait_ns=wait_max,
                        batches=calls, accepted=total, slowest_update=stage)
    return dict(passes=len(passes), max_batch=max((p[6] for p in passes), default=0),
                over_2ms=sum(p[1] > 2_000_000 for p in passes),
                over_3ms=sum(p[1] > 3_000_000 for p in passes), peak=peak)


def return_stats(events, reference, *, strict=False, disk=False):
    """Compare only overlapping first decoration jobs common to both routes."""
    generated, decorated, counts = set(), {}, [0] * 6
    repeats = redecorated = 0
    for _, _, op, x, z in events:
        key = x, z
        counts[op] += 1
        if op == 0:
            repeats += key in generated
            generated.add(key)
        elif op == 1:
            redecorated += key in decorated
            decorated.setdefault(key, len(decorated))
    bench.require(generated and decorated, "Missing return trace")
    if reference is None:
        reference = decorated
    inversions = 0
    first = None
    for (x, z), index in decorated.items():
        before = reference.get((x, z))
        if before is None:
            continue
        for dx in range(-2, 3):
            for dz in range(-2, 3):
                key = x + dx, z + dz
                if decorated.get(key, index) > index and reference.get(key, before) < before:
                    inversions += 1
                    if first is None:
                        first = ((x, z), key)
    if strict:
        bench.require(not (inversions or (repeats and not disk) or redecorated) and decorated.keys() == reference.keys(),
                      f"Fringe diverged: {inversions} inversions, {first=}, "
                      f"{len(reference.keys() ^ decorated.keys())} different centres, "
                      f"{repeats} repeat requests, {redecorated} repeat decorations")
    return reference, dict(regenerated=repeats, redecorated=redecorated, restored=counts[3],
                           restored_proto=counts[4], inversions=inversions, first_inversion=first)


def check_destinations(destinations):
    """Retain the full digest gate and locate block and light changes independently."""
    if not destinations:
        return
    first, digest, columns = destinations[0]
    reference = {(x, z): (blocks, light) for x, z, blocks, light in columns}
    failures = []
    for name, actual, rows in destinations[1:]:
        current = {(x, z): (blocks, light) for x, z, blocks, light in rows}
        if actual == digest and current == reference:
            continue
        changes = []
        for i, label in enumerate(("blocks", "light")):
            changed = [key for key in sorted(reference.keys() | current.keys())
                       if key not in reference or key not in current or reference[key][i] != current[key][i]]
            changes.append(f"{label} {len(changed)} {changed[:4]}")
        failures.append(f"{name} vs {first} {', '.join(changes)}")
    bench.require(not failures, "Destination block or light digest diverged\n" + "\n".join(failures))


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
        loaded = stress in ("loaded", "ahead", "pipeline")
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


def outbound_ticks(ticks, period):
    """Stop the same number of ticks into the first visit to this return column."""
    step, phase = divmod(ticks - 1, period)
    offset = step % 96
    bench.require(64 < offset < 96, "Report must end on a return leg")
    return (step - 2 * (offset - 64)) * period + phase + 1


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
    pumps.add_argument("--pipeline", action="store_true",
                       help="Compare server and independent terrain owner with and without overload")
    pumps.add_argument("--outbound-of", type=Path,
                       help="Replay a return report to first arrival with a background owner")
    parser.add_argument("--return-mode", choices=("discard", "restore", "rank", "both", "fringe", "drain", "disk"),
                        default="discard", help="fringe holds departing jobs, drain also services the queue after simulation")
    parser.add_argument("--batch", type=int, default=0,
                        help="Maximum completions per tick-end update in drain or disk (0 is unlimited)")
    args = parser.parse_args()
    if args.batch < 0 or (args.batch and args.return_mode not in ("drain", "disk")):
        parser.error("--batch requires drain or disk and a nonnegative limit")
    if args.stress and args.return_mode in ("fringe", "drain", "disk"):
        parser.error("Use --pipeline for ordered departures. The --stress predictor moves the view directly.")
    if args.return_mode != "discard" and not (args.pipeline or args.stress):
        parser.error("Return experiments need --pipeline or --stress")
    if not (1 <= args.workers <= 8 and args.period > 0 and args.ticks > 8 * args.period):
        parser.error("Use 1–8 workers and fly beyond the initial view at a positive period")
    if (args.stress or args.pipeline) and args.ticks <= 65 * args.period:
        parser.error("Fly at least one step past the reversal")
    exe = bench.build("mobs")
    meta = dict(revision=bench.command("git", "rev-parse", "HEAD"),
                dirty=bool(bench.command("git", "status", "--porcelain")),
                binary=bench.digest(exe), resources=bench.resource_key(bench.lab.RESOURCES))
    destinations = []
    if args.outbound_of:
        saved = json.loads(args.outbound_of.read_text(encoding="utf-8"))
        bench.require(all(saved[k] == meta[k] for k in ("binary", "resources")),
                      "Replay requires the same binary and resources")
        prior = saved["raw"]
        view = prior["repeats_detail"][0]["flight"]
        bench.require(view["turns"] and view["destination"], "Expected a moving return report")
        args.period = view["ticks_per_chunk"]
        args.ticks = outbound_ticks(prior["ticks_per_repeat"], args.period)
        args.workers = saved["workers"]
        args.return_mode = saved["return_mode"]
        args.batch = view["batch_limit"]
        destinations.append((args.outbound_of.name, view["destination"], view["destination_columns"]))
    args.output.mkdir(parents=True, exist_ok=False)
    reference = None
    periods = [0, args.period] if args.audit else [0, args.period, args.period, 0]
    runs = [(p, args.pump if p else "tick") for p in periods]
    if args.compare_pumps:
        moving = [(args.period, mode) for mode in ("tick", "server", "guarded")]
        runs = [(0, "tick"), *moving] if args.audit else moving + moving[::-1]
    cases = [(p, pump, None) for p, pump in runs]
    if args.stress or args.pipeline:
        modes = ("turns", "background", "loaded", "pipeline") if args.pipeline else (
            "turns", "loaded", "ahead")
        moving = [(args.period, "server", stress) for stress in modes]
        cases = [(0, "tick", None), *moving] if args.audit else moving + moving[::-1]
    if args.outbound_of:
        cases = [(args.period, "server", "background")]
    decoration_reference = None
    traces = []
    for i, (period, pump, stress) in enumerate(cases):
        ordered = args.audit and not period
        mode = None if ordered else "verify" if args.audit else "adaptive"
        raw = bench.run_once(exe, "mobs", bench.lab.RESOURCES, args.workers,
                             scene="factory", population=6000, ticks=args.ticks, repeats=1,
                             convoy=True, indexed_hits=True, audit=args.audit, ordered=ordered,
                             serial_grid=ordered, serial_pushes=ordered, scheduler=mode,
                             flight=period, pump=pump, stress=stress, return_mode=args.return_mode, batch=args.batch)
        report = dict(meta, workers=args.workers, return_mode=args.return_mode, raw=raw)
        label = "control" if not period else pump if args.compare_pumps else "flight"
        path = args.output / f"{i}-{stress or label}.json"
        path.write_text(json.dumps(report), encoding="utf-8")
        if args.outbound_of:
            bench.require(raw["seed"] == prior["seed"] and raw["repeat_seeds"] == prior["repeat_seeds"],
                          "Replay seed changed")
        reference = soak.check(raw, args.ticks, 1, args.audit, reference)
        row = raw["repeats_detail"][0]
        stats = summarize(row, period, pump, stress)
        if stress:
            decoration_reference, stats["return"] = return_stats(
                row["flight"]["return_trace"], decoration_reference)
            traces.append(row["flight"]["return_trace"])
            stats["batch"] = drain_profile(row["flight"], args.batch)
            if args.return_mode == "disk":
                stats["disk_reads"] = row["flight"]["disk_reads"]
                if not args.outbound_of and args.ticks >= 74 * args.period:
                    bench.require(stats["disk_reads"] > 0, "No saved full column reloaded")
            (full, partial, full_bytes, partial_bytes), backlog, held = row["flight"]["return_stats"]
            stats.update(history_columns=[full, partial], sampled_bytes=full_bytes + partial_bytes,
                         max_pending_views=backlog, held_passes=held, drain=row["flight"]["drain_stats"])
            destinations.append((path.name, row["flight"]["destination"],
                                 row["flight"]["destination_columns"]))
            if args.pipeline:
                stats.update(pipeline_stats(row["flight"], stress in ("background", "pipeline")))
        print(path.name, reference[0], stats, flush=True)
    check_destinations(destinations)
    if args.return_mode in ("fringe", "drain", "disk"):
        for events in traces:
            return_stats(events, decoration_reference, strict=True, disk=args.return_mode == "disk")
    bench.require(meta["resources"] == bench.resource_key(bench.lab.RESOURCES)
                  and meta["binary"] == bench.digest(exe), "Inputs changed during flight")


if __name__ == "__main__":
    main()
