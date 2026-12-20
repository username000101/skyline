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


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("output", type=Path)
    parser.add_argument("--audit", action="store_true")
    parser.add_argument("--convoy", action="store_true", help="Drive opposing streams across factory seams")
    parser.add_argument("--compare-pairs", action="store_true",
                        help="Also compare forced pair planning on the first worker count")
    parser.add_argument("--compare-pushes", action="store_true",
                        help="Hold pair planning on and compare ordered and parallel final pushes")
    parser.add_argument("--scene", choices=["factory", "contacts", "flat"], default="factory")
    parser.add_argument("--population", type=int, default=6000)
    parser.add_argument("--ticks", type=int, default=3000)
    parser.add_argument("--repeats", type=int, default=2)
    parser.add_argument("--workers", type=int, nargs="+", default=[8])
    args = parser.parse_args()
    if args.convoy and args.scene != "factory":
        parser.error("--convoy requires factory")
    if (args.compare_pairs or args.compare_pushes) and (args.workers[0] < 4 or args.population < 1024):
        parser.error("Contact comparisons require at least four workers and 1024 mobs")
    if min(args.workers + [args.ticks, args.population]) < 1 or args.repeats < 2:
        parser.error("Use positive sizes and at least two repeats")
    exe = bench.build("mobs")
    metadata = dict(revision=bench.command("git", "rev-parse", "HEAD"), binary=bench.digest(exe),
                    dirty=bool(bench.command("git", "status", "--porcelain")))
    args.output.mkdir(parents=True, exist_ok=False)
    reference = None
    runs = [("ordered", args.workers[0], None)]
    if args.compare_pairs or args.compare_pushes:
        # Hold AI and terrain off in both timing arms. Audit runs use
        # verifying dispatch to check accepted candidates against live data.
        if args.compare_pairs and not args.audit:
            runs.append(("grid", args.workers[0], False))
        if args.compare_pushes:
            runs.append(("serial-pushes", args.workers[0], True))
        runs.append(("pairs", args.workers[0], True))
    runs.extend(("verify" if args.audit else "adaptive", n, None) for n in args.workers)
    for mode, workers, pairs in runs:
        ordered = mode == "ordered"
        scheduler = None if ordered or pairs is not None else mode
        if args.audit and not ordered:
            scheduler = "verify"
        name = f"{mode}-{workers}"
        raw = bench.run_once(exe, "mobs", bench.lab.RESOURCES, workers, scene=args.scene,
                             population=args.population, ticks=args.ticks, repeats=args.repeats,
                             audit=args.audit, ordered=ordered, serial_grid=ordered,
                             indexed_hits=True, scheduler=scheduler, convoy=args.convoy, pairs=pairs,
                             serial_pushes=mode == "serial-pushes")
        report = dict(metadata, ordered=ordered, workers=workers, raw=raw)
        (args.output / f"{name}.json").write_text(json.dumps(report), encoding="utf-8")
        reference = check(raw, args.ticks, args.repeats, args.audit, reference)
        pushes = [p for row in raw["repeats_detail"] for p in row["final_pushes"]]
        shared = sum(active for _, active in pushes)
        if mode == "pairs" and args.compare_pushes:
            bench.require(shared, "Workload did not dispatch any parallel pushes")
        print("Shared final sweeps", shared, "of", len(pushes), flush=True)
        print(name, reference[0], "terrain moves", [r["terrain_moves"] for r in raw["repeats_detail"]],
              "pair queries", [r["pair_hits"] for r in raw["repeats_detail"]], flush=True)
        if not args.audit:
            samples = [s for row in raw["repeats_detail"] for s in row["tick_samples_ns"]]
            stats = bench.tick_stats(samples)
            print("Final push mean ms", statistics.mean(ns for ns, _ in pushes) / 1e6)
            print("mean ms", statistics.mean(s[0] for s in samples) / 1e6,
                  {k: v for k, v in stats.items() if k != "worst"}, flush=True)


if __name__ == "__main__":
    main()
