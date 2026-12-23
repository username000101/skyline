// game-module-visibility: pub
// game-module-cfg: feature = "mob-tick-bench"
//! Deterministic mob-tick microbenchmark fixture for the `mob_tick_bench`
//! example (`crates/horizon-client/examples/mob_tick_bench.rs`).
//!
//! A `Game` with no world open (the same construction the `with_game` test
//! fixture uses) gets a fixed flat floor, one player at the origin and a
//! fixed, seed-scattered set of persistent mobs. Each measured repeat resets
//! the mob list, the level random, the game time and the entity-id counter
//! to the same seed, so every repeat ticks an identical world and must end
//! with the same entity count and state hash. Phases are attributed with the
//! tick span timers (`horizon_client::spans`, enabled the way
//! `tick_profile::want_spans` enables them for a report): `tick_mobs` wraps
//! `Game::tick_mobs`, whose inside laps are `creature_prepare`,
//! `creature_loop` and the `creature_*` finish laps, and `spawn_natural`
//! (with its `sn_*` laps) runs inside it. `tick_blocks` and `tick_items` are
//! ticked first, in vanilla's order, under spans of their own.

use super::{Game, Options, Progress, Settings, load_resources};
use horizon_client::{
    chunk::Chunk,
    mobs::{Mob, MobType},
    motion::PlayerMotion,
};
use horizon_core::{geometry::Vec3, random::RandomSource};
use serde_json::{Value, json};
use std::{
    collections::BTreeMap,
    hash::{DefaultHasher, Hash, Hasher},
    path::PathBuf,
    sync::Arc,
    time::Instant,
};

/// What one `mob_tick_bench` run measures.
#[doc(hidden)]
#[derive(Clone, Debug)]
pub struct BenchConfig {
    /// Prepared 26.3 client resources (registry, mob types, block facts).
    pub resources: PathBuf,
    /// Scratch game directory, created and removed by the run.
    pub work_dir: PathBuf,
    /// Seed for the level random and for mob placement.
    pub seed: i64,
    /// Fixture mobs to place (the example defaults to about 1500).
    pub mobs: usize,
    /// Measured ticks per repeat.
    pub ticks: usize,
    /// Measured repeats; each resets to the identical fixture state.
    pub repeats: usize,
    /// Untimed ticks run once before the repeats, so buffer capacities and
    /// lazy goal state are warm in every repeat.
    pub warmup_ticks: usize,
    /// The `spawn_mobs` gamerule: natural spawning attempts on or off. The
    /// `spawn_natural` scan itself runs either way, as in vanilla.
    pub spawning: bool,
    /// Reserve part of the population for forced contact and step probes.
    pub contacts: bool,
    /// Add moving block assemblies and driven press probes to contacts.
    pub factory: bool,
}

/// The outcome of [`run`]: the report JSON and whether every repeat ended
/// with the identical entity count and state hash.
#[doc(hidden)]
pub struct BenchOutcome {
    pub report: Value,
    pub deterministic: bool,
}

/// The fixture mix at 1500 mobs, scaled to the requested count.
const MIX: [(&str, usize); 10] = [
    ("minecraft:chicken", 200),
    ("minecraft:cow", 180),
    ("minecraft:sheep", 180),
    ("minecraft:pig", 180),
    ("minecraft:zombie", 200),
    ("minecraft:skeleton", 160),
    ("minecraft:villager", 120),
    ("minecraft:cod", 140),
    ("minecraft:bat", 80),
    ("minecraft:spider", 60),
];
const MIX_TOTAL: usize = 1500;
/// The pond the cod swim in: stone floor, two blocks of water.
const POND: (i32, i32, i32, i32) = (28, 52, 28, 52);
/// Entity ids for spawned mobs restart here every repeat; the fixture mobs
/// take the low ids, so nothing collides.
const FIRST_SPAWN_ID: u32 = 1_000_000;

// Synchronized samples for tail analysis. The snapshot is outside the
// borrowed turn cursor. Some spans nest, so never sum the whole row.
const TICK_COLUMNS: [&str; 7] = [
    "total", "factory_motion", "tick_blocks", "tick_mobs",
    "creature_snapshot", "creature_prepare", "creature_loop",
];

/// Phases reported per tick, slowest first in the printed table. `total` is
/// the wall time of the whole bench tick (blocks, items and mobs), measured
/// outside the spans; the rest are span sums.
const PHASES: &[&str] = &[
    "factory_motion",
    "tick_mobs",
    "tick_creature_entities",
    "creature_prepare",
    "creature_snapshot",
    "creature_overlap_climb",
    "creature_collision_prepare",
    "creature_loop",
    "creature_retain",
    "creature_villagers",
    "creature_events",
    "creature_projectiles",
    "creature_systems",
    "creature_outbox",
    "spawn_natural",
    "spawn_raids",
    "spawn_custom",
    "sn_candidates",
    "sn_inhabited",
    "sn_shuffle",
    "sn_level",
    "sn_materialize",
    "sn_state",
    "sn_categories",
    "sn_attempts",
    "tick_blocks",
    "tick_items",
];

struct Lcg(u64);
impl Lcg {
    fn next(&mut self) -> u64 {
        self.0 = self
            .0
            .wrapping_mul(6364136223846793005)
            .wrapping_add(1442695040888963407);
        self.0 >> 33
    }
    /// A coordinate in `[lo, lo + span)` at a block centre.
    fn place(&mut self, lo: i32, span: u64) -> f64 {
        f64::from(lo) + (self.next() % span) as f64 + 0.5
    }
}

struct Placement {
    kind: Arc<MobType>,
    position: Vec3,
    yaw: f32,
}

const CONTACT_ROWS: usize = 48;
const PROBES: usize = CONTACT_ROWS * 3;

#[path = "mob_tick_bench/factory.rs"]
mod factory;
#[path = "mob_tick_bench/flight.rs"]
mod flight;

fn contact_row(i: usize) -> (i32, i32) {
    ((i as i32 % 6 - 3) * 16, -56 + (i as i32 / 6) * 6)
}

fn place_contacts(game: &Game<'_>, placements: &mut [Placement]) -> Result<(), String> {
    // Keep the random crowd out of the three-block approaches at reset.
    for p in &mut placements[PROBES..] {
        if p.position.z < -8.0 && (p.position.x + 2.0).rem_euclid(16.0) < 5.0 {
            p.position.x += 5.0;
        }
    }
    let (rows, _) = placements[..PROBES].as_chunks_mut::<3>();
    for (i, row) in rows.iter_mut().enumerate() {
        let (x, z) = contact_row(i);
        for (p, (id, dx, dz)) in row.iter_mut().zip([
            ("minecraft:shulker", 0.5, 0.5),
            ("minecraft:pig", -0.8, 0.5),
            ("minecraft:pig", -0.8, 2.5),
        ]) {
            p.kind = game
                .res
                .mob_types()
                .get(id)
                .ok_or_else(|| format!("no {id}"))?
                .clone();
            p.position = Vec3::new(f64::from(x) + dx, 64.0, f64::from(z) + dz);
            p.yaw = 0.0;
        }
    }
    Ok(())
}

#[derive(Default)]
struct Contacts {
    stops: usize,
    steps: usize,
}

impl Contacts {
    fn drive(game: &mut Game<'_>) {
        // The middle pig keeps pressing into the shell. The other pig gets
        // one impulse at reset and must step across the boundary on tick one.
        for m in game.mobs.iter_mut().take(PROBES).skip(1).step_by(3) {
            m.velocity.x = 1.0;
        }
    }

    fn observe(&mut self, game: &Game<'_>, first: bool) -> Result<(), String> {
        use horizon_core::geometry::Axis;
        let probes = game.mobs.get(..PROBES).ok_or("lost contact probes")?;
        let (rows, _) = probes.as_chunks::<3>();
        for (i, row) in rows.iter().enumerate() {
            if row
                .iter()
                .enumerate()
                .any(|(j, m)| m.id as usize != i * 3 + j + 1)
            {
                return Err(format!("contact row {i} changed order"));
            }
            let edge = f64::from(contact_row(i).0);
            let [shell, pig, stepper] = row;
            let a = pig.bounds();
            let b = shell.bounds();
            if pig.horizontal_collision
                && pig.position.x < edge
                && shell.position.x >= edge
                && (a.max(Axis::X) - b.min(Axis::X)).abs() < 1.0e-6
                && a.min(Axis::Z) < b.max(Axis::Z)
                && a.max(Axis::Z) > b.min(Axis::Z)
                && a.min(Axis::Y) < b.max(Axis::Y)
                && a.max(Axis::Y) > b.min(Axis::Y)
            {
                self.stops += 1;
            }
            if first && stepper.position.x >= edge && stepper.position.y == 64.5 {
                self.steps += 1;
            }
        }
        Ok(())
    }
}

/// The fixed placements for one seed: land mobs scattered over the floor
/// outside the pond, cod in the pond, bats in the air above the floor.
fn placements(game: &Game<'_>, seed: i64, mobs: usize) -> Result<Vec<Placement>, String> {
    let mut rng = Lcg((seed as u64) ^ 0x9e37_79b9_7f4a_7c15);
    let mut out = Vec::with_capacity(mobs);
    let mut placed = 0usize;
    for (index, &(id, base)) in MIX.iter().enumerate() {
        let count = if index == 0 {
            // The first kind takes the scaling remainder, so the total is exact.
            mobs.saturating_sub(
                MIX[1..]
                    .iter()
                    .map(|&(_, n)| n * mobs / MIX_TOTAL)
                    .sum::<usize>(),
            )
        } else {
            base * mobs / MIX_TOTAL
        };
        let kind = game
            .res
            .mob_types()
            .get(id)
            .ok_or_else(|| format!("no mob type {id}"))?
            .clone();
        for _ in 0..count {
            let yaw = ((rng.next() % 360) as f32).to_radians();
            let position = match id {
                "minecraft:cod" => Vec3::new(
                    rng.place(POND.0 + 2, (POND.1 - POND.0 - 4) as u64),
                    64.5,
                    rng.place(POND.2 + 2, (POND.3 - POND.2 - 4) as u64),
                ),
                "minecraft:bat" => Vec3::new(
                    rng.place(-56, 113),
                    70.0 + (rng.next() % 5) as f64,
                    rng.place(-56, 113),
                ),
                _ => {
                    let mut x = rng.place(-56, 113);
                    let z = rng.place(-56, 113);
                    // Keep land mobs out of the pond.
                    if x >= f64::from(POND.0) && x <= f64::from(POND.1) && z >= f64::from(POND.2)
                    {
                        x -= 80.0;
                    }
                    Vec3::new(x, 64.0, z)
                }
            };
            out.push(Placement {
                kind: kind.clone(),
                position,
                yaw,
            });
            placed += 1;
        }
    }
    debug_assert_eq!(placed, mobs, "the mix must scale to the requested count");
    Ok(out)
}

/// The fixed world: lit empty chunks from -8..=8, a stone floor at y=63 over
/// -64..64, a grass patch (random-tickable) and the pond. Built once; the
/// mob tick does not change these blocks, so repeats reuse them.
fn build_world(game: &mut Game<'_>) -> Result<(), String> {
    for x in -8..=8 {
        for z in -8..=8 {
            let mut chunk = Chunk::empty(x, z);
            chunk.lit = true;
            game.world.chunks.insert((x, z), Arc::new(chunk));
        }
    }
    let registry = &game.pack.assets.registry;
    let stone = registry
        .default_state("minecraft:stone")
        .ok_or("no stone state")?;
    let grass = registry
        .default_state("minecraft:grass_block")
        .ok_or("no grass_block state")?;
    let water = registry
        .default_state("minecraft:water")
        .ok_or("no water state")?;
    for x in -64..64 {
        for z in -64..64 {
            game.world
                .set(x, 63, z, stone)
                .map_err(|e| format!("floor {x} {z}: {e}"))?;
        }
    }
    for x in -64..-48 {
        for z in 28..52 {
            game.world
                .set(x, 64, z, grass)
                .map_err(|e| format!("grass {x} {z}: {e}"))?;
        }
    }
    for x in POND.0..POND.1 {
        for z in POND.2..POND.3 {
            game.world
                .set(x, 64, z, water)
                .map_err(|e| format!("pond {x} {z}: {e}"))?;
            game.world
                .set(x, 65, z, water)
                .map_err(|e| format!("pond {x} {z}: {e}"))?;
        }
    }
    Ok(())
}

/// Reset everything a measured tick can move back to the seed's start state:
/// the fixture world blocks (a repeat's grazing and random ticks change
/// them), the mob, item and orb lists, the level random, the game time, the
/// entity id counter, the player at the origin, and the tick's side tables
/// and counters. Left alone those carry one repeat into the next repeat's
/// start, which is exactly the divergence the repeat hashes exist to catch.
fn reset_fixture(
    game: &mut Game<'_>,
    config: &BenchConfig,
    placements: &[Placement],
) -> Result<(), String> {
    build_world(game)?;
    if config.factory {
        factory::Factory::reset_paths(game);
    }
    if config.contacts {
        let slab = game
            .pack
            .assets
            .registry
            .default_state("minecraft:stone_slab")
            .ok_or("missing stone slab")?;
        for i in 0..CONTACT_ROWS {
            let (x, z) = contact_row(i);
            game.world
                .set(x, 64, z + 2, slab)
                .map_err(|e| format!("step {i}: {e}"))?;
        }
    }
    game.world.revision = 0;
    game.mobs.clear();
    game.dropped.clear();
    game.orbs.clear();
    game.creatures = Default::default();
    game.creatures.nav_only = match std::env::var("MOB_TICK_BENCH_NAV_ONLY").as_deref() {
        Ok("requests") => Some("requests"),
        Ok("checks") => Some("checks"),
        Err(_) => None,
        _ => panic!("invalid navigation job"),
    };
    game.creatures.legacy_nav = std::env::var_os("MOB_TICK_BENCH_LEGACY_NAV").is_some();
    game.creatures.serial_pushes = std::env::var_os("MOB_TICK_BENCH_SERIAL_PUSHES").is_some();
    game.creatures.pair_override = match std::env::var("MOB_TICK_BENCH_PAIRS").as_deref() {
        Ok("on") => Some(true),
        Ok("off") => Some(false),
        Err(std::env::VarError::NotPresent) => None,
        _ => return Err("Invalid pair mode".into()),
    };
    game.creatures.scheduler_mode = match std::env::var("MOB_TICK_BENCH_SCHEDULER").as_deref() {
        Ok("static") => Some("static"),
        Ok("adaptive") => Some("adaptive"),
        Ok("verify") => Some("verify"),
        Err(std::env::VarError::NotPresent) => None,
        _ => return Err("Invalid MOB_TICK_BENCH_SCHEDULER mode".into()),
    };
    game.creatures.serial_collision_grid = std::env::var_os("MOB_TICK_BENCH_SERIAL_GRID").is_some();
    game.creatures.indexed_hits = std::env::var_os("MOB_TICK_BENCH_INDEXED_HITS").is_some();
    game.creatures.parallel_sweeps = std::env::var_os("MOB_TICK_BENCH_SWEEPS").is_some();
    use horizon_client::mobs::nav::PathMode;
    use horizon_client::mobs::seen_grid::{BodyMode, TerrainMode};
    game.creatures.path_mode = match std::env::var("MOB_TICK_BENCH_PATHS").as_deref() {
        Ok("serial") => Some(PathMode::Serial),
        Ok("parallel") => Some(PathMode::Parallel),
        Ok("verify") => Some(PathMode::Verify),
        Ok("refresh") => Some(PathMode::Refresh),
        Ok("refresh-serial") => Some(PathMode::RefreshSerial),
        Ok("refresh-verify") => Some(PathMode::RefreshVerify),
        Ok("melee") => Some(PathMode::Melee),
        Ok("melee-serial") => Some(PathMode::MeleeSerial),
        Ok("melee-verify") => Some(PathMode::MeleeVerify),
        Ok("starts") => Some(PathMode::Starts),
        Ok("filtered") => Some(PathMode::Filtered),
        Ok("filtered-verify") => Some(PathMode::FilteredVerify),
        Err(std::env::VarError::NotPresent) => None,
        _ => return Err("Invalid MOB_TICK_BENCH_PATHS mode".into()),
    };
    game.creatures.body_mode = match std::env::var("MOB_TICK_BENCH_BODIES").as_deref() {
        Ok("serial") => Some(BodyMode::Serial),
        Ok("parallel") => Some(BodyMode::Parallel),
        Ok("verify") => Some(BodyMode::Verify),
        Err(std::env::VarError::NotPresent) => None,
        _ => return Err("Invalid MOB_TICK_BENCH_BODIES mode".into()),
    };
    game.creatures.terrain_motion = match std::env::var("MOB_TICK_BENCH_TERRAIN").as_deref() {
        Ok("cached") => Some(TerrainMode::Cached),
        Ok("verify") => Some(TerrainMode::Verify),
        Ok("local") => Some(TerrainMode::Local),
        Ok("local-verify") => Some(TerrainMode::LocalVerify),
        Ok("rebuild") => Some(TerrainMode::Rebuild),
        Ok("serial") => Some(TerrainMode::SerialRebuild),
        Err(std::env::VarError::NotPresent) => None,
        _ => return Err("Invalid MOB_TICK_BENCH_TERRAIN mode".into()),
    };
    game.died.clear();
    game.last_hurt_by_player.clear();
    game.lead_killers.clear();
    game.love_cause.clear();
    game.mob_index = Default::default();
    game.spawn_scratch = Default::default();
    game.persist = Default::default();
    game.ordered = Default::default();
    game.combat = Default::default();
    game.tick_chunks = Default::default();
    game.block_ticks = game.levels.new_ticks(config.seed as i32);
    // Deaths and ticking also advance the loot random streams, the
    // advancement/stat progress and the scoreboard; a repeat that starts
    // from a later point in any of them is not the seeded start state.
    game.rand_sequences = Default::default();
    super::reset_world_progress(&mut game.adv, &mut game.stats);
    game.score = Default::default();
    game.next_entity = FIRST_SPAWN_ID;
    game.attack_ticks = 0;
    game.world.random.set_seed(config.seed);
    game.world.game_time = 0;
    game.world.inhabited.clear();
    if let Some(writes) = game.world.path_writes.as_mut() {
        writes.clear();
    }
    game.ui.difficulty = 2;
    let _ = game.ui.rules.set(
        "spawn_mobs",
        horizon_client::gamerules::Value::Bool(config.spawning),
    );
    game.player = Some(
        PlayerMotion::new(game.motion, Vec3::new(8.5, 64.0, 8.5))
            .map_err(|e| format!("player: {e:?}"))?,
    );
    game.tickets.update(None);
    let convoy = std::env::var_os("MOB_TICK_BENCH_CONVOY").is_some();
    for (index, placement) in placements.iter().enumerate() {
        let mut mob = Mob::new(
            (index + 1) as u32,
            placement.kind.clone(),
            placement.position,
            placement.yaw,
        );
        // Persistent, so the count a repeat ends with is the fixture's plus
        // whatever spawning added, never a despawn's draw.
        mob.persistent = true;
        if config.contacts && index < PROBES {
            mob.no_ai = true;
            if index % 3 != 0 {
                mob.behaviour.navigation_ticks = true;
                mob.on_ground = true;
                mob.velocity = Vec3::new(1.0, -0.08, 0.0);
            }
        }
        let end = if convoy { factory::END } else { PROBES + factory::PRESSES };
        if config.factory && (PROBES..end).contains(&index) {
            mob.no_ai = true;
            mob.behaviour.navigation_ticks = true;
            mob.on_ground = true;
        }
        game.mobs.push(mob);
    }
    Ok(())
}

/// One bench tick in vanilla's order: block phases, items, then the mobs
/// (their spawners run before the creature entities inside `tick_mobs`).
fn bench_tick(game: &mut Game<'_>) -> Result<(), String> {
    game.world.game_time += 1;
    horizon_client::spans::time("tick_blocks", || game.tick_blocks())
        .map_err(|e| format!("tick_blocks: {e:?}"))?;
    horizon_client::spans::time("tick_items", || {
        let _ = game.tick_items();
    });
    horizon_client::spans::time("tick_mobs", || game.tick_mobs())
        .map_err(|e| format!("tick_mobs: {e:?}"))?;
    Ok(())
}

/// The end-of-repeat state: entity count and a hash of every mob's kind,
/// milli-block position and health, sorted, so join order cannot differ.
fn state_digest(game: &Game<'_>) -> (String, usize) {
    let mut rows: Vec<(String, i64, i64, i64, i32)> = game
        .mobs
        .iter()
        .map(|m| {
            (
                m.kind.id.to_owned(),
                (m.position.x * 1000.0).round() as i64,
                (m.position.y * 1000.0).round() as i64,
                (m.position.z * 1000.0).round() as i64,
                m.health.to_bits() as i32,
            )
        })
        .collect();
    rows.sort();
    let count = rows.len();
    let mut hasher = DefaultHasher::new();
    rows.hash(&mut hasher);
    (format!("{:016x}", hasher.finish()), count)
}

/// Optional diagnostics are separate from timing samples. Keep one fingerprint
/// per slot of the first repeat, so a mismatch reports the first affected mob.
/// The ordered digest is stronger than the original sorted, rounded end state.
#[derive(Default)]
struct Audit {
    reference: Vec<Vec<u64>>,
    first_difference: Option<usize>,
}

impl Audit {
    fn check(&mut self, game: &Game<'_>, repeat: usize, tick: usize) -> u64 {
        let row: Vec<_> = game.mobs.iter().map(|m| {
            let mut h = DefaultHasher::new();
            m.id.hash(&mut h);
            m.kind.id.hash(&mut h);
            for v in [m.position, m.velocity] {
                [v.x.to_bits(), v.y.to_bits(), v.z.to_bits()].hash(&mut h);
            }
            m.health.to_bits().hash(&mut h);
            m.on_ground.hash(&mut h);
            h.finish()
        }).collect();
        let mut h = DefaultHasher::new();
        row.hash(&mut h);
        if repeat == 0 {
            self.reference.push(row);
        } else if self.first_difference.is_none() && self.reference[tick] != row {
            let first = &self.reference[tick];
            let slot = row.iter().zip(first).position(|(a, b)| a != b)
                .unwrap_or(row.len().min(first.len()));
            self.first_difference = Some(tick + 1);
            if let Some(m) = game.mobs.get(slot) {
                eprintln!("repeat {repeat} tick {}: slot {slot} id {} {} differs", tick + 1, m.id, m.kind.id);
            } else {
                eprintln!("repeat {repeat} tick {}: missing slot {slot}", tick + 1);
            }
        }
        h.finish()
    }
}

fn median(values: &mut [f64]) -> f64 {
    values.sort_unstable_by(f64::total_cmp);
    let high = values.len() / 2;
    if values.len().is_multiple_of(2) {
        values[high - 1].midpoint(values[high])
    } else {
        values[high]
    }
}

fn phase_stats(samples: &[f64]) -> Value {
    let mut sorted = samples.to_vec();
    let med = median(&mut sorted);
    let p90 = sorted[((sorted.len() * 9).div_ceil(10)).saturating_sub(1).min(sorted.len() - 1)];
    json!({
        "median_ns_per_tick": med,
        "min_ns_per_tick": sorted.first().copied().unwrap_or(0.0),
        "p90_ns_per_tick": p90,
        "samples_ns_per_tick": samples,
    })
}

/// Run the benchmark: warm up once, then `config.repeats` measured repeats of
/// `config.ticks` ticks, each from the identical seeded fixture state.
#[doc(hidden)]
pub fn run(config: &BenchConfig) -> Result<BenchOutcome, String> {
    // Only the harness owns this thread-local scope. Production randoms
    // and the process-wide uniquifier are untouched. Keep a diagnostic
    // control for reproducing historical cross-repeat drift.
    let audit = std::env::var("MOB_TICK_BENCH_AUDIT").ok();
    if audit.as_deref() == Some("legacy") {
        run_fixture(config, true, true)
    } else {
        horizon_client::random_source::repeat_seeds(config.seed, || {
            run_fixture(config, audit.is_some(), false)
        })
    }
}

fn run_fixture(config: &BenchConfig, auditing: bool, legacy: bool) -> Result<BenchOutcome, String> {
    use mod_api::Authority;

    if config.mobs == 0 || config.ticks == 0 || config.repeats == 0 {
        return Err("--mobs, --ticks and --repeats must be positive".into());
    }
    if config.factory && (!config.contacts || config.mobs < PROBES + factory::PRESSES) {
        return Err(format!("factory requires at least {} mobs", PROBES + factory::PRESSES));
    }
    if config.contacts && config.mobs < PROBES {
        return Err(format!("contacts requires at least {PROBES} mobs"));
    }
    std::fs::create_dir_all(&config.work_dir)
        .map_err(|e| format!("work dir {}: {e}", config.work_dir.display()))?;
    // The game over the loaded resources, built the way the `with_game` test
    // fixture builds it, with the scratch save under the work dir.
    // `loaded` stays in this scope: the game borrows its resources.
    let root = &config.resources;
    super::mods::register_iterated_registries(root).map_err(|e| format!("registries: {e}"))?;
    super::mods::resolve_particle_providers(
        &horizon_assets::resource_source::ResourceSource::directory(root.to_path_buf()),
    )
    .map_err(|e| format!("particles: {e}"))?;
    let settings = Settings::default();
    let loaded = load_resources(
        horizon_assets::resource_source::ResourceRoot::directory(root.clone()),
        Vec::new(),
        None,
        root,
        &settings,
        Instant::now(),
        false,
        super::execution_role::ExecutionRole::IntegratedServer,
        &Progress::new(),
        &mut |_, _| unreachable!(),
    )
    .map_err(|e| format!("load_resources: {e:?}"))?;
    // The test fixture's `Options::parse` is test-only; production builds the
    // same value from an empty launch line.
    // The scratch dir stands in for the game home, so launch reads stay out
    // of the real one.
    let launch = horizon_mod_package::selection::LaunchArguments::parse(
        std::iter::empty(),
        &std::env::current_dir().map_err(|e| format!("cwd: {e}"))?,
        &config.work_dir.join("home"),
        None,
    )
    .map_err(|e| format!("launch arguments: {e:?}"))?;
    let mut options = Options::from_launch(launch)
        .map_err(|e| format!("options: {e:?}"))?
        .ok_or("options vanished")?;
    options.resources = root.clone();
    options.execution_role = super::execution_role::ExecutionRole::IntegratedServer;
    options.game_dir = Some(config.work_dir.clone());
    options.dedicated = Some(Vec::new());
    let mut game = Game::new(
        &loaded.resources,
        loaded.pack,
        loaded.gui.expect("integrated server loads the gui bundle"),
        options,
        settings,
        horizon_client::audio::Audio::silent(
            &horizon_assets::resource_source::ResourceSource::directory(root.to_path_buf()),
        ),
        None,
    )
    .map_err(|e| format!("Game::new: {e:?}"))?;
    game.reset_entity_residency();
    game.native_lifecycle.begin_open(Authority::IntegratedServer);
    super::api_values::resolve_block_definitions(game.pack.assets.registry)
        .map_err(|e| format!("block definitions: {e}"))?;
    mod_api::__private::resolve_items(game.items().registry_order.iter().map(|id| &**id))
        .map_err(|errors| format!("fixture item keys refused: {errors:?}"))?;
    game.resolve_parts().map_err(|e| format!("resolve_parts: {e}"))?;
    game.save = Arc::new(horizon_client::save::SaveDir::new(
        config.work_dir.clone(),
        horizon_client::save::LevelShape::OVERWORLD,
    ));
    build_world(&mut game)?;
    let mut placements = placements(&game, config.seed, config.mobs)?;
    if config.contacts {
        place_contacts(&game, &mut placements)?;
    }
    if config.factory {
        factory::place(&game, &mut placements)?;
    }
    let convoy = std::env::var_os("MOB_TICK_BENCH_CONVOY").is_some();
    if convoy {
        if !config.factory {
            return Err("convoy requires factory".into());
        }
        factory::convoy(&game, &mut placements)?;
    }

    horizon_client::spans::enable(true);
    let _ = horizon_client::spans::take_raw();

    // Warm up on a fixture the measured repeats then reset away.
    reset_fixture(&mut game, config, &placements)?;
    let mut warm = factory::Factory::default();
    let mut warm_traffic = factory::Convoy::default();
    for tick in 0..config.warmup_ticks {
        if convoy {
            warm_traffic.drive(&mut game, tick);
        }
        if config.factory {
            warm.drive(&mut game, tick)?;
        }
        if config.contacts {
            Contacts::drive(&mut game);
        }
        bench_tick(&mut game)?;
    }
    let _ = horizon_client::spans::take_raw();

    let mut per_phase: BTreeMap<&'static str, Vec<f64>> = BTreeMap::new();
    per_phase.insert("total", Vec::with_capacity(config.repeats));
    for phase in PHASES {
        per_phase.insert(phase, Vec::with_capacity(config.repeats));
    }
    let mut repeat_rows = Vec::with_capacity(config.repeats);
    let mut expected: Option<(String, usize)> = None;
    let mut deterministic = true;
    // `MOB_TICK_BENCH_TRACE=1` prints the state hash every 10 ticks of every
    // repeat, for finding where two repeats first part company.
    let trace = std::env::var_os("MOB_TICK_BENCH_TRACE").is_some();
    let mut audit = auditing.then(Audit::default);
    let mut run_repeat = |repeat: usize| -> Result<(), String> {
        let mut trajectory = Vec::new();
        reset_fixture(&mut game, config, &placements)?;
        #[cfg(feature = "mob-turn-profile")]
        drop(horizon_client::mobs::turn_profile::take());
        let mut phase_ns: BTreeMap<&'static str, f64> = BTreeMap::new();
        let mut contacts = Contacts::default();
        let mut factory = factory::Factory::default();
        let mut traffic = factory::Convoy::default();
        #[cfg(feature = "mob-turn-profile")]
        let mut cursor = horizon_client::mobs::turn_profile::TickProfile::default();
        #[cfg(feature = "mob-turn-profile")]
        let mut turns = Vec::with_capacity(config.ticks);
        let mut dispatch = Vec::new();
        let mut path_counts = Vec::with_capacity(config.ticks);
        let mut nav_phases = Vec::with_capacity(config.ticks);
        let mut nav_reused = Vec::with_capacity(config.ticks);
        #[cfg(feature = "mob-turn-profile")]
        let mut details = Vec::with_capacity(config.ticks);
        let mut flight = flight::Flight::from_env(&game, config)?;
        let mut tick_samples = Vec::with_capacity(config.ticks);
        let mut pushes = Vec::with_capacity(config.ticks);
        let started = Instant::now();
        for tick in 0..config.ticks {
            #[cfg(feature = "mob-turn-profile")]
            horizon_client::mobs::turn_profile::detail::begin();
            let tick_start = Instant::now();
            if let Some(f) = &mut flight {
                f.advance(tick, tick_start.duration_since(started));
            }
            if convoy {
                traffic.drive(&mut game, tick);
            }
            if config.factory {
                horizon_client::spans::time("factory_motion", || factory.drive(&mut game, tick))?;
            }
            if config.contacts {
                Contacts::drive(&mut game);
            }
            bench_tick(&mut game)?;
            if config.contacts {
                contacts.observe(&game, tick == 0)?;
            }
            if config.factory {
                factory.observe(&game, tick)?;
            }
            // Exclude trace hashing, span draining and report allocation.
            if let Some(f) = &mut flight {
                f.load(tick, tick_start);
            }
            let mut sample = [0_u64; TICK_COLUMNS.len()];
            sample[0] = tick_start.elapsed().as_nanos() as u64;
            if convoy {
                traffic.observe(&game);
            }
            #[cfg(feature = "mob-turn-profile")]
            details.push(horizon_client::mobs::turn_profile::detail::finish());
            if let Some(check) = &mut audit {
                trajectory.push(format!("{:016x}", check.check(&game, repeat, tick)));
            }
            if trace && (tick + 1) % 10 == 0 {
                let (hash, entities) = state_digest(&game);
                eprintln!("repeat {repeat} tick {}: entities={entities} hash={hash}", tick + 1);
            }
            for span in horizon_client::spans::take_raw() {
                let ns = f64::from(span.ms) * 1e6;
                *phase_ns.entry(span.name).or_default() += ns;
                if let Some(i) = TICK_COLUMNS[1..].iter().position(|&s| s == span.name) {
                    sample[i + 1] += ns.round() as u64;
                }
            }
            tick_samples.push(sample);
            pushes.push(game.creatures.push_sample);
            path_counts.push(game.creatures.tick_grid.path_stats());
            nav_phases.push(game.creatures.tick_grid.navigation_phases());
            nav_reused.push(game.creatures.nav_reused);
            if game.creatures.scheduler_mode.is_some() {
                dispatch.push(game.creatures.last_dispatch);
            }
            #[cfg(feature = "mob-turn-profile")]
            turns.push(cursor.sample());
            if let Some(f) = &mut flight {
                // Fixed logical deadlines. Never count pacing or skip an overdue tick.
                let deadline = std::time::Duration::from_millis(50 * (tick as u64 + 1));
                f.pace(started + deadline);
            }
        }
        let total = if flight.is_some() {
            tick_samples.iter().map(|s| s[0] as f64).sum::<f64>() / config.ticks as f64
        } else {
            started.elapsed().as_secs_f64() * 1e9 / config.ticks as f64
        };
        let (hash, entities) = state_digest(&game);
        match &expected {
            None => expected = Some((hash.clone(), entities)),
            Some((want_hash, want_entities)) if *want_hash == hash && *want_entities == entities => {}
            Some(_) => deterministic = false,
        }
        let (terrain_masks, terrain_moves) = game.creatures.tick_grid.terrain_stats();
        repeat_rows.push(json!({
            "tick_samples_ns": tick_samples,
            "flight": flight.map(|f| f.report()).transpose()?,
            "final_pushes": pushes,
            "trajectory": trajectory,
            "terrain_masks": terrain_masks,
            "path_counts": path_counts,
            "nav_phases": nav_phases,
            "nav_reused": nav_reused,
            "dispatch": dispatch,
            "combat_lookups": game.creatures.combat_lookups.load(std::sync::atomic::Ordering::Relaxed),
            "body_hits": game.creatures.tick_grid.body_hits(),
            "terrain_moves": terrain_moves,
            "repeat": repeat,
            "entities": entities,
            "hash": hash,
            "total_ns_per_tick": total,
            "shared_collision_grids": game.creatures.shared_collision_grids,
            "sweep_hits": game.creatures.tick_grid.sweep_hits(),
            "pair_hits": game.creatures.tick_grid.pair_hits(),
        }));
        if config.contacts {
            repeat_rows.last_mut().unwrap()["contacts"] = json!({
                "cross_chunk_stops": contacts.stops,
                "cross_chunk_steps": contacts.steps,
            });
        }
        if config.factory {
            repeat_rows.last_mut().unwrap()["factory"] = factory.report();
            if convoy {
                repeat_rows.last_mut().unwrap()["factory"]["convoy"] = traffic.report();
            }
        }
        #[cfg(feature = "mob-turn-profile")]
        {
            let row = repeat_rows.last_mut().unwrap();
            row["work"] = json!(details.into_iter().map(|d| {
                let searches: BTreeMap<_, _> = d.searches.into_iter()
                    .map(|((goal, action), data)| (format!("{goal}.{action}"), data))
                    .collect();
                json!({"searches": searches, "post_ns": d.post_ns, "events": d.events})
            }).collect::<Vec<_>>());
            let (timings, movement) = horizon_client::mobs::turn_profile::take();
            row["movement"] = json!({
                "empty_entities": movement.empty_entities,
                "entity_boxes": movement.entity_boxes,
                "zero_input": movement.zero_input,
                "blocked_descent": movement.blocked_descent,
                "blocked_resolve_ns": movement.blocked_resolve_ns,
                "fast_descents": movement.fast_descents,
                "horizontal_clip": movement.horizontal_clip,
                "chunk_crossings": movement.chunk_crossings,
            });
            for (phase, ns, calls) in timings {
                let samples: Vec<_> = turns.iter().map(|tick| tick[phase as usize]).collect();
                row["turn_profile"][format!("{phase:?}")] = json!({
                    "samples": samples,
                    "ns_per_tick": ns as f64 / config.ticks as f64,
                    "calls": calls,
                });
            }
        }
        per_phase.get_mut("total").unwrap().push(total);
        for &phase in PHASES {
            let ns = phase_ns.get(phase).copied().unwrap_or(0.0) / config.ticks as f64;
            per_phase.get_mut(phase).unwrap().push(ns);
        }
        Ok(())
    };
    for repeat in 0..config.repeats {
        if legacy {
            run_repeat(repeat)?;
        } else {
            // Entity drops and other newly created random sources also
            // need to restart, independently of warmup and repeat number.
            horizon_client::random_source::repeat_seeds(config.seed, || run_repeat(repeat))?;
        }
    }
    let first_difference = audit.and_then(|a| a.first_difference);
    deterministic &= first_difference.is_none();
    horizon_client::spans::enable(false);
    let _ = horizon_client::spans::take_raw();

    let mut phases = serde_json::Map::new();
    for (phase, samples) in &per_phase {
        phases.insert((*phase).to_owned(), phase_stats(samples));
    }
    let report = json!({
        "benchmark": "mob_tick_bench",
        "repeat_seeds": !legacy,
        "audit": auditing,
        "first_difference": first_difference,
        "tick_columns": TICK_COLUMNS,
        "indexed_hits": game.creatures.indexed_hits,
        "scheduler": game.creatures.scheduler_mode,
        "pair_override": game.creatures.pair_override,
        "serial_pushes": game.creatures.serial_pushes,
        "convoy": convoy,
        "scheduled_terrain": matches!(game.creatures.scheduler_mode, Some("adaptive" | "verify"))
            && game.creatures.terrain_motion.is_none(),
        "path_mode": std::env::var("MOB_TICK_BENCH_PATHS").ok(),
        "nav_only": game.creatures.nav_only,
        "legacy_nav": game.creatures.legacy_nav,
        "body_mode": std::env::var("MOB_TICK_BENCH_BODIES").ok(),
        "scene": if config.factory { "factory" } else if config.contacts { "contacts" } else { "flat" },
        "serial_collision_grid": game.creatures.serial_collision_grid,
        "parallel_sweeps": game.creatures.parallel_sweeps,
        "terrain_motion": std::env::var("MOB_TICK_BENCH_TERRAIN").ok(),
        "seed": config.seed,
        "mobs": config.mobs,
        "ticks_per_repeat": config.ticks,
        "warmup_ticks": config.warmup_ticks,
        "repeats": config.repeats,
        "spawning": config.spawning,
        "deterministic": deterministic,
        "repeat_hash": expected.as_ref().map(|(hash, _)| hash.clone()),
        "repeat_entities": expected.as_ref().map(|(_, count)| *count),
        "repeats_detail": repeat_rows,
        "phases": phases,
    });
    Ok(BenchOutcome {
        report,
        deterministic,
    })
}
