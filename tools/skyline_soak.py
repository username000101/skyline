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
    parser.add_argument("--scene", choices=["factory", "contacts", "flat"], default="factory")
    parser.add_argument("--population", type=int, default=6000)
    parser.add_argument("--ticks", type=int, default=3000)
    parser.add_argument("--repeats", type=int, default=2)
    parser.add_argument("--workers", type=int, nargs="+", default=[8])
    args = parser.parse_args()
    if min(args.workers + [args.ticks, args.population]) < 1 or args.repeats < 2:
        parser.error("Use positive sizes and at least two repeats")
    exe = bench.build("mobs")
    metadata = dict(revision=bench.command("git", "rev-parse", "HEAD"), binary=bench.digest(exe),
                    dirty=bool(bench.command("git", "status", "--porcelain")))
    args.output.mkdir(parents=True, exist_ok=False)
    reference = None
    for ordered, workers in [(True, args.workers[0]), *((False, n) for n in args.workers)]:
        mode = "verify" if args.audit else "adaptive"
        name = f"{'ordered' if ordered else mode}-{workers}"
        raw = bench.run_once(exe, "mobs", bench.lab.RESOURCES, workers, scene=args.scene,
                             population=args.population, ticks=args.ticks, repeats=args.repeats,
                             audit=args.audit, ordered=ordered, serial_grid=ordered,
                             indexed_hits=True, scheduler=None if ordered else mode)
        report = dict(metadata, ordered=ordered, workers=workers, raw=raw)
        (args.output / f"{name}.json").write_text(json.dumps(report), encoding="utf-8")
        reference = check(raw, args.ticks, args.repeats, args.audit, reference)
        print(name, reference[0], "terrain moves",
              [r["terrain_moves"] for r in raw["repeats_detail"]], flush=True)
        if not args.audit:
            samples = [s for row in raw["repeats_detail"] for s in row["tick_samples_ns"]]
            stats = bench.tick_stats(samples)
            print("mean ms", statistics.mean(s[0] for s in samples) / 1e6,
                  {k: v for k, v in stats.items() if k != "worst"}, flush=True)


if __name__ == "__main__":
    main()
