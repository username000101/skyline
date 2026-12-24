"""Measure offscreen exploration and immediate return after expanding a settled view."""
import argparse
import json
import math
from pathlib import Path
import shutil
import socket
import subprocess
import tempfile

if __package__:
    from . import perf_bench as pb, skyline_bench as bench
else:
    import perf_bench as pb
    import skyline_bench as bench


def summarize(leg):
    frames = sorted(leg["frame_ms"])
    bench.require(frames and all(math.isfinite(t) and t >= 0 for t in frames) and sum(frames) > 0,
                  "Invalid frame times")
    return dict(frames=len(frames), fps=1000 * len(frames) / sum(frames),
                p50=frames[math.ceil(.50 * len(frames)) - 1],
                p95=frames[math.ceil(.95 * len(frames)) - 1],
                p99=frames[math.ceil(.99 * len(frames)) - 1],
                maximum=frames[-1], over50=sum(t > 50 for t in frames))


def fly(control, pid, distance, lod, detail, profile):
    pb.poll(control, lambda s: s.get("player") and s.get("renderer", {}).get("drawn_sections", 0) > 0, 120)
    control("tp -960 150 -176")
    control("fly -960 150 -176 -960 150 -176 0.1 30")
    pb.wait_loaded(control, lambda pos: math.dist(pos, [-960, 150, -176]) < 3,
                   90, min_chunks=pb.view_chunks(10))
    start, _ = pb.poll(control, lambda s: s["renderer"]["drawn_sections"] > 0, 60)
    bench.require(start["render_distance"] == 10 and start["lod"]["effective_distance"] == 0,
                  "Unexpected warmup view")
    if profile:
        control("profile start --no-samples --timeline")
    control(f"render-distance {distance}")
    control(f"lod-distance {lod}")
    legs = []
    for z, end in [(-176, 336), (336, -176)]:
        if profile:
            control("profile mark " + ("out" if z == -176 else "back"))
        raw = control(f"fly -960 150 {z} -960 150 {end} 16 30 raw", timeout=90)
        status = control("status")
        bench.require(status["render_distance"] == distance and status["lod"]["effective_distance"] == lod
                      and status["screen"] == "playing"
                      and status["lod"]["source"] == ("integrated" if lod else "none")
                      and status["lod"]["far_detail"] == detail
                      and math.dist(status["player"]["position"], [-960, 150, end]) < 3,
                      "View or route changed")
        legs.append(dict(raw=raw, summary=summarize(raw), status=status, rss=pb.rss_bytes(pid)))
    capture = control("profile stop")["path"] if profile else None
    return dict(start=start, legs=legs, capture=capture)


def run(exe, output, distance, lod, detail, profile):
    with tempfile.TemporaryDirectory(prefix="sky-view-") as tmp:
        root = Path(tmp)
        env = bench.isolated(root, None)
        env["HORIZON_PARALLEL_TICK"] = "1"
        game = root / "game"
        pb.write_options(game, 10)
        (game / "horizon-graphics.txt").write_text(f"preset:custom\nlodDistance:0\nfarDetail:{detail}\n")
        endpoint = root / ("ctl.sock" if hasattr(socket, "AF_UNIX") else "ctl.json")
        control = pb.Control(endpoint)
        cmd = [exe, "--offscreen", "--developer-single-player", "--resources", bench.lab.RESOURCES,
               "--game-dir", game, "--world", "Explore", "--creative", "--seed", "1234",
               "--control-socket", endpoint, "--no-pause", "--weather", "clear", "--time", "6000"]
        with output.with_suffix(".log").open("x") as log:
            proc = subprocess.Popen(cmd, cwd=game, env=env, stdout=log, stderr=subprocess.STDOUT)
            try:
                result = fly(control, proc.pid, distance, lod, detail, profile)
                if profile:
                    report, = root.rglob(Path(result["capture"]).name)
                    shutil.copyfile(report, output.with_suffix(".hzperf"))
            finally:
                if proc.poll() is None:
                    try:
                        control("quit", timeout=30)
                        proc.wait(timeout=90)
                    except (OSError, ValueError, RuntimeError, subprocess.TimeoutExpired):
                        if proc.poll() is None:
                            proc.terminate()
                            proc.wait(timeout=30)
            bench.require(proc.returncode == 0, f"Client exited with {proc.returncode}")
        return result


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("output", type=Path)
    parser.add_argument("--game", type=Path, default=bench.ROOT / "target/release/horizon-client")
    parser.add_argument("--distances", type=int, nargs="+", default=[16, 32, 64, 128])
    parser.add_argument("--lod", type=int, default=0)
    parser.add_argument("--detail", choices=["full", "reduced"], default="full")
    parser.add_argument("--profile", action="store_true", help="save a client and server timeline beside each JSON")
    args = parser.parse_args()
    exe = args.game.resolve(strict=True)
    meta = dict(runner_revision=bench.command("git", "rev-parse", "HEAD"), binary=bench.digest(exe),
                resources=bench.resource_key(bench.lab.RESOURCES), lod=args.lod, detail=args.detail)
    args.output.mkdir(parents=True, exist_ok=False)
    for i, distance in enumerate(args.distances):
        path = args.output / f"{i}-{distance}.json"
        data = run(exe, path, distance, args.lod, args.detail, args.profile)
        path.write_text(json.dumps(dict(meta, distance=distance, **data)), encoding="utf-8")
        print(path.name, [leg["summary"] for leg in data["legs"]], flush=True)


if __name__ == "__main__":
    main()
