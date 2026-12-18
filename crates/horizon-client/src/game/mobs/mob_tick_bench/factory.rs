//! A block-motion workload, using real world writes and ordinary mob physics.
use super::{Game, PROBES, Placement, Vec3};
use horizon_core::position::BlockPos;
use serde_json::{Value, json};

pub(super) const PRESSES: usize = 8;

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
