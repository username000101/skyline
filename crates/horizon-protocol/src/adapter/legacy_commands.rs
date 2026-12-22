//! Bridge between pre-26.4.1 (protocol <= 777) and 26.4.1 (protocol 779) `ClientboundCommandsPacket`
//! wire layouts. Existing older-version id adapters (`v1_20_2_ids`..`v26_2_ids`) map parser ids
//! relative to 26.3's 62-entry table; this module converts those ids and parser properties to and
//! from the pinned 26.4.1 table without altering the 26.4.1 codec.
use super::ids::Ids;
use crate::{
    Result,
    buf::{Codec, Reader, Writer},
    packets::play::{ARGUMENT_TYPES, ArgumentProperties, Commands, SUGGESTION_TYPES},
};

/// `minecraft:command_argument_type` in 26.3 order (used by `v1_20_2_ids`..`v26_2_ids`).
const ARGUMENT_TYPES_26_3: &[&str] = &[
    "brigadier:bool",
    "brigadier:float",
    "brigadier:double",
    "brigadier:integer",
    "brigadier:long",
    "brigadier:string",
    "minecraft:entity",
    "minecraft:game_profile",
    "minecraft:block_pos",
    "minecraft:column_pos",
    "minecraft:vec3",
    "minecraft:vec2",
    "minecraft:block_state",
    "minecraft:block_predicate",
    "minecraft:item_stack",
    "minecraft:item_predicate",
    "minecraft:team_color",
    "minecraft:hex_color",
    "minecraft:component",
    "minecraft:style",
    "minecraft:message",
    "minecraft:nbt_compound_tag",
    "minecraft:nbt_tag",
    "minecraft:nbt_path",
    "minecraft:objective",
    "minecraft:objective_criteria",
    "minecraft:operation",
    "minecraft:particle",
    "minecraft:angle",
    "minecraft:rotation",
    "minecraft:scoreboard_slot",
    "minecraft:score_holder",
    "minecraft:swizzle",
    "minecraft:team",
    "minecraft:item_slot",
    "minecraft:item_slots",
    "minecraft:resource_location",
    "minecraft:function",
    "minecraft:entity_anchor",
    "minecraft:int_range",
    "minecraft:float_range",
    "minecraft:dimension",
    "minecraft:gamemode",
    "minecraft:time",
    "minecraft:resource_or_tag",
    "minecraft:resource_or_tag_key",
    "minecraft:resource",
    "minecraft:resource_key",
    "minecraft:resource_selector",
    "minecraft:template_mirror",
    "minecraft:template_rotation",
    "minecraft:heightmap",
    "minecraft:loot_table",
    "minecraft:loot_predicate",
    "minecraft:loot_modifier",
    "minecraft:context_float_provider",
    "minecraft:context_int_provider",
    "minecraft:slot_source",
    "minecraft:dialog",
    "minecraft:feature",
    "minecraft:swing_animation",
    "minecraft:uuid",
];

/// `brigadier:string` id in 26.2 and 26.3.
pub(super) const STRING_PARSER_26_3: i32 = 5;

fn parser_id_26_4(name: &str) -> i32 {
    ARGUMENT_TYPES
        .iter()
        .position(|&entry| entry == name)
        .unwrap_or(62) as i32
}

fn parser_id_26_3(name: &str) -> Option<i32> {
    ARGUMENT_TYPES_26_3
        .iter()
        .position(|&entry| entry == name)
        .map(|i| i as i32)
}

/// Converts a pre-26.4.1 `ClientboundCommandsPacket` payload into 26.4.1 wire bytes.
pub(super) fn commands_up(ids: &Ids, payload: &[u8]) -> Result<Vec<u8>> {
    let mut r = Reader::new(payload);
    let n = r.count(r.remaining().min(crate::packets::play::MAX_COMMAND_NODES))?;
    let mut w = Writer::new();
    w.varint(n as i32);
    for _ in 0..n {
        let flags = r.u8()?;
        let count = r.count(r.remaining())?;
        let mut children = r.vec_for(count)?;
        for _ in 0..count {
            Reader::grow_charged(&mut children, count);
            children.push(r.varint()?);
        }
        let redirect = if flags & 8 != 0 {
            Some(r.varint()?)
        } else {
            None
        };
        let kind = flags & 3;
        let name = if kind >= 1 {
            Some(r.string(32767)?)
        } else {
            None
        };
        let (parser, suggestion) = if kind == 2 {
            let raw_id = r.varint()?;
            let id_26_3 = ids
                .command_argument_type
                .up(raw_id)
                .ok_or_else(|| crate::Error::new(format!("unknown argument type {raw_id}")))?;
            let old_name = usize::try_from(id_26_3)
                .ok()
                .and_then(|i| ARGUMENT_TYPES_26_3.get(i))
                .ok_or_else(|| crate::Error::new(format!("unknown argument type {id_26_3}")))?;
            let (new_name, props) = read_old_props(&mut r, old_name)?;
            let sug = if flags & 16 != 0 {
                let raw = r.string(32767)?;
                let sid = SUGGESTION_TYPES
                    .iter()
                    .position(|&entry| entry == raw && entry != "minecraft:literal")
                    .unwrap_or(0) as i32;
                Some(sid)
            } else {
                None
            };
            (Some((parser_id_26_4(new_name), props)), sug)
        } else {
            (None, None)
        };
        let out_flags = if kind == 2 && suggestion.is_none() {
            flags & !16
        } else {
            flags
        };
        w.u8(out_flags);
        w.varint(children.len() as i32);
        children.iter().for_each(|c| w.varint(*c));
        if let Some(target) = redirect {
            w.varint(target);
        }
        if let Some(name) = name {
            w.string(&name);
        }
        if let Some((id, props)) = parser {
            w.varint(id);
            w.bytes(&props);
            if let Some(sid) = suggestion {
                w.varint(sid);
            }
        }
    }
    w.varint(r.varint()?);
    // Reuse 26.4.1 validation (root bounds and acyclicity).
    Commands::read(&mut Reader::new(&w.data))?;
    Ok(w.data)
}

fn read_old_props(r: &mut Reader, name: &str) -> Result<(&'static str, Vec<u8>)> {
    let mut props = Writer::new();
    let new_name: &'static str = match name {
        "brigadier:bool" => "minecraft:bool",
        "brigadier:integer" => {
            let f = r.u8()?;
            props.u8(f);
            if f & 1 != 0 {
                props.i32(r.i32()?);
            }
            if f & 2 != 0 {
                props.i32(r.i32()?);
            }
            "minecraft:integer"
        }
        "brigadier:long" => {
            let f = r.u8()?;
            props.u8(f);
            if f & 1 != 0 {
                props.i64(r.i64()?);
            }
            if f & 2 != 0 {
                props.i64(r.i64()?);
            }
            "minecraft:long"
        }
        "brigadier:float" => {
            let f = r.u8()?;
            props.u8(f);
            if f & 1 != 0 {
                props.f32(r.f32()?);
            }
            if f & 2 != 0 {
                props.f32(r.f32()?);
            }
            "minecraft:float"
        }
        "brigadier:double" => {
            let f = r.u8()?;
            props.u8(f);
            if f & 1 != 0 {
                props.f64(r.f64()?);
            }
            if f & 2 != 0 {
                props.f64(r.f64()?);
            }
            "minecraft:double"
        }
        "brigadier:string" => match r.varint()? {
            1 => "minecraft:quoted_string",
            2 => "minecraft:greedy_string",
            _ => "minecraft:word",
        },
        "minecraft:entity" => {
            props.u8(r.u8()?);
            "minecraft:entity"
        }
        "minecraft:score_holder" => {
            props.bool(r.u8()? & 1 != 0);
            "minecraft:score_holder"
        }
        "minecraft:time" => {
            props.u8(1);
            props.i32(r.i32()?);
            "minecraft:time"
        }
        "minecraft:vec2" => {
            props.bool(true);
            "minecraft:vec2"
        }
        "minecraft:vec3" => {
            props.bool(true);
            "minecraft:vec3"
        }
        "minecraft:context_float_provider" => {
            props.varint(0);
            "minecraft:context_float_provider"
        }
        "minecraft:context_int_provider" => {
            props.varint(0);
            "minecraft:context_int_provider"
        }
        "minecraft:loot_modifier" => {
            props.varint(0);
            "minecraft:loot_modifier"
        }
        "minecraft:loot_predicate" => {
            props.varint(0);
            "minecraft:loot_predicate"
        }
        "minecraft:loot_table" => {
            props.varint(0);
            "minecraft:loot_table"
        }
        "minecraft:slot_source" => {
            props.varint(0);
            "minecraft:slot_source"
        }
        "minecraft:resource" | "minecraft:resource_key" => {
            props.string(&r.string(32767)?);
            "minecraft:resource"
        }
        "minecraft:resource_or_tag" | "minecraft:resource_or_tag_key" => {
            props.string(&r.string(32767)?);
            "minecraft:resource_or_tag"
        }
        "minecraft:resource_selector" => {
            props.string(&r.string(32767)?);
            "minecraft:resource_selector"
        }
        other => {
            let idx = ARGUMENT_TYPES
                .iter()
                .position(|&entry| entry == other)
                .ok_or_else(|| crate::Error::new(format!("unmapped argument type {other}")))?;
            ARGUMENT_TYPES[idx]
        }
    };
    Ok((new_name, props.data))
}

/// Converts a 26.4.1 `ClientboundCommandsPacket` payload into pre-26.4.1 wire bytes for `ids`.
pub(super) fn commands_down(
    ids: &Ids,
    absent: impl Fn(&str) -> bool,
    payload: &[u8],
) -> Result<Vec<u8>> {
    let tree = Commands::read(&mut Reader::new(payload))?;
    let mut w = Writer::new();
    w.varint(tree.nodes.len() as i32);
    for node in &tree.nodes {
        let mut suggestion = node
            .suggestions
            .as_deref()
            .filter(|&s| s != "minecraft:literal");
        let downgraded = if node.kind == 2 {
            let (parser, props) = node.parser.as_deref_or_empty();
            let decoded =
                ArgumentProperties::decode(parser, props).unwrap_or(ArgumentProperties::None);
            let lacks_registry = match &decoded {
                ArgumentProperties::Registry(name) => absent(&if name.contains(':') {
                    name.clone()
                } else {
                    format!("minecraft:{name}")
                }),
                _ => false,
            };
            let mapped = if lacks_registry {
                None
            } else {
                ARGUMENT_TYPES
                    .get(usize::try_from(parser).unwrap_or(usize::MAX))
                    .and_then(|&name| downgrade_parser(name, props, &decoded))
                    .and_then(|(old_name, old_props)| {
                        parser_id_26_3(old_name)
                            .and_then(|id_26_3| ids.command_argument_type.down(id_26_3))
                            .map(|old_id| (old_id, old_props))
                    })
            };
            match mapped {
                Some(ok) => Some(ok),
                None => {
                    let kind = if node.children.is_empty() { 2 } else { 0 };
                    let mut p = Writer::new();
                    p.varint(kind);
                    suggestion = Some("minecraft:ask_server");
                    Some((STRING_PARSER_26_3, p.data))
                }
            }
        } else {
            None
        };
        let mut flags = node.kind & 3;
        if node.executable {
            flags |= 4;
        }
        if node.redirect.is_some() {
            flags |= 8;
        }
        if suggestion.is_some() {
            flags |= 16;
        }
        if node.restricted {
            flags |= 32;
        }
        w.u8(flags);
        w.varint(node.children.len() as i32);
        node.children.iter().for_each(|c| w.varint(*c));
        if let Some(target) = node.redirect {
            w.varint(target);
        }
        if node.kind >= 1 {
            w.string(&node.name);
        }
        if let Some((old_id, old_props)) = downgraded {
            w.varint(old_id);
            w.bytes(&old_props);
            if let Some(sug) = suggestion {
                w.string(sug);
            }
        }
    }
    w.varint(tree.root);
    Ok(w.data)
}

trait ParserPair {
    fn as_deref_or_empty(&self) -> (i32, &[u8]);
}
impl ParserPair for Option<(i32, Vec<u8>)> {
    fn as_deref_or_empty(&self) -> (i32, &[u8]) {
        match self {
            Some((id, bytes)) => (*id, bytes.as_slice()),
            None => (62, &[]),
        }
    }
}

fn downgrade_parser(
    name: &str,
    raw: &[u8],
    decoded: &ArgumentProperties,
) -> Option<(&'static str, Vec<u8>)> {
    let mut w = Writer::new();
    let (old_name, bytes): (&'static str, Vec<u8>) = match name {
        "minecraft:bool" => ("brigadier:bool", Vec::new()),
        "minecraft:integer" => ("brigadier:integer", raw.to_vec()),
        "minecraft:long" => ("brigadier:long", raw.to_vec()),
        "minecraft:float" => ("brigadier:float", raw.to_vec()),
        "minecraft:double" => ("brigadier:double", raw.to_vec()),
        "minecraft:word" => {
            w.varint(0);
            ("brigadier:string", w.data)
        }
        "minecraft:quoted_string" => {
            w.varint(1);
            ("brigadier:string", w.data)
        }
        "minecraft:greedy_string" => {
            w.varint(2);
            ("brigadier:string", w.data)
        }
        "minecraft:score_holder" => {
            w.u8(u8::from(matches!(
                decoded,
                ArgumentProperties::ScoreHolder { multiple: true }
            )));
            ("minecraft:score_holder", w.data)
        }
        "minecraft:time" => {
            let min = match decoded {
                ArgumentProperties::Time { min, .. } => min.unwrap_or(0),
                _ => 0,
            };
            w.i32(min);
            ("minecraft:time", w.data)
        }
        "minecraft:vec2" => ("minecraft:vec2", Vec::new()),
        "minecraft:vec3" => ("minecraft:vec3", Vec::new()),
        "minecraft:context_float_provider" => ("minecraft:context_float_provider", Vec::new()),
        "minecraft:context_int_provider" => ("minecraft:context_int_provider", Vec::new()),
        "minecraft:loot_modifier" => ("minecraft:loot_modifier", Vec::new()),
        "minecraft:loot_predicate" => ("minecraft:loot_predicate", Vec::new()),
        "minecraft:loot_table" => ("minecraft:loot_table", Vec::new()),
        "minecraft:slot_source" => ("minecraft:slot_source", Vec::new()),
        "minecraft:pattern" => return None,
        other => {
            let idx = ARGUMENT_TYPES_26_3
                .iter()
                .position(|&entry| entry == other)?;
            (ARGUMENT_TYPES_26_3[idx], raw.to_vec())
        }
    };
    Some((old_name, bytes))
}

#[cfg(test)]
pub(super) fn decode_pre_779(
    ids: &Ids,
    payload: &[u8],
) -> Result<Vec<(i32, Vec<u8>, Option<String>)>> {
    let mut r = Reader::new(payload);
    let n = r.count(r.remaining().min(crate::packets::play::MAX_COMMAND_NODES))?;
    let mut out = Vec::with_capacity(n);
    for _ in 0..n {
        let flags = r.u8()?;
        let count = r.count(r.remaining())?;
        for _ in 0..count {
            r.varint()?;
        }
        if flags & 8 != 0 {
            r.varint()?;
        }
        let kind = flags & 3;
        if kind >= 1 {
            r.string(32767)?;
        }
        if kind == 2 {
            let raw_id = r.varint()?;
            let id_26_3 = ids
                .command_argument_type
                .up(raw_id)
                .ok_or_else(|| crate::Error::new(format!("unknown argument type {raw_id}")))?;
            let name = ARGUMENT_TYPES_26_3
                .get(usize::try_from(id_26_3).unwrap_or(usize::MAX))
                .ok_or_else(|| crate::Error::new(format!("unknown argument type {raw_id}")))?;
            let start = r.position();
            let _ = read_old_props(&mut r, name)?;
            let raw_props = r.since(start).to_vec();
            let sug = if flags & 16 != 0 {
                Some(r.string(32767)?)
            } else {
                None
            };
            out.push((raw_id, raw_props, sug));
        }
    }
    let _ = r.varint()?;
    Ok(out)
}
