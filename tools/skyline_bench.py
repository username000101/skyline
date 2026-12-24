#!/usr/bin/env python3
"""Run isolated Skyline benchmark series and compare compatible reports."""
import argparse
import hashlib
import json
import math
import os
from pathlib import Path
import platform
from statistics import median
import subprocess
import sys
import tempfile

if __package__:
    from . import lab
else:
    import lab

ROOT = lab.ROOT
EXAMPLES = {
    "scaling": ("horizon-core", "skyline_scaling"),
    "ticks": ("horizon-core", "level_ticks_bench"),
    "mobs": ("horizon-client", "mob_tick_bench"),
    "chunks": ("horizon-world", "chunkgen_bench"),
}
PROBES = {"local_turns", "ordered_turns", "noise_tiles"}


def require(ok, message):
    if not ok:
        raise ValueError(message)


def command(*args, cwd=ROOT, env=None, timeout=None):
    return subprocess.run(args, cwd=cwd, env=env, text=True, encoding="utf-8",
                          stdout=subprocess.PIPE, check=True, timeout=timeout).stdout.strip()


def build(suite, turn_profile=False):
    package, example = EXAMPLES[suite]
    feature = "mob-turn-profile" if turn_profile else "mob-tick-bench"
    flags = ["--features", feature] if suite == "mobs" else []
    output = command("cargo", "build", "--release", "--locked", "-p", package,
                     "--example", example, "--message-format=json-render-diagnostics", *flags)
    for line in output.splitlines():
        obj = json.loads(line)
        if (obj["reason"] == "compiler-artifact" and obj["target"]["name"] == example
                and obj.get("executable")):
            return Path(obj["executable"]).resolve(strict=True)
    raise ValueError(f"Cargo did not report an executable for {example}")


def digest(path):
    result = hashlib.sha256()
    with path.open("rb") as stream:
        for block in iter(lambda: stream.read(1024 * 1024), b""):
            result.update(block)
    return result.hexdigest()


def resource_key(resources):
    # Include the relative name so renaming a definition changes the key too.
    result = hashlib.sha256()
    files = sorted(p for p in (resources / "worldgen").rglob("*") if p.is_file())
    require(files, "Empty worldgen data")
    for path in [resources / "facts.json", *files]:
        result.update(path.relative_to(resources).as_posix().encode())
        result.update(b"\0")
        result.update(digest(path).encode())
    return result.hexdigest()


def valid_workers(suite, workers):
    return (workers and all(type(n) is int for n in workers)
            and workers == sorted(set(workers)) and workers[0] == 1
            and (suite != "mobs" or workers[-1] <= 8))


def isolated(root, workers):
    env = {k: v for k, v in os.environ.items()
           if not k.startswith(("HORIZON_", "MOB_TICK_BENCH_"))}
    for name in ("HORIZON_HOME", "HORIZON_LAUNCHER_HOME", "XDG_DATA_HOME", "XDG_CONFIG_HOME"):
        folder = root / name
        folder.mkdir()
        env[name] = str(folder)
    env.update(HORIZON_NO_AUDIO="1", HORIZON_LAUNCHER_NO_SELF_UPDATE="1")
    if workers:
        env.update(HORIZON_PARALLEL_TICK="1", HORIZON_WORKER_THREADS=str(workers),
                   HORIZON_SERIAL_FRAME="1")
    return env


def run_once(exe, suite, resources, workers, snapshot=False, *, descent=None, scene="flat",
             serial_grid=False, sweeps=False, terrain=None, population=1500, bodies=None, paths=None,
             indexed_hits=False, scheduler=None, ticks=80, repeats=5, audit=False, ordered=False,
             convoy=False, pairs=None, serial_pushes=False, legacy_nav=False, nav_only=None,
             flight=None, pump="tick", stress=None, return_mode="discard", batch=0):
    with tempfile.TemporaryDirectory(prefix="skyline-") as tmp:
        root = Path(tmp)
        env = isolated(root, workers if suite == "mobs" else None)
        if ordered:
            env["HORIZON_SERIAL_TICK"] = "all"
        if audit:
            env["MOB_TICK_BENCH_AUDIT"] = "1"
        if convoy:
            env["MOB_TICK_BENCH_CONVOY"] = "1"
        if flight is not None:
            env["MOB_TICK_BENCH_FLIGHT"] = str(flight)
        if stress is not None:
            require(suite == "mobs" and flight and stress in
                    ("turns", "loaded", "ahead", "background", "pipeline"),
                    "Flight stress requires a moving view")
            env["MOB_TICK_BENCH_STRESS"] = stress
            env["MOB_TICK_BENCH_RETURN"] = return_mode
            env["MOB_TICK_BENCH_BATCH"] = str(batch)
            if return_mode == "disk":
                env["MOB_TICK_BENCH_DISK"] = str(root / "flight-save")
        if pump != "tick":
            require(suite == "mobs" and flight and pump in ("server", "guarded"),
                    "A between-tick pump requires a moving view")
            env["MOB_TICK_BENCH_PUMP"] = pump
        if serial_pushes:
            env["MOB_TICK_BENCH_SERIAL_PUSHES"] = "1"
        if nav_only:
            require(not legacy_nav and nav_only in ("requests", "checks"), "Invalid navigation job")
            env["MOB_TICK_BENCH_NAV_ONLY"] = nav_only
        if legacy_nav:
            env["MOB_TICK_BENCH_LEGACY_NAV"] = "1"
        if pairs is not None:
            env["MOB_TICK_BENCH_PAIRS"] = "on" if pairs else "off"
        if descent:
            env["MOB_TICK_BENCH_DESCENT"] = descent
        if serial_grid:
            env["MOB_TICK_BENCH_SERIAL_GRID"] = "1"
        if sweeps:
            env["MOB_TICK_BENCH_SWEEPS"] = "1"
        if terrain:
            env["MOB_TICK_BENCH_TERRAIN"] = terrain
        if bodies:
            env["MOB_TICK_BENCH_BODIES"] = bodies
        if paths:
            env["MOB_TICK_BENCH_PATHS"] = paths
        if scheduler:
            env["MOB_TICK_BENCH_SCHEDULER"] = scheduler
        if indexed_hits:
            env["MOB_TICK_BENCH_INDEXED_HITS"] = "1"

        def invoke(*args):
            return command(exe, *args, cwd=root, env=env, timeout=max(900, ticks * repeats))

        if suite == "scaling":
            return json.loads(invoke())
        if suite == "ticks":
            return json.loads(invoke("--json", "--repeats", "9"))
        if suite == "mobs":
            extra = ["--scene", scene] if scene != "flat" else []
            invoke("--resources", resources, "--work-dir", root / "world",
                   "--seed", "1234", "--mobs", str(population), "--ticks", str(ticks),
                   "--warmup", "20", "--spawning", "off", "--repeats", str(repeats),
                   "--json", root / "mobs.json", *extra)
            raw = json.loads((root / "mobs.json").read_text(encoding="utf-8"))
            require(raw["mobs"] == population, "Unexpected mob population")
            require(raw.get("scene", "flat") == scene, "Unexpected mob scene")
            require(raw.get("serial_collision_grid", False) is serial_grid,
                    "Requested collision grid mode unavailable")
            require(raw.get("parallel_sweeps", False) is sweeps, "Requested sweep mode unavailable")
            require(raw.get("terrain_motion") == terrain, "Requested terrain mode unavailable")
            require(raw.get("body_mode") == bodies, "Requested body mode unavailable")
            require(raw.get("path_mode") == paths, "Requested path mode unavailable")
            require(raw.get("scheduler") == scheduler, "Requested scheduler unavailable")
            require(raw.get("convoy", False) is convoy and raw.get("pair_override") is pairs,
                    "Requested contact workload unavailable")
            require(raw.get("serial_pushes", False) is serial_pushes, "Requested push mode unavailable")
            require(raw.get("nav_only") == nav_only, "Requested navigation job unavailable")
            require(raw.get("legacy_nav", False) is legacy_nav, "Requested navigation mode unavailable")
            require(raw.get("indexed_hits", False) is indexed_hits, "Requested combat mode unavailable")
            return raw
        extra = ["--snapshot", root / "check"] if snapshot else []
        output = invoke(resources, "--seed", "1234", "--size", "16", "--center", "0", "0",
                        "--threads", str(workers), "--warmup", "--no-map", "--json", *extra)
        if snapshot:
            checks = {}
            for phase in ("terrain", "decorated"):
                path = root / f"check-{phase}.bin"
                require(path.stat().st_size > 0, f"Empty {phase} snapshot")
                checks[phase] = digest(path)
            return checks
        return [json.loads(line[6:]) for line in output.splitlines() if line.startswith("BENCH ")]


def collect(args):
    suite = args.suite
    require(not args.turn_profile or suite == "mobs", "Only mobs accepts --turn-profile")
    require(not args.descent or args.turn_profile, "--descent requires --turn-profile")
    require(not args.scene or suite == "mobs", "Only mobs accepts --scene")
    require(not args.population or suite == "mobs", "Only mobs accepts --population")
    require(not args.bodies or (suite == "mobs" and not args.serial_grid),
            "--bodies requires mobs with fused grid")
    require(not args.paths or (suite == "mobs" and not args.serial_grid),
            "--paths requires mobs with fused grid")
    require(not args.scheduler or (suite == "mobs" and not any(
        (args.serial_grid, args.sweeps, args.terrain, args.paths, args.bodies))),
        "--scheduler controls grid, paths and bodies and requires mobs")
    require(not args.indexed_hits or suite == "mobs", "Only mobs accepts --indexed-hits")
    require(not args.serial_grid or suite == "mobs", "Only mobs accepts --serial-grid")
    require(not args.sweeps or (suite == "mobs" and not args.serial_grid),
            "--sweeps requires mobs with fused grid")
    require(not args.terrain or (suite == "mobs" and not args.serial_grid and not args.descent),
            "--terrain requires mobs with fused grid and no descent override")
    resources = args.resources.resolve()
    live = suite in ("mobs", "chunks")
    if live:
        require((resources / "facts.json").is_file() and (resources / "worldgen").is_dir(),
                f"Missing prepared {lab.VERSION} resources at {resources}")
    require(args.runs > 0, "Runs must be positive")
    require(not args.output.exists(), f"Output exists: {args.output}")
    workers = args.workers or [n for n in (1, 2, 4, 8) if n <= (os.cpu_count() or 1)]
    if not live:
        require(not args.workers, "Only mobs and chunks accept --workers")
        workers = [None]
    else:
        require(valid_workers(suite, workers) and workers[-1] <= (os.cpu_count() or 1),
                "Start with 1 and increase up to the host CPU count (8 maximum for mobs)")
    revision = command("git", "rev-parse", "HEAD")
    dirty = bool(command("git", "status", "--porcelain"))
    exe = build(suite, args.turn_profile)
    host = {"os": platform.system(), "arch": platform.machine(), "cpu": platform.processor(),
            "logical": os.cpu_count(), "rustc": command("rustc", "-V")}
    report = {"format": 1, "suite": suite, "revision": revision, "dirty": dirty,
              "host": host, "binary_sha256": digest(exe), "runs": args.runs,
              "workers": workers, "records": []}
    if args.turn_profile:
        report["turn_profile"] = True
        report["descent"] = args.descent or "fast"
    if live:
        report["resources_sha256"] = resource_key(resources)
    if suite == "chunks":
        report["snapshots"] = [run_once(exe, suite, resources, w, True) for w in workers]
        check_snapshots(report)
    for i in range(args.runs):
        offset = i % len(workers)
        for w in workers[offset:] + workers[:offset]:
            print(f"{suite} {i+1}/{args.runs}, workers={w or 'internal'}", file=sys.stderr)
            raw = run_once(exe, suite, resources, w, descent=args.descent, scene=args.scene or "flat",
                           serial_grid=args.serial_grid, sweeps=args.sweeps, terrain=args.terrain,
                           population=args.population or 1500, bodies=args.bodies, paths=args.paths,
                           indexed_hits=args.indexed_hits, scheduler=args.scheduler)
            report["records"].append({"workers": w, "raw": raw})
    require(command("git", "rev-parse", "HEAD") == revision and digest(exe) == report["binary_sha256"],
            "Revision or executable changed during the run")
    if live:
        require(resource_key(resources) == report["resources_sha256"], "Resource inputs changed")
    return report


def check_snapshots(report):
    checks = report["snapshots"]
    require(len(checks) == len(report["workers"]) and checks, "Missing snapshot runs")
    for w, pair in zip(report["workers"], checks):
        for phase in ("terrain", "decorated"):
            require(len(pair[phase]) == 64 and pair[phase] == checks[0][phase],
                    f"{phase} snapshot mismatch at {w} workers")


def normalize(suite, raw, w):
    """Return nanoseconds per batch/step/tick and a repeatability signature."""
    rows = {}
    if suite == "scaling":
        lanes = raw["lanes"]
        require(lanes == [n for n in (1, 2, 4, 8) if n <= raw["available"]] and lanes,
                "Inconsistent scaling lanes")
        for item in raw["results"]:
            name = item["workload"]
            require(name in PROBES and (name, 1) not in rows, "Unexpected or duplicate probe")
            for n, samples in zip(lanes, item["samples_ns"], strict=True):
                require(len(samples) == 9, "Incomplete scaling samples")
                rows[name, n] = samples
        require(len(rows) == len(lanes) * len(PROBES), "Missing scaling probe")
        return rows, raw["available"]
    if suite == "ticks":
        require(raw["benchmark"] == "level_ticks_bench" and raw["loaded_chunks"] == 10000
                and raw["max_ticks_per_step"] == 500001, "Unexpected tick fixture")
        for mode in raw["modes"]:
            due = mode["due_ticks_per_step"]
            for phase in ("begin", "full"):
                samples = mode[f"{phase}_tick_ns_per_step"]["samples"]
                require(len(samples) == raw["repeats"], "Incomplete tick samples")
                rows[f"{phase}/{due}", 1] = samples
        require(sorted(m["due_ticks_per_step"] for m in raw["modes"]) == [0, 10000, 500000],
                "Unexpected tick loads")
        return rows, raw["repeats"]
    if suite == "mobs":
        require(raw["benchmark"] == "mob_tick_bench" and raw["seed"] == 1234
                and raw["mobs"] in (1500, 6000) and raw["ticks_per_repeat"] == 80
                and raw["warmup_ticks"] == 20 and raw["spawning"] is False,
                "Unexpected mob fixture")
        signature = raw["repeat_hash"], raw["repeat_entities"]
        repeats = raw["repeats_detail"]
        require(raw["deterministic"] is True and len(repeats) == raw["repeats"] == 5
                and signature[0] and signature[1] > 0
                and all((r["hash"], r["entities"]) == signature for r in repeats),
                f"Mob state diverged at {w} workers")
        signature += (raw["mobs"],)
        if "tick_columns" in raw or any("tick_samples_ns" in r for r in repeats):
            require(raw.get("tick_columns") == TICK_COLUMNS, "Unexpected tick columns")
            for repeat in repeats:
                samples = repeat.get("tick_samples_ns")
                require(isinstance(samples, list) and len(samples) == raw["ticks_per_repeat"]
                        and all(isinstance(row, list) and len(row) == len(TICK_COLUMNS)
                                and all(type(t) is int and t >= 0 for t in row) and row[0] > 0
                                for row in samples), "Invalid per-tick timings")
        terrain = raw.get("terrain_motion")
        bodies = raw.get("body_mode")
        paths = raw.get("path_mode")
        scheduler = raw.get("scheduler")
        scheduled = raw.get("scheduled_terrain", False)
        require(type(scheduled) is bool and (not scheduled or scheduler in ("adaptive", "verify")),
                "Invalid terrain scheduler")
        if scheduler is not None:
            require(scheduler in ("static", "adaptive", "verify")
                    and raw.get("serial_collision_grid") is False
                    and "path_mode" in raw and "body_mode" in raw
                    and paths is None and bodies is None and terrain is None
                    and not raw.get("parallel_sweeps"),
                    "Invalid scheduler configuration")
        require(paths is None or (paths in PATH_MODES and raw.get("serial_collision_grid") is False),
                "Invalid path mode")
        if "indexed_hits" in raw:
            enabled = raw["indexed_hits"]
            require(type(enabled) is bool and all(
                type(t.get("combat_lookups")) is int and t["combat_lookups"] >= 0
                and (enabled or t["combat_lookups"] == 0) for t in repeats),
                "Invalid combat lookups")
        require(bodies is None or (bodies in BODY_MODES and raw.get("serial_collision_grid") is False),
                "Invalid body mode")
        require(terrain is None or (terrain in TERRAIN_MODES and raw.get("serial_collision_grid") is False),
                "Invalid terrain mode")
        sweeps = raw.get("parallel_sweeps", False)
        require(type(sweeps) is bool and (not sweeps or raw.get("serial_collision_grid") is False),
                "Invalid sweep mode")
        if "serial_collision_grid" in raw:
            serial = raw["serial_collision_grid"]
            require(type(serial) is bool, "Invalid collision grid mode")
            for phase in ("creature_snapshot", "creature_collision_prepare"):
                timings = raw.get("phases", {}).get(phase, {}).get("samples_ns_per_tick")
                require(isinstance(timings, list) and len(timings) == len(repeats)
                        and all(type(x) in (int, float) and math.isfinite(x) and x >= 0 for x in timings),
                        "Invalid collision preparation timings")
            for repeat in repeats:
                shared = repeat.get("shared_collision_grids")
                require(type(shared) is int and 0 <= shared <= raw["ticks_per_repeat"]
                        and (not shared or (not serial and w >= 4)), "Invalid helper grid count")
                if scheduler:
                    plans = repeat.get("dispatch")
                    require(isinstance(plans, list) and len(plans) == raw["ticks_per_repeat"]
                            and all(p in ("ordered", "starts", "bodies", "pursuits") for p in plans)
                            and sum(p != "ordered" for p in plans) == shared
                            and (w >= 8 or not any(p in ("bodies", "pursuits") for p in plans)),
                            "Invalid scheduler dispatch")
                if "terrain_motion" in raw:
                    masks, moves = repeat.get("terrain_masks"), repeat.get("terrain_moves")
                    require(type(masks) is int and masks >= 0 and type(moves) is int and moves >= 0
                            and (not masks or ((terrain or scheduled) and shared)) and (not moves or masks),
                            "Invalid terrain counters")
                if "path_mode" in raw:
                    counts = repeat.get("path_counts")
                    require(isinstance(counts, list) and len(counts) == raw["ticks_per_repeat"]
                            and all(isinstance(pair, list) and len(pair) == 2
                                    and all(type(x) is int and x >= 0 for x in pair)
                                    and (not any(pair) or (pair[0] and shared and
                                        (paths or (scheduler and plans[i] != "ordered"))))
                                    for i, pair in enumerate(counts)), "Invalid path counts")
                if "body_mode" in raw:
                    hits = repeat.get("body_hits")
                    measured = bodies or (scheduler and any(p in ("bodies", "pursuits") for p in plans))
                    require(type(hits) is int and hits >= 0 and (not hits or (measured and shared)),
                            "Invalid body hit count")
                if "parallel_sweeps" in raw:
                    hits = repeat.get("sweep_hits")
                    require(type(hits) is int and hits >= 0 and (not hits or (sweeps and shared)),
                            "Invalid sweep hit count")
        scene = raw.get("scene", "flat")
        require(scene in MOB_SCENES, "Unknown mob scene")
        name = "mob_tick"
        if scene in ("contacts", "factory"):
            name = f"mob_{scene}"
            outcomes = [(r["contacts"]["cross_chunk_stops"], r["contacts"]["cross_chunk_steps"])
                        for r in repeats]
            require(all(type(stops) is int and 0 < stops <= 48 * raw["ticks_per_repeat"]
                        and type(steps) is int and 0 < steps <= 48 for stops, steps in outcomes)
                    and len(set(outcomes)) == 1, "Missing or inconsistent cross-chunk contacts")
            signature += outcomes[0]
        if scene == "factory":
            updates = [r["factory"].get("path_updates", False) for r in repeats]
            require(all(type(flag) is bool and flag is updates[0] for flag in updates)
                    and (not paths or updates[0]), "Inconsistent factory path updates")
            signature += (updates[0],)
            keys = ("writes", "crossings", "press_stops", "press_releases")
            cycles = [tuple(r["factory"][key] for key in keys) for r in repeats]
            # 80 ticks, 24 moving assemblies, eight gates and five closed ticks.
            require(all(all(type(v) is int for v in cycle)
                        and cycle == (21840, 237, 40, 8) for cycle in cycles),
                    "Missing or inconsistent factory motion")
            signature += cycles[0]
        return {(name, w): [r["total_ns_per_tick"] for r in repeats]}, signature
    require(suite == "chunks" and len(raw) == 2, "Expected two chunk phases")
    for phase, count in (("proto", 256), ("decorate", 196)):
        record = next((r for r in raw if r["phase"] == phase), None)
        require(record and record["chunks"] == count, f"Invalid {phase} batch")
        if phase == "proto":
            require(record["threads"] == w, "Chunk worker count mismatch")
        rows[phase, w] = [record["wall_s"] * 1e9]
    return rows, None


def analyze(report):
    """Validate all runs before pooling samples. Also read the two original baselines."""
    if isinstance(report, list):
        report = {"suite": "scaling", "runs": len(report), "workers": [None],
                  "records": [{"workers": None, "raw": r} for r in report]}
    elif report.get("benchmark") == "level_ticks_bench":
        report = {"suite": "ticks", "runs": 1, "workers": [None],
                  "records": [{"workers": None, "raw": report}]}
    else:
        require(report["format"] == 1, "Unsupported report format")
    suite, workers = report["suite"], report["workers"]
    if suite in ("mobs", "chunks"):
        require(valid_workers(suite, workers), "Missing or invalid worker baseline")
    else:
        require(workers == [None], "Unexpected worker configuration")
    if suite == "chunks":
        check_snapshots(report)
    counts = dict.fromkeys(workers, 0)
    pool = {}
    signature = None
    for i, record in enumerate(report["records"]):
        w = record["workers"]
        counts[w] += 1
        rows, state = normalize(suite, record["raw"], w)
        if suite == "mobs":
            require(record["raw"].get("scheduler") == report["records"][0]["raw"].get("scheduler"),
                    "Mixed scheduler modes")
            require(record["raw"].get("scheduled_terrain", False) ==
                    report["records"][0]["raw"].get("scheduled_terrain", False),
                    "Mixed terrain scheduling")
            require(record["raw"].get("body_mode") == report["records"][0]["raw"].get("body_mode"),
                    "Mixed body modes")
            require(record["raw"].get("path_mode") == report["records"][0]["raw"].get("path_mode"),
                    "Mixed path modes")
            require(record["raw"].get("indexed_hits", False) is
                    report["records"][0]["raw"].get("indexed_hits", False), "Mixed combat modes")
            require(record["raw"].get("tick_columns") == report["records"][0]["raw"].get("tick_columns"),
                    "Mixed per-tick instrumentation")
            require(record["raw"].get("terrain_motion") ==
                    report["records"][0]["raw"].get("terrain_motion"), "Mixed terrain modes")
            require(record["raw"].get("parallel_sweeps") is
                    report["records"][0]["raw"].get("parallel_sweeps"), "Mixed sweep modes")
            require(record["raw"].get("serial_collision_grid") is
                    report["records"][0]["raw"].get("serial_collision_grid"),
                    "Mixed collision grid modes")
        if i == 0:
            signature = state
        require(state == signature, f"Inconsistent {suite} results at {w} workers")
        for key, samples in rows.items():
            require(isinstance(samples, list) and samples and all(
                type(x) in (float, int) and math.isfinite(x) and x > 0 for x in samples),
                f"Invalid timing for {key}")
            pool.setdefault(key, []).extend(samples)
    require(pool and all(n == report["runs"] for n in counts.values()), "Incomplete series")
    if suite == "chunks":
        signature = report["snapshots"][0]
    if report.get("turn_profile"):
        require(suite == "mobs", "Unexpected turn profile")
        turn_samples(report)
    return pool, signature


MOVE_STAGES = ("MoveEntities", "MoveResolve", "MovePosition", "MoveSupport", "MoveFinish")
MOVE_COUNTS = ("empty_entities", "zero_input", "blocked_descent", "horizontal_clip", "chunk_crossings")


def check_movement(repeat, descent=None, ticks=80):
    profile = repeat["turn_profile"]
    if "movement" not in repeat and not any(k.startswith("Move") for k in profile):
        return  # Original twelve-phase profiles.
    require("movement" in repeat and all(k in profile for k in ("MoveSetup", *MOVE_STAGES)),
            "Incomplete movement profile")
    counts = repeat["movement"]
    calls = profile["MoveResolve"]["calls"]
    require(profile["MoveSetup"]["calls"] >= calls
            and all(profile[k]["calls"] == calls for k in MOVE_STAGES), "Inconsistent move stages")
    require(all(type(counts[k]) is int and 0 <= counts[k] <= calls for k in MOVE_COUNTS)
            and counts["zero_input"] + counts["blocked_descent"] <= calls,
            "Invalid movement counters")
    boxes = counts["entity_boxes"]
    nonempty = calls - counts["empty_entities"]
    require(type(boxes) is int and boxes >= nonempty and (nonempty or boxes == 0),
            "Invalid movement box count")
    if descent or "blocked_resolve_ns" in counts:
        ns, fast = counts["blocked_resolve_ns"], counts["fast_descents"]
        require(type(ns) is int and 0 <= ns <= round(profile["MoveResolve"]["ns_per_tick"] * ticks)
                and type(fast) is int and 0 <= fast <= counts["blocked_descent"]
                and (descent != "reference" or fast == 0), "Invalid descent measurements")


def check_work(repeat, ticks):
    rows = repeat["work"]
    require(len(rows) == ticks, "Incomplete per-tick work profile")
    for row, (_, calls) in zip(rows, repeat["turn_profile"]["PathSearch"]["samples"]):
        searches = row["searches"]
        events = row["events"]
        require(all(len(v) == 4 and all(type(x) is int and x >= 0 for x in v)
                    and v[0] and v[2] <= v[1] <= v[0] * v[2] for v in searches.values())
                and sum(v[0] for v in searches.values()) == calls, "Invalid search profile")
        require(all(len(v) == 2 and all(type(x) is int and x >= 0 for x in v)
                    and v[0] for v in events.values()), "Invalid event profile")
        stages = row["post_ns"]
        require(all(type(x) is int and x >= 0 for x in stages.values())
                and sum(v[1] for v in events.values()) <= sum(stages.values()),
                "Invalid post-loop times")


def work_medians(repeats, tick):
    """Include zeroes for groups absent from a repeat."""
    rows = [r["work"][tick - 1] for r in repeats]
    for group, size in (("searches", 4), ("events", 2), ("post_ns", 1)):
        for key in sorted({k for row in rows for k in row[group]}):
            values = [row[group].get(key, [0] * size if size > 1 else 0) for row in rows]
            yield group, key, ([median(values)] if size == 1 else list(map(median, zip(*values))))


def turn_samples(report, tick=None):
    """Pool per-repeat exclusive times separately from uninstrumented workloads."""
    pool = {}
    phases = None
    sampled = None
    detailed = "work" in report["records"][0]["raw"]["repeats_detail"][0]
    for record in report["records"]:
        w = record["workers"]
        ticks = record["raw"]["ticks_per_repeat"]
        require(tick is None or 1 <= tick <= ticks, "Tick outside measured range")
        for repeat in record["raw"]["repeats_detail"]:
            profile = repeat["turn_profile"]
            if phases is None:
                phases = profile.keys()
            require(profile.keys() == phases and "Setup" in profile, "Incomplete turn profile")
            total = 0
            for phase, row in profile.items():
                ns, calls = row["ns_per_tick"], row["calls"]
                require(type(ns) in (float, int) and math.isfinite(ns) and ns >= 0
                        and type(calls) is int and calls >= 0, "Invalid turn sample")
                if sampled is None:
                    sampled = "samples" in row
                require(sampled == ("samples" in row), "Incomplete turn samples")
                if sampled:
                    values = row["samples"]
                    require(len(values) == ticks and all(
                        len(pair) == 2 and all(type(x) is int and x >= 0 for x in pair)
                        for pair in values), "Invalid turn tick")
                    require(sum(x for x, _ in values) == round(ns * ticks)
                            and sum(c for _, c in values) == calls, "Inconsistent turn totals")
                require(tick is None or sampled, "No individual turn samples")
                value = ns if tick is None else row["samples"][tick - 1][0]
                pool.setdefault((w, phase), []).append(value)
                total += ns
            require(0 < total <= repeat["total_ns_per_tick"], "Invalid exclusive time sum")
            require(("work" in repeat) == detailed, "Mixed work profiles")
            if detailed:
                check_work(repeat, ticks)
            check_movement(repeat, report.get("descent"), record["raw"]["ticks_per_repeat"])
    return pool


MOB_SCENES = ("flat", "contacts", "factory")
BODY_MODES = ("serial", "parallel", "verify")
PATH_MODES = BODY_MODES + ("refresh", "refresh-serial", "refresh-verify",
                           "melee", "melee-serial", "melee-verify",
                           "starts", "filtered", "filtered-verify")
TICK_COLUMNS = ["total", "factory_motion", "tick_blocks", "tick_mobs",
                "creature_snapshot", "creature_prepare", "creature_loop"]


def tick_stats(rows):
    """Nearest ranks across individual ticks. Keep the worst tick's own phases."""
    ordered = sorted(rows, key=lambda row: row[0])
    n = len(ordered)
    stats = {f"p{p}": ordered[(p * n - 1) // 100][0] for p in (50, 95, 99)}
    return dict(stats, maximum=ordered[-1][0], over=sum(row[0] > 50_000_000 for row in ordered),
                n=n, worst=dict(zip(TICK_COLUMNS, ordered[-1], strict=True)))


def show_ticks(report):
    first = report["records"][0]["raw"]
    if "tick_columns" not in first:
        return
    print(f"Individual ticks ({first['mobs']} mobs, ms, nearest rank)")
    print("lanes      p50      p95      p99      max    >50ms / ticks")
    for w in report["workers"]:
        stats = tick_stats(row for r in report["records"] if r["workers"] == w
                           for repeat in r["raw"]["repeats_detail"] for row in repeat["tick_samples_ns"])
        times = " ".join(f"{stats[k] / 1e6:8.3f}" for k in ("p50", "p95", "p99", "maximum"))
        print(f"{w:5} {times}    {stats['over']}/{stats['n']}")
        print("  Max tick spans (nested, ms) " + ", ".join(
            f"{k} {v / 1e6:.3f}" for k, v in stats["worst"].items() if k != "total"))


TERRAIN_MODES = ("cached", "verify", "serial", "rebuild", "local", "local-verify")


def show_grid(report):
    if "serial_collision_grid" not in report["records"][0]["raw"]:
        return
    print("Snapshot, collision grid and indexes (median us/tick, helper builds / ticks)")
    for w in report["workers"]:
        runs = [r["raw"] for r in report["records"] if r["workers"] == w]
        # The grid can be inside either span. Pair repeats before taking the median.
        ns = [a + b for run in runs for a, b in zip(
            run["phases"]["creature_snapshot"]["samples_ns_per_tick"],
            run["phases"]["creature_collision_prepare"]["samples_ns_per_tick"], strict=True)]
        shared = sum(t["shared_collision_grids"] for run in runs for t in run["repeats_detail"])
        ticks = sum(run["ticks_per_repeat"] * run["repeats"] for run in runs)
        extra = ""
        if runs[0].get("parallel_sweeps"):
            hits = sum(t["sweep_hits"] for run in runs for t in run["repeats_detail"])
            extra = f"  {hits} planned sweeps used"
        if mode := runs[0].get("terrain_motion") or ("scheduled" if runs[0].get("scheduled_terrain") else None):
            masks = sum(t["terrain_masks"] for run in runs for t in run["repeats_detail"])
            moves = sum(t["terrain_moves"] for run in runs for t in run["repeats_detail"])
            extra += f"  {mode} terrain, {masks} masks built, {moves} moves resolved"
        if runs[0].get("indexed_hits"):
            lookups = sum(t["combat_lookups"] for run in runs for t in run["repeats_detail"])
            extra += f"  {lookups} indexed combat lookups"
        if mode := runs[0].get("scheduler"):
            plans = [p for r in runs for t in r["repeats_detail"] for p in t["dispatch"]]
            extra += f"  {mode} " + " ".join(f"{p}={plans.count(p)}" for p in sorted(set(plans)))
        if mode := runs[0].get("path_mode") or runs[0].get("scheduler"):
            pairs = [pair for run in runs for t in run["repeats_detail"] for pair in t["path_counts"]]
            plans, hits = map(sum, zip(*pairs))
            extra += f"  {mode} paths, {plans} searches, {hits} results used"
        if mode := runs[0].get("body_mode"):
            hits = sum(t["body_hits"] for run in runs for t in run["repeats_detail"])
            extra += f"  {mode} bodies, {hits} measurements used"
        print(f"{w:5} {median(ns) / 1000:12.3f} {shared}/{ticks}{extra}")


def show_turns(report):
    samples = turn_samples(report)
    print("Instrumented turns (exclusive median us/tick)")
    for w in report["workers"]:
        rows = [(median(values), phase) for (worker, phase), values in samples.items() if worker == w]
        for ns, phase in sorted(rows, reverse=True):
            print(f"{phase:<20} {w:5} {ns / 1000:12.3f}")
        if (w, "MoveResolve") in samples:
            repeats = [r for record in report["records"] if record["workers"] == w
                       for r in record["raw"]["repeats_detail"]]
            totals = [sum(r["turn_profile"][phase]["ns_per_tick"]
                          for phase in ("MoveSetup", *MOVE_STAGES)) for r in repeats]
            print(f"  do_move median {median(totals) / 1000:.3f} us/tick")
            calls = sum(r["turn_profile"]["MoveResolve"]["calls"] for r in repeats)
            print(f"  resolved moves across repeats {calls}")
            for key in (*MOVE_COUNTS, "entity_boxes"):
                print(f"  {key} {sum(r['movement'][key] for r in repeats)}")
            if "blocked_resolve_ns" in repeats[0]["movement"]:
                ticks = report["records"][0]["raw"]["ticks_per_repeat"]
                blocked = median(r["movement"]["blocked_resolve_ns"] for r in repeats)
                print(f"  blocked resolution median {blocked / ticks / 1000:.3f} us/tick")
                print(f"  fast descents {sum(r['movement']['fast_descents'] for r in repeats)}")


def compare(base, candidate):
    require("verify" not in (base.get("descent"), candidate.get("descent")),
            "Verification timings are not performance samples")
    require(base.get("turn_profile", False) == candidate.get("turn_profile", False),
            "Incompatible turn instrumentation")
    for key in ("format", "suite", "workers", "host", "runs"):
        require(base[key] == candidate[key], f"Incompatible {key}")
    if base["suite"] in ("chunks", "mobs"):
        require(base["resources_sha256"] == candidate["resources_sha256"], "Resource inputs differ")
    before, state = analyze(base)
    after, current = analyze(candidate)
    if base["suite"] == "mobs":
        require(all(r["records"][0]["raw"].get(key) not in ("verify", "refresh-verify", "melee-verify", "filtered-verify")
                    for r in (base, candidate) for key in ("body_mode", "path_mode", "scheduler")),
                "Verification timings are not performance samples")
        require(all(r["records"][0]["raw"].get("terrain_motion") not in ("verify", "local-verify")
                    for r in (base, candidate)),
                "Verification timings are not performance samples")
    if base.get("turn_profile"):
        require(("work" in base["records"][0]["raw"]["repeats_detail"][0])
                == ("work" in candidate["records"][0]["raw"]["repeats_detail"][0]),
                "Different work instrumentation")
        require(turn_samples(base).keys() == turn_samples(candidate).keys(),
                "Incompatible turn phases")
    require(state == current and before.keys() == after.keys(), "Workload or result changed")
    changes = {}
    for key, samples in before.items():
        old = median(samples)
        changes[key] = 100 * (median(after[key]) - old) / old
    return changes


def show(pool, changes=None):
    print(f"{'workload':<20} {'lanes':>5} {'n':>5} {'median us':>14} {'MAD us':>12} {'speedup':>9}"
          + ("     delta" if changes else ""))
    for key, samples in sorted(pool.items()):
        name, w = key
        m = median(samples)
        mad = median(abs(x - m) for x in samples)
        speedup = median(pool[name, 1]) / m
        print(f"{name:<20} {w:5} {len(samples):5} {m/1000:14.5f} {mad/1000:12.5f} {speedup:8.4f}x"
              + (f" {changes[key]:+8.2f}%" if changes else ""))


def main(argv=None):
    parser = argparse.ArgumentParser(description=__doc__)
    sub = parser.add_subparsers(dest="action", required=True)
    run = sub.add_parser("run", help="Build and measure a release example")
    run.add_argument("suite", choices=EXAMPLES)
    run.add_argument("output", type=Path)
    run.add_argument("--runs", type=int, default=3)
    run.add_argument("--workers", type=int, nargs="+")
    run.add_argument("--scene", choices=MOB_SCENES, help="Mob fixture layout")
    run.add_argument("--population", type=int, choices=(1500, 6000), help="Initial mob count")
    run.add_argument("--bodies", choices=BODY_MODES, help="Precompute living environment measurements")
    run.add_argument("--paths", choices=PATH_MODES, help="Precompute ground pursuits or route refreshes")
    run.add_argument("--scheduler", choices=("static", "adaptive", "verify"),
                     help="Compare old thresholds with game scheduling or validate its results")
    run.add_argument("--indexed-hits", action="store_true", help="Validate snapshot slots during combat")
    run.add_argument("--serial-grid", action="store_true",
                     help="Build the collision grid on the server without changing other tick phases")
    run.add_argument("--sweeps", action="store_true",
                     help="Compute motion candidates on snapshot workers when eligible")
    run.add_argument("--terrain", choices=TERRAIN_MODES,
                     help="Ground movement with global or local invalidation, verification or rebuilds")
    run.add_argument("--turn-profile", action="store_true", help="Time exclusive mob turn phases")
    run.add_argument("--descent", choices=("fast", "reference", "verify"),
                     help="Select the movement resolver in a turn profile")
    run.add_argument("--resources", type=Path, default=lab.RESOURCES)
    summary = sub.add_parser("summary")
    summary.add_argument("input", type=Path)
    summary.add_argument("--turn-ticks", type=int, nargs="+", help="One-based measured ticks")
    diff = sub.add_parser("compare", help="Positive deltas mean slower")
    diff.add_argument("base", type=Path)
    diff.add_argument("input", type=Path)
    diff.add_argument("--fail-over", type=float, metavar="PERCENT")
    args = parser.parse_args(argv)
    try:
        if args.action == "run":
            report = collect(args)
            pool, _ = analyze(report)
            args.output.parent.mkdir(exist_ok=True, parents=True)
            if report["dirty"]:
                print("Warning: local changes present at build time", file=sys.stderr)
            with args.output.open("x", encoding="utf-8") as f:
                json.dump(report, f, allow_nan=False)
                f.write("\n")
            show(pool)
        else:
            report = json.loads(args.input.read_text(encoding="utf-8-sig"))
            pool, _ = analyze(report)
            if args.action == "summary":
                show(pool)
            else:
                base = json.loads(args.base.read_text(encoding="utf-8-sig"))
                require(isinstance(base, dict) and isinstance(report, dict)
                        and "format" in base and "format" in report,
                        "Compare requires two versioned run reports")
                deltas = compare(base, report)
                show(pool, deltas)
                if args.fail_over is not None:
                    require(math.isfinite(args.fail_over) and args.fail_over >= 0, "Invalid threshold")
                    if max(deltas.values()) > args.fail_over:
                        return 1
        if isinstance(report, dict) and report.get("suite") == "mobs":
            if args.action == "compare" and "tick_columns" in base["records"][0]["raw"]:
                print("Baseline")
                show_ticks(base)
                print("Candidate")
            show_ticks(report)
            show_grid(report)
        if ("mob_factory", 1) in pool:
            factory = report["records"][0]["raw"]["repeats_detail"][0]["factory"]
            print(f"Factory writes {factory['writes']}, crossings {factory['crossings']}, "
                  f"press stops {factory['press_stops']}, releases {factory['press_releases']}")
        if ("mob_contacts", 1) in pool or ("mob_factory", 1) in pool:
            counts = report["records"][0]["raw"]["repeats_detail"][0]["contacts"]
            print(f"Cross-chunk stops per repeat {counts['cross_chunk_stops']}, "
                  f"first-tick steps {counts['cross_chunk_steps']}")
        if isinstance(report, dict) and report.get("turn_profile") and args.action != "compare":
            show_turns(report)
        if getattr(args, "turn_ticks", None):
            require(report.get("turn_profile"), "Expected a turn profile")
            for tick in args.turn_ticks:
                print(f"Tick {tick}, median exclusive ms and call count")
                for (width, phase), samples in sorted(turn_samples(report, tick).items()):
                    calls = [r["turn_profile"][phase]["samples"][tick - 1][1]
                             for item in report["records"] if item["workers"] == width
                             for r in item["raw"]["repeats_detail"]]
                    print(f"{width:2} {phase:18} {median(samples)/1e6:9.4f} {median(calls):8g}")
                if "work" in report["records"][0]["raw"]["repeats_detail"][0]:
                    print("Median ms, calls, nodes popped, largest search (nodes)")
                    for width in report["workers"]:
                        repeats = [r for item in report["records"] if item["workers"] == width
                                   for r in item["raw"]["repeats_detail"]]
                        for group, key, values in work_medians(repeats, tick):
                            *counts, ns = values
                            print(f"{width:2} {group:8} {key:31} {ns/1e6:9.4f}", *counts)
    except (ValueError, KeyError, TypeError, AttributeError, OSError, OverflowError,
            subprocess.SubprocessError) as error:
        print(f"skyline_bench: {error}", file=sys.stderr)
        return 2
    return 0


if __name__ == "__main__":
    sys.exit(main())
