//! A block-motion workload, using real world writes and ordinary mob physics.
use super::{Game, PROBES, Placement, Vec3};
use horizon_core::position::BlockPos;
use serde_json::{Value, json};

pub(super) const PRESSES: usize = 8;
const START: usize = PROBES + PRESSES;
pub(super) const END: usize = START + 240;

// Two opposing streams on six signed chunk seams. Leave the press
// probes clear, but run through the swept volume of the carriages.
fn lane(i: usize) -> (f64, f64, f64) {
    let row = (i / 2) % 20;
    let x = (i / 40) as f64 * 16.0 - 48.0;
    let z = row as f64 + if row < 8 { 1.5 } else { 4.5 };
    (x, z, if i.is_multiple_of(2) { -1.0 } else { 1.0 })
}

pub(super) fn convoy(game: &Game<'_>, placements: &mut [Placement]) -> Result<(), String> {
    let pig = game.res.mob_types().get("minecraft:pig").ok_or("no pig")?;
    for (i, p) in placements
        .get_mut(START..END)
        .ok_or("too few mobs for convoy")?
        .iter_mut()
        .enumerate()
    {
        let (x, z, side) = lane(i);
        p.kind = pig.clone();
        p.position = Vec3::new(x + side * 2.5, 64.0, z);
    }
    Ok(())
}

#[derive(Default)]
pub(super) struct Convoy {
    before: Vec<f64>,
    crossings: usize,
    meetings: usize,
    blocked: usize,
}

impl Convoy {
    pub(super) fn drive(&mut self, game: &mut Game<'_>, tick: usize) {
        self.before.resize(END - START, 0.0);
        for m in &mut game.mobs {
            let Some(i) = (m.id as usize)
                .checked_sub(START + 1)
                .filter(|&i| i < END - START)
            else {
                continue;
            };
            let (x, z, side) = lane(i);
            self.before[i] = m.position.x;
            let target = x + side * if tick % 16 < 8 { -2.5 } else { 2.5 };
            m.velocity.x = (target - m.position.x).clamp(-0.75, 0.75);
            m.velocity.z = (z - m.position.z).clamp(-0.25, 0.25);
        }
    }

    pub(super) fn observe(&mut self, game: &Game<'_>) {
        let mut partner = [None; (END - START) / 2];
        for m in &game.mobs {
            let Some(i) = (m.id as usize)
                .checked_sub(START + 1)
                .filter(|&i| i < END - START)
            else {
                continue;
            };
            let (x, _, _) = lane(i);
            self.crossings += usize::from((self.before[i] < x) != (m.position.x < x));
            self.blocked += usize::from(m.horizontal_collision);
            if let Some(b) = partner[i / 2].replace(m.bounds()) {
                self.meetings += usize::from(m.bounds().intersects(b));
            }
        }
    }

    pub(super) fn report(&self) -> Value {
        json!({"crossings": self.crossings, "meetings": self.meetings, "blocked": self.blocked})
    }
}

fn station(i: usize) -> (i32, i32) {
    ((i as i32 % 4) * 32 - 48, 10 + (i as i32 / 4) * 16)
}

pub(super) fn place(game: &Game<'_>, placements: &mut [Placement]) -> Result<(), String> {
    let pig = game.res.mob_types().get("minecraft:pig").ok_or("no pig")?;
    let (probes, crowd) = placements[PROBES..].split_at_mut(PRESSES);
    for (i, p) in probes.iter_mut().enumerate() {
        let (x, z) = station(i);
        p.kind = pig.clone();
        p.position = Vec3::new(f64::from(x) - 0.8, 64.0, f64::from(z) + 0.5);
        p.yaw = 0.0;
        for other in crowd.iter_mut() {
            if (other.position.x - f64::from(x)).abs() < 3.0
                && (other.position.z - p.position.z).abs() <= 2.0
            {
                other.position.x += 6.0;
            }
        }
    }
    Ok(())
}

fn motion(tick: usize) -> i32 {
    4 - ((tick % 16) as i32 - 8).abs()
}

fn assembly(i: usize) -> (i32, i32, i32, i32) {
    if i < PRESSES {
        (64, station(i).1 - 7, 2, 3)
    } else {
        (80, -56 + (i as i32 - 8) / 4 * 32, 1, 5)
    }
}

#[derive(Default)]
pub(super) struct Factory {
    writes: usize,
    crossings: usize,
    stops: usize,
    releases: usize,
}

impl Factory {
    // Fixture reset replaces chunks without sending block updates. Invalidate
    // the swept volume, including positions occupied at the end of warmup.
    pub(super) fn reset_paths(game: &Game<'_>) {
        for i in 0..24 {
            let (x, z) = station(i);
            let (y, base, height, width) = assembly(i);
            for h in y..y + height {
                for k in base..base + width {
                    for column in x - 4..=x + 4 {
                        game.world
                            .path_type_block_updated(BlockPos::new(column, h, k));
                    }
                }
            }
            if i < PRESSES {
                for h in 64..68 {
                    for k in z - 1..=z + 1 {
                        game.world.path_type_block_updated(BlockPos::new(x, h, k));
                    }
                }
            }
        }
    }

    pub(super) fn drive(&mut self, game: &mut Game<'_>, tick: usize) -> Result<(), String> {
        let registry = &game.pack.assets.registry;
        let air = registry.default_state("minecraft:air").ok_or("no air")?;
        let stone = registry
            .default_state("minecraft:stone")
            .ok_or("no stone")?;
        let mut write = |x, y, z, fill| {
            let state = if fill { stone } else { air };
            if game.world.block(x, y, z) == state {
                return Err(format!("factory overlap at {x},{y},{z}"));
            }
            game.world
                .set(x, y, z, state)
                .map_err(|e| format!("factory write: {e:?}"))?;
            // Raw world writes intentionally leave the logical server cache
            // intact. Moving assemblies must notify it just like a block update.
            game.world.path_type_block_updated(BlockPos::new(x, y, z));
            self.writes += 1;
            Ok(())
        };
        // Eight 2×3 carriages at mob height and sixteen overhead beams.
        // The beams change sections above the walking surface, even in
        // otherwise stationary columns. Each moves one block per tick.
        for i in 0..24 {
            let x = station(i).0;
            let (y, z, height, width) = assembly(i);
            let phase = (tick % 16 + i * 2) % 16;
            let old = x + motion(phase + 15);
            let new = x + motion(phase);
            if tick > 0 && old >> 4 != new >> 4 {
                self.crossings += 1;
            }
            for h in y..y + height {
                for k in z..z + width {
                    if tick > 0 {
                        write(old, h, k, false)?;
                    }
                    write(new, h, k, true)?;
                }
            }
        }
        // Lift each gate every five ticks. Drive probes into the closed gate
        // and through the opening, without teleporting them between ticks.
        for i in 0..PRESSES {
            let (x, z) = station(i);
            if tick.is_multiple_of(5) {
                let raised = (tick / 5) % 2 == 1;
                for dz in -1..=1 {
                    for y in 64..66 {
                        if tick > 0 {
                            write(x, y + if raised { 0 } else { 2 }, z + dz, false)?;
                        }
                        write(x, y + if raised { 2 } else { 0 }, z + dz, true)?;
                    }
                }
            }
            if tick <= 5 {
                let m = game
                    .mobs
                    .get_mut(PROBES + i)
                    .ok_or("missing factory probe")?;
                m.velocity = Vec3::new(1.0, -0.08, 0.0);
            }
        }
        Ok(())
    }

    pub(super) fn observe(&mut self, game: &Game<'_>, tick: usize) -> Result<(), String> {
        if tick > 5 {
            return Ok(());
        }
        for i in 0..PRESSES {
            let m = game.mobs.get(PROBES + i).ok_or("lost factory probe")?;
            if m.id as usize != PROBES + i + 1 {
                return Err("factory probe changed order".into());
            }
            let edge = f64::from(station(i).0);
            if tick < 5 && m.horizontal_collision && m.position.x < edge {
                self.stops += 1;
            } else if tick == 5 && m.position.x >= edge {
                self.releases += 1;
            }
        }
        Ok(())
    }

    pub(super) fn report(&self) -> Value {
        json!({
            "path_updates": true,
            "writes": self.writes,
            "crossings": self.crossings,
            "press_stops": self.stops,
            "press_releases": self.releases,
        })
    }
}
