"""Compare long mob runs in fresh worlds, with optional per-tick checks."""
import argparse
import json
import statistics
from pathlib import Path

if __package__:
    from . import skyline_bench as bench
else:
    import skyline_bench as bench


def check(raw, ticks, repeats, audit, reference):
    rows = raw["repeats_detail"]
    bench.require(raw["repeat_seeds"] and raw["deterministic"] and raw["audit"] == audit
                  and len(rows) == repeats, "Incomplete or unstable run")
    for row in rows:
        path = row["trajectory"]
        bench.require(len(path) == (ticks if audit else 0)
                      and len(row["tick_samples_ns"]) == ticks, "Incomplete tick series")
        if raw.get("convoy"):
            traffic = row["factory"]["convoy"]
            bench.require(all(type(traffic[k]) is int and traffic[k] >= 0
                              for k in ("meetings", "crossings", "blocked")),
                          "Invalid convoy counters")
            if ticks >= 32:
                bench.require(traffic["meetings"] and traffic["crossings"] and traffic["blocked"],
                              "Inactive convoy")
        if raw.get("pair_override") is not None:
            hits = row["pair_hits"]
            bench.require(type(hits) is int and hits >= 0 and
                          bool(hits) == (raw["pair_override"] and bool(row["shared_collision_grids"])),
                          "Unexpected contact planning activity")
        if "serial_pushes" in raw:
            samples = row["final_pushes"]
            bench.require(len(samples) == ticks and all(
                type(ns) is int and ns >= 0 and type(shared) is bool
                and (not shared or not raw["serial_pushes"]) for ns, shared in samples
            ), "Invalid final push samples")
        state = (row["hash"], row["entities"], path, row.get("contacts"), row.get("factory"))
        if reference is None:
            reference = state
        if state != reference:
            for tick, (a, b) in enumerate(zip(reference[2], path, strict=True), 1):
                bench.require(a == b, f"Trajectory diverged on tick {tick}: {a} vs {b}")
            raise ValueError("Final state or cross-chunk activity diverged")
    return reference


def navigation_profile(rows, limit=355):
    samples = []
    for row in rows:
        phases = row["nav_phases"]
        bench.require(len(phases) == len(row["tick_samples_ns"]) and all(
            len(p) == 4 and all(type(n) is int and n >= 0 for n in p) for p in phases
        ), "Invalid navigation phases")
        samples.extend(phases[:limit])
    return dict(zip(("prediction_us", "requests_us", "search_us"),
                    (statistics.mean(p[i] for p in samples) / 1000 for i in range(3))),
                large=sum(p[3] >= 128 for p in samples), ticks=len(samples))


def check_navigation(control, candidate):
    reused = 0
    for before, after in zip(control, candidate, strict=True):
        bench.require(before["path_counts"] == after["path_counts"],
                      "Navigation request or hit counts diverged")
        for row in (before, after):
            counts = row["nav_reused"]
            bench.require(len(counts) == len(row["tick_samples_ns"]) and
                          all(type(c) is int and c >= 0 for c in counts),
                          "Invalid navigation samples")
        bench.require(not any(before["nav_reused"]), "Control reused navigation checks")
        reused += sum(after["nav_reused"])
    return reused


def matched_pushes(control, candidate):
    """Compare only ticks where the candidate dispatched the final sweep."""
    selected = [(old, new) for (old, _), (new, active) in zip(control, candidate, strict=True)
                if active]
    bench.require(selected, "No shared final sweeps to compare")
    return {"ticks": len(selected), "wins": sum(new < old for old, new in selected),
            "serial_us": statistics.mean(old for old, _ in selected) / 1000,
            "shared_us": statistics.mean(new for _, new in selected) / 1000}


def budget_profile(repeats, start=1):
    """Compare overruns with on-budget samples at the same tick of the same fixture."""
    series = [r["tick_samples_ns"] for r in repeats]
    bench.require(bool(series) and 1 <= start <= len(series[0]), "Invalid budget window")
    runs = [[] for _ in series]
    repeated = []
    deltas = []
    for tick, samples in enumerate(zip(*series, strict=True), 1):
        if tick < start:
            continue
        controls = [s for s in samples if s[0] <= 50_000_000]
        if len(samples) - len(controls) >= 2:
            repeated.append(tick)
        if len(controls) == len(samples):
            continue
        baseline = [statistics.mean(col) for col in zip(*controls, strict=True)]
        for run, sample in zip(runs, samples, strict=True):
            if sample[0] > 50_000_000:
                run.append(tick)
                if controls:
                    deltas.append([x - y for x, y in zip(sample, baseline, strict=True)])
    return dict(over_by_run=runs, repeated_ticks=repeated, matched=len(deltas),
                mean_delta_ms={name: statistics.mean(col) / 1e6 for name, col in
                               zip(bench.TICK_COLUMNS, zip(*deltas), strict=True)} if deltas else {})


def tail_profile(repeats):
    """Locate the slowest 1% in repeat-local time, preserving ties by input order."""
    series = [r["tick_samples_ns"] for r in repeats]
    rows = [(tick, sample) for samples in series for tick, sample in enumerate(samples, 1)]
    worst = sorted(rows, key=lambda x: -x[1][0])[:(len(rows) + 99) // 100]
    # Rank by the fastest repeat at that tick, so one stall cannot dominate.
    floors = [(tick, min(row[0] for row in group))
              for tick, group in enumerate(zip(*series, strict=True), 1)]
    repeated = [(tick, ns) for tick, ns in floors if ns > 50_000_000]
    return {"n": len(worst), "last_tick": max(tick for tick, _ in worst),
            "first_100": sum(tick <= 100 for tick, _ in worst),
            "worst_ticks": [tick for tick, _ in worst[:5]],
            "over_budget_all_repeats": len(repeated),
            "last_repeated_overrun": repeated[-1][0] if repeated else None,
            "slowest_repeated_ticks": [tick for tick, _ in
                                       sorted(repeated, key=lambda x: -x[1])[:5]],
            "mean_ms": {name: round(statistics.mean(values) / 1e6, 3)
                        for name, values in zip(bench.TICK_COLUMNS,
                                                zip(*(row for _, row in worst)), strict=True)}}


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("output", type=Path)
    parser.add_argument("--audit", action="store_true")
    parser.add_argument("--convoy", action="store_true", help="Drive opposing streams across factory seams")
    parser.add_argument("--compare-pairs", action="store_true",
                        help="Also compare forced pair planning on the first worker count")
    parser.add_argument("--compare-pushes", action="store_true",
                        help="Hold pair planning on and compare ordered and parallel final pushes")
    parser.add_argument("--split-nav", action="store_true",
                        help="Also isolate request preparation and route checks")
    parser.add_argument("--compare-nav", action="store_true",
                        help="Compare ground request preparation and block-change checks with fixed jobs")
    parser.add_argument("--scene", choices=["factory", "contacts", "flat"], default="factory")
    parser.add_argument("--population", type=int, default=6000)
    parser.add_argument("--ticks", type=int, default=3000)
    parser.add_argument("--repeats", type=int, default=2)
    parser.add_argument("--workers", type=int, nargs="+", default=[8])
    args = parser.parse_args()
    if args.split_nav:
        args.compare_nav = True
    if args.convoy and args.scene != "factory":
        parser.error("--convoy requires factory")
    if (args.compare_pairs or args.compare_pushes or args.compare_nav) and (
            args.workers[0] < 4 or args.population < 1024):
        parser.error("Job comparisons require at least four workers and 1024 mobs")
    if min(args.workers + [args.ticks, args.population]) < 1 or args.repeats < 2:
        parser.error("Use positive sizes and at least two repeats")
    exe = bench.build("mobs")
    metadata = dict(revision=bench.command("git", "rev-parse", "HEAD"), binary=bench.digest(exe),
                    dirty=bool(bench.command("git", "status", "--porcelain")))
    args.output.mkdir(parents=True, exist_ok=False)
    reference = None
    push_control = None
    nav_control = None
    runs = [("ordered", args.workers[0], None)]
    if args.compare_pairs or args.compare_pushes:
        # Hold AI and terrain off in both timing arms. Audit runs use
        # verifying dispatch to check accepted candidates against live data.
        if args.compare_pairs and not args.audit:
            runs.append(("grid", args.workers[0], False))
        if args.compare_pushes:
            runs.append(("serial-pushes", args.workers[0], True))
        runs.append(("pairs", args.workers[0], True))
    nav_modes = ["legacy-nav", "batch-nav"]
    if args.split_nav:
        nav_modes[1:1] = ["requests", "checks"]
    if args.compare_nav:
        runs.extend((mode, args.workers[0], True) for mode in nav_modes)
    runs.extend(("verify" if args.audit else "adaptive", n, None) for n in args.workers)
    for mode, workers, pairs in runs:
        ordered = mode == "ordered"
        scheduler = None if ordered or pairs is not None else mode
        nav_arm = mode in nav_modes
        if args.audit and not ordered and not nav_arm:
            scheduler = "verify"
        name = f"{mode}-{workers}"
        raw = bench.run_once(exe, "mobs", bench.lab.RESOURCES, workers, scene=args.scene,
                             population=args.population, ticks=args.ticks, repeats=args.repeats,
                             audit=args.audit, ordered=ordered, serial_grid=ordered,
                             indexed_hits=True, scheduler=scheduler, convoy=args.convoy, pairs=pairs,
                             serial_pushes=mode == "serial-pushes", legacy_nav=mode == "legacy-nav",
                             nav_only=mode if mode in ("requests", "checks") else None,
                             paths=("filtered-verify" if args.audit else "filtered") if nav_arm else None)
        report = dict(metadata, ordered=ordered, workers=workers, raw=raw)
        (args.output / f"{name}.json").write_text(json.dumps(report), encoding="utf-8")
        reference = check(raw, args.ticks, args.repeats, args.audit, reference)
        if mode == "legacy-nav":
            nav_control = raw["repeats_detail"]
        if nav_arm and mode != "legacy-nav":
            reused = check_navigation(nav_control, raw["repeats_detail"])
            bench.require(mode != "requests" or not reused, "Unexpected route reuse")
            print("Reused navigation checks", reused, flush=True)
        if nav_arm and not args.audit:
            print("First up to 355 ticks", navigation_profile(raw["repeats_detail"]), flush=True)
        pushes = [p for row in raw["repeats_detail"] for p in row["final_pushes"]]
        shared = sum(active for _, active in pushes)
        if mode == "pairs" and args.compare_pushes:
            bench.require(shared, "Workload did not dispatch any parallel pushes")
        print("Shared final sweeps", shared, "of", len(pushes), flush=True)
        print(name, reference[0], "terrain moves", [r["terrain_moves"] for r in raw["repeats_detail"]],
              "pair queries", [r["pair_hits"] for r in raw["repeats_detail"]], flush=True)
        if not args.audit:
            if mode == "serial-pushes":
                push_control = pushes
            if mode == "pairs" and push_control is not None:
                print("Matched final sweeps", matched_pushes(push_control, pushes))
            samples = [s for row in raw["repeats_detail"] for s in row["tick_samples_ns"]]
            stats = bench.tick_stats(samples)
            print("Slowest 1%", tail_profile(raw["repeats_detail"]))
            print("Final push mean ms", statistics.mean(ns for ns, _ in pushes) / 1e6)
            print("mean ms", statistics.mean(s[0] for s in samples) / 1e6,
                  {k: v for k, v in stats.items() if k != "worst"}, flush=True)


if __name__ == "__main__":
    main()
