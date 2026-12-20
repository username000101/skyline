"""Conservative review hints, independent of upstream issue ranking."""
from fnmatch import fnmatchcase

try:
    from . import vanilla_map
except ImportError:
    import vanilla_map


# Vanilla outer class names catch dependencies even when a Rust comment
# or parity oracle no longer mentions them. Paths are relative to client/src.
AREAS = {
    "snapshot": ("ServerLevel EntityTickList Mob",
                 "parallel.rs game/mobs/creatures/mod.rs game/mobs/creatures/borrowed_tick.rs "
                 "game/mobs/creatures/scheduler.rs mobs/ai.rs", "scheduler and ordered replay"),
    "contacts": ("Entity AABB EntitySection EntitySectionStorage",
                 "mobs.rs mobs/seen_grid.rs mobs/seen_grid/pairs.rs", "convoy and ordered pushes"),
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
                 "", "seeded chunks, scheduled ticks and redstone"),
}


def impact(diff, mapping):
    classes = diff["classes"]
    moved = classes["moved"]
    names = (set(classes["changed"]) | set(classes["added"]) | set(classes["removed"])
             | set(moved) | set(moved.values()))
    blocks = diff["blocks"]
    ids = blocks.get("state_count", ())
    shapes = any(blocks.get(k) for k in ("added", "removed", "changed", "format", "state_ids_shifted"))
    shapes |= isinstance(ids, (list, tuple)) and len(ids) == 2 and ids[0] != ids[1]
    changed = {}
    for area, (outer, paths, checks) in AREAS.items():
        patterns = ["crates/horizon-client/src/" + path for path in paths.split()]
        direct, files, related, harnesses = set(), set(), set(), set()
        for name in names:
            entry = vanilla_map.lookup(mapping, name)
            matches = {path for path in entry["rust"] if any(fnmatchcase(path, p) for p in patterns)}
            if name.rsplit("/", 1)[-1].split("$")[0] in outer.split():
                direct.add(name)
            if matches:
                files.update(matches)
                related.add(name)
            if matches or name in direct:
                harnesses.update(entry["harnesses"])
        block_review = shapes and area in ("terrain", "bodies", "navigation", "worldgen")
        if direct or related or block_review:
            changed[area] = dict(direct=sorted(direct), mapped=sorted(related), files=sorted(files),
                                 blocks=block_review, checks=checks, harnesses=sorted(harnesses))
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
        lines.append(f"- **{area}** ({', '.join(reasons)}) — {info['checks']}")
    return lines
