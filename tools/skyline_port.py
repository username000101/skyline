"""Skyline port coverage, independent of upstream issue ranking."""
from fnmatch import fnmatchcase
import json
import os
from pathlib import Path
import subprocess
import sys
import tempfile

try:
    from . import vanilla_map
except ImportError:
    import vanilla_map


# Vanilla outer class names catch dependencies even when a Rust comment
# or parity oracle no longer mentions them. Bare paths are relative to client/src.
AREAS = {
    "snapshot": ("ServerLevel EntityTickList Mob",
                 "parallel.rs game/mobs/creatures/mod.rs game/mobs/creatures/borrowed_tick.rs "
                 "game/mobs/creatures/scheduler.rs mobs/ai.rs crates/horizon-threads/src/*",
                 "scheduler and ordered replay"),
    "contacts": ("Entity AABB EntitySection EntitySectionStorage",
                 "mobs.rs mobs/seen_grid.rs mobs/seen_grid/pairs.rs mobs/seen_grid/sweeps.rs",
                 "convoy and ordered pushes"),
    "terrain": ("Entity BlockBehaviour CollisionGetter Shapes VoxelShape",
                "mobs/living.rs mobs/seen_grid/terrain.rs", "factory masks, descent and seam steps"),
    "bodies": ("LivingEntity FluidState FlowingFluid",
               "mobs/living/fluid_heights.rs mobs/seen_grid/bodies.rs", "fluid, eye and fire probes"),
    "navigation": ("PathNavigation PathFinder WalkNodeEvaluator MeleeAttackGoal GoalSelector",
                   "mobs/nav.rs mobs/nav/* mobs/path.rs mobs/goals.rs mobs/villager_brain.rs mobs/world.rs",
                   "split navigation and AI parity"),
    "combat": ("LivingEntity DamageSource Enchantment MaceItem",
               "game/items/combat.rs game/items/enchant_effects.rs game/items/mace.rs game/mobs/creaking.rs",
               "slot identity, damage and RNG order"),
    "worldgen": ("ChunkGenerator NoiseBasedChunkGenerator RandomState DensityFunctions LevelTicks",
                 "crates/horizon-world/src/worldgen.rs crates/horizon-world/src/worldgen/* "
                 "crates/horizon-client-render/src/streaming.rs crates/horizon-client-render/src/streaming/flight_return.rs "
                 "crates/horizon-client-render/src/lod.rs crates/horizon-client-render/src/lod/* "
                 "vanillagen.rs vanillagen/*",
                 "seeded chunks, scheduled ticks, redstone, flight reversal, fringe order, retained memory, capped receipts, owner latency, LOD coverage and sample priority"),
    "storage": ("SerializableChunkData ChunkStatus ChunkAccess PalettedContainer DataFixers",
                "save.rs save/* game/mobs/mob_tick_bench/flight.rs crates/horizon-chunk-codec/src/* crates/horizon-world/src/datafix/* "
                "crates/horizon-core/src/paletted.rs crates/horizon-client-render/src/chunk.rs",
                "migrate copies, reopen, compare biomes and decoration progress"),
    "network": ("ClientPacketListener ClientboundLevelChunkPacketData ClientboundChunksBiomesPacket",
                "net.rs game/network/* crates/horizon-protocol/src/* crates/horizon-core/src/paletted.rs "
                "crates/horizon-client-render/src/chunk.rs", "protocol and resolved biome updates"),
    "instrumentation": ("", "game/mobs/mob_tick_bench.rs game/mobs/mob_tick_bench/* "
                        "crates/horizon-client/examples/mob_tick_bench.rs "
                        "crates/horizon-world/examples/chunkgen_bench.rs tools/skyline_bench.py "
                        "tools/skyline_soak.py tools/skyline_flight.py tools/skyline_view.py "
                        "crates/horizon-perf-format/examples/view_trace.rs", "verify benchmark inputs and comparability"),
}


def patterns(area):
    return [p if p.startswith(("crates/", "tools/")) else "crates/horizon-client/src/" + p
            for p in AREAS[area][1].split()]


def impact(diff, mapping, paths=()):
    classes = diff["classes"]
    moved = classes["moved"]
    names = (set(classes["changed"]) | set(classes["added"]) | set(classes["removed"])
             | set(moved) | set(moved.values()))
    blocks = diff["blocks"]
    ids = blocks.get("state_count", ())
    shapes = any(blocks.get(k) for k in ("added", "removed", "changed", "format", "state_ids_shifted"))
    shapes |= isinstance(ids, (list, tuple)) and len(ids) == 2 and ids[0] != ids[1]
    changed = {}
    facts = diff.get("facts", {})
    registries = diff.get("registries", {})
    registry_names = {name for group in registries.values() for name in group}
    kinds = diff.get("data", {}).get("kinds", {})
    signals = {
        "storage": [k for k in ("world_version", "data_pack") if k in facts],
        "network": (["protocol_version"] if "protocol_version" in facts else [])
                   + [k for k in ("packets", "commands", "registries") if any(diff.get(k, {}).values())],
        "worldgen": sorted(k for k in kinds if k.startswith(("worldgen/", "dimension", "tags/worldgen"))),
    }
    for key, areas in {
        "minecraft:entity_type": ("snapshot", "contacts", "bodies", "navigation", "combat"),
        "minecraft:fluid": ("terrain", "bodies", "navigation"),
        "minecraft:worldgen/biome": ("worldgen", "storage"),
        "minecraft:damage_type": ("combat",),
    }.items():
        if key in registry_names:
            for area in areas:
                signals.setdefault(area, []).append(key)
    entries = {name: vanilla_map.lookup(mapping, name) for name in names}
    for area, (outer, _, checks) in AREAS.items():
        globs = patterns(area)
        touched = sorted(path for path in paths if any(fnmatchcase(path, p) for p in globs))
        direct, files, related, harnesses = set(), set(), set(), set()
        for name, entry in entries.items():
            matches = {path for path in entry["rust"] if any(fnmatchcase(path, p) for p in globs)}
            if name.rsplit("/", 1)[-1].split("$")[0] in outer.split():
                direct.add(name)
            if matches:
                files.update(matches)
                related.add(name)
            if matches or name in direct:
                harnesses.update(entry["harnesses"])
        block_review = shapes and area in ("terrain", "bodies", "navigation", "worldgen")
        if direct or related or block_review or touched or signals.get(area):
            changed[area] = dict(direct=sorted(direct), mapped=sorted(related), files=sorted(files),
                                 blocks=block_review, checks=checks, harnesses=sorted(harnesses),
                                 touched=touched, signals=signals.get(area, []))
    return changed


def markdown(areas):
    lines = ["", "## Skyline optimization review", "",
             "Heuristic matches only. Recheck ordered replay even when no dependency matched.", ""]
    for area, info in areas.items():
        reasons = sorted({c.rsplit("/", 1)[-1].split("$")[0] for c in info["direct"]})
        if info["blocks"]:
            reasons.append("block states")
        if info["files"]:
            reasons.append(f"mapped files {len(info['files'])}")
        reasons.extend(info.get("signals", []))
        if info.get("touched"):
            reasons.append(f"changed fork files {len(info['touched'])}")
        lines.append(f"- **{area}** ({', '.join(reasons)}) — {info['checks']}")
        lines.extend(f"  - `{path}`" for path in info.get("touched", [])[:5])
        if len(info.get("touched", [])) > 5:
            lines.append(f"  - Full list in `report.json` under `skyline.{area}.touched`")
    return lines


def candidate_changes(root, base, old, new):
    """Include manual fixes after regen. Treat a rename as removal plus addition."""
    root = Path(root).resolve()
    if not (root / ".git").exists():
        raise ValueError(f"No candidate checkout at {root}")

    def git(*args):
        return subprocess.check_output(["git", *args], cwd=root, encoding="utf-8").strip()

    head = git("rev-parse", "HEAD")
    base = git("rev-parse", "--verify", "--end-of-options", f"{base}^{{commit}}")
    if subprocess.run(["git", "merge-base", "--is-ancestor", base, head], cwd=root).returncode:
        raise ValueError("Candidate does not contain the Skyline base")
    for rev, version in ((base, old), (head, new)):
        if json.loads(git("show", f"{rev}:research-lock.json"))["minecraft"]["version"] != version:
            raise ValueError(f"{rev} does not pin Minecraft {version}")
    changes = git("diff", "--no-renames", "--name-only", base, head).splitlines()
    removed = git("diff", "--no-renames", "--diff-filter=D", "--name-only", base, head).splitlines()
    return dict(base=base, revision=head, dirty=bool(git("status", "--porcelain")),
                changed=changes, removed=removed)


# The inferred set can include hundreds of consumers of Entity. Keep a small
# explicit first pass and retain the complete inferred set in the JSON report.
PARITY = {
    "snapshot": "mob_ai entity_restart_tick_order",
    "contacts": "entity_collision chunk_entity_order",
    "terrain": "entity_move block_collision_scan",
    "bodies": "entity_fluid living_fluid",
    "navigation": "mob_ai mob_rider_navigation",
    "combat": "living_damage damage_source",
    "worldgen": "chunk_generation chunk_stage tick_order redstone",
    "storage": "save_roundtrip retrogen_chunk chunk_status",
    "network": "paletted_container protocol_identifiers",
}


def plan(areas, source=None):
    """Commands are generated by the driver, never read back from a report."""
    convoy = ["tools/skyline_soak.py", "samples", "--convoy", "--workers", "8", "4", "1"]
    checks = {"replay": [*convoy, "--audit"], "timing": convoy}
    if "contacts" in areas:
        checks["contacts"] = [*convoy, "--audit", "--compare-pairs", "--compare-pushes"]
    if "navigation" in areas:
        checks["navigation"] = [*convoy, "--audit", "--split-nav"]
    if {"worldgen", "instrumentation"} & areas.keys():
        checks["chunks"] = ["tools/skyline_bench.py", "run", "chunks", "chunks.json",
                            "--workers", "1", "4", "8"]
    selected = sorted({h for area in areas for h in PARITY.get(area, "").split()})
    if selected:
        checks["parity"] = ["tools/parity.py", *selected]
    touched = {p for info in areas.values() for p in info.get("touched", [])}
    return dict(source=source, removed=sorted(touched.intersection((source or {}).get("removed", []))),
                checks=checks)


def plan_markdown(review):
    source = review["source"]
    lines = ["", "### Skyline validation plan", ""]
    if source:
        lines.append(f"Compared `{source['base'][:12]}` to `{source['revision'][:12]}`.")
        if source["dirty"]:
            lines.append("**Uncommitted changes excluded.** Commit them before running checks.")
    else:
        lines.append("No candidate comparison. Supply --worktree and --base to check inherited paths.")
    if review["removed"]:
        lines.append("**Removed or renamed optimization paths**")
        lines.extend(f"- `{p}`" for p in review["removed"])
    lines += ["", "Run selected checks with `report OLD NEW --worktree PATH --run-skyline NAME`.",
              "The parity shortlist supplements the full mapped harness list in JSON.", ""]
    for name, argv in review["checks"].items():
        status = review.get("results", {}).get(name, {}).get("status", "not run")
        lines.append(f"- **{name}** ({status}) — `python3 {' '.join(argv)}`")
    return lines


def check_args(argv, dest):
    return [str(dest / arg) if arg in ("samples", "chunks.json") else arg for arg in argv]


def results(review, directory, old, new):
    """Only show the most recent matching invocation on the exact candidate."""
    source = review["source"]
    if not source or source["dirty"]:
        return {}
    found = {}
    runs = Path(directory).resolve() / "skyline" / source["revision"]
    for path in sorted(runs.glob("*/result.json"), key=lambda p: p.stat().st_mtime_ns):
        record = json.loads(path.read_text(encoding="utf-8"))
        name = record["check"]
        if (name not in review["checks"] or record["base"] != source["base"]
                or record["revision"] != source["revision"] or (record["old"], record["new"]) != (old, new)
                or record["args"] != check_args(review["checks"][name], path.parent)):
            continue
        ok = record["exit_code"] == 0 and record["unchanged"]
        found[name] = dict(status="pass" if ok else "fail", record=str(path))
    return found


def run_checks(review, names, root, directory, old, new):
    """Run only explicitly selected groups, keeping each invocation separate."""
    source = review["source"]
    if not source or source["dirty"]:
        raise ValueError("Skyline checks require a clean, committed candidate")
    unknown = set(names) - review["checks"].keys()
    if unknown:
        raise ValueError(f"Checks outside this plan: {sorted(unknown)}")
    root = Path(root).resolve()
    directory = Path(directory).resolve() / "skyline" / source["revision"]
    directory.mkdir(parents=True, exist_ok=True)
    if candidate_changes(root, source["base"], old, new) != source:
        raise ValueError("Candidate changed since the report")
    for name in dict.fromkeys(names):
        dest = Path(tempfile.mkdtemp(prefix=name + "-", dir=directory))
        argv = check_args(review["checks"][name], dest)
        print(f"Skyline {name}: {dest}", flush=True)
        with tempfile.TemporaryDirectory() as scratch:
            env = dict(os.environ, PARITY_HOSTS="", HORIZON_NO_AUDIO="1",
                       HORIZON_LAUNCHER_NO_SELF_UPDATE="1")
            for key in ("HORIZON_HOME", "HORIZON_LAUNCHER_HOME", "XDG_DATA_HOME", "XDG_CONFIG_HOME"):
                home = Path(scratch) / key
                home.mkdir()
                env[key] = str(home)
            code = subprocess.run([sys.executable, *argv], cwd=root, env=env).returncode
        same = candidate_changes(root, source["base"], old, new) == source
        result = dict(old=old, new=new, base=source["base"], revision=source["revision"],
                      check=name, args=argv, exit_code=code, unchanged=same)
        (dest / "result.json").write_text(json.dumps(result, indent=2) + "\n", encoding="utf-8")
        if code or not same:
            return code or 1
    return 0
