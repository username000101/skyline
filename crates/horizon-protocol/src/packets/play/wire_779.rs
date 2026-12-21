//! Clientbound differences on an external protocol 779 connection.
//! Keep the canonical codec for local pipes, recordings and older adapters.
use super::*;
use crate::ids::play::clientbound as cb;

fn spawn(r: &mut Reader) -> Result<SpawnInfo> {
    Ok(SpawnInfo {
        dimension_type: r.varint()?,
        dimension: Ident::read(r)?,
        // Resolved block biomes replace client-side seed-based sampling.
        seed: 0,
        debug: false,
        game_type: r.varint()?,
        previous_game_type: OptVarInt::read(r)?,
        flat: r.bool()?,
        last_death: Opt::<GlobalPos>::read(r)?,
        portal_cooldown: r.varint()?,
        sea_level: r.varint()?,
    })
}

impl Clientbound {
    pub fn decode_779(
        id: i32,
        payload: &[u8],
        codecs: Option<&crate::packets::custom_payload::PayloadCodecs>,
    ) -> Result<Self> {
        let mut r = Reader::new(payload);
        let packet = match id {
            cb::COMMANDS => Self::Commands(Commands::read_layout(&mut r, true)?),
            cb::LOGIN => Self::Login(Login {
                player_id: r.i32()?,
                hardcore: r.bool()?,
                levels: List::<Ident>::read(&mut r)?,
                max_players: r.varint()?,
                chunk_radius: r.varint()?,
                simulation_distance: r.varint()?,
                reduced_debug_info: r.bool()?,
                show_death_screen: r.bool()?,
                limited_crafting: r.bool()?,
                spawn: spawn(&mut r)?,
                online_mode: r.bool()?,
                enforces_secure_chat: r.bool()?,
            }),
            cb::RESPAWN => Self::Respawn(Respawn {
                spawn: spawn(&mut r)?,
                keep: r.i8()?,
            }),
            cb::MOVE_ENTITY_POS | cb::MOVE_ENTITY_POS_ROT => {
                let entity = r.varint()?;
                let flags = r.varint()?;
                let steps = (flags as u32 >> 1) as usize;
                if steps > 0 {
                    let _start_immediately = r.bool()?;
                }
                let delta = Some(VecDelta::read(&mut r, steps)?);
                let rotation = if id == cb::MOVE_ENTITY_POS_ROT {
                    Some((r.i8()?, r.i8()?))
                } else {
                    None
                };
                let movement = MoveEntity {
                    id: entity,
                    delta,
                    rotation,
                    on_ground: flags & 1 != 0,
                };
                if rotation.is_some() {
                    Self::MoveEntityPosRot(MoveEntityPosRot(movement))
                } else {
                    Self::MoveEntityPos(MoveEntityPos(movement))
                }
            }
            cb::ENTITY_POSITION_SYNC => {
                let id = r.varint()?;
                let path = PositionPath::read(&mut r)?;
                if matches!(path, PositionPath::Stepped(_)) {
                    let _start_immediately = r.bool()?;
                }
                let yaw = r.f32()?;
                let pitch = r.f32()?;
                let _head_yaw = r.f32()?;
                Self::EntityPositionSync(EntityPositionSync {
                    id,
                    path,
                    yaw,
                    pitch,
                    on_ground: r.bool()?,
                })
            }
            _ => {
                return match codecs {
                    Some(c) => Self::decode_with_payload_codecs(id, payload, c),
                    None => Self::decode(id, payload),
                };
            }
        };
        if r.remaining() != 0 {
            return Err(Error::new(format!(
                "trailing bytes in protocol 779 packet {id}"
            )));
        }
        Ok(packet)
    }
}
