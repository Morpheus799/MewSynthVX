use super::{
    Result,
    metadata::{self, Value},
};
use super::super::articulation::{Row, Vocabularies};
use std::collections::BTreeMap;

const MAX_MAIN_CHANNELS: usize = 256;
const AUXILIARY_CHANNELS: usize = Vocabularies::AUXILIARY_CHANNELS;

const PITCH: &str = "05b00684ee99193d0277c67e2d9127d7";
const LATENT: &str = "a8d6181fbf323a1b94b5b2cd2b4786ff";
const AUXILIARY: &str = "e6db42f8367e8a8019d457fd12862774";

fn parse_table(value: &Value, expected_channels: Option<usize>) -> Option<(Vec<Row>, usize)> {
    let Value::Array(array) = value else {
        return None;
    };
    let Some(Value::Map(last)) = array.last() else {
        return None;
    };
    if last.len() != 3 {
        return None;
    }
    let (id_key, _) = last.iter().find(|(_, value)| matches!(value, Value::Int(4294967295)))?;
    let (value_key, _) = last.iter().find(|(_, value)| matches!(value, Value::Float(value) if *value == 666.666))?;
    let Some((channel_key, Value::Int(channels))) = last
        .iter()
        .find(|(k, _)| *k != id_key && *k != value_key)
    else {
        return None;
    };
    let channel_count = usize::try_from(*channels).ok()?;
    if channel_count == 0 || channel_count > MAX_MAIN_CHANNELS {
        return None;
    }
    if expected_channels.is_some_and(|expected| channel_count != expected) {
        return None;
    }
    let mut rows = Vec::new();
    for row in &array[..array.len() - 1] {
        let Value::Map(row) = row else { return None };
        let (Some(Value::Int(id)), Some(Value::Int(channel)), Some(Value::Float(value))) =
            (row.get(id_key), row.get(channel_key), row.get(value_key))
        else {
            return None;
        };
        if !(0..channel_count as i64).contains(channel)
            || !(0..u32::MAX as i64).contains(id)
            || !value.is_finite()
        {
            return None;
        }
        rows.push((*channel as usize, *id as u32, *value as f32));
    }
    rows.sort_by_key(|v| (v.0, v.1));
    (!rows.is_empty()).then_some((rows, channel_count))
}

fn collect_containers<'a>(
    value: &'a Value,
    pitch_key: &str,
    out: &mut Vec<&'a BTreeMap<String, Value>>,
) {
    let Value::Map(map) = value else {
        return;
    };
    if map
        .get(pitch_key)
        .is_some_and(|v| parse_table(v, None).is_some())
    {
        out.push(map);
    }
    for child in map.values() {
        collect_containers(child, pitch_key, out);
    }
}

fn read_stage(
    container: &BTreeMap<String, Value>,
    field: &str,
    nonce: u64,
    expected_channels: Option<usize>,
    label: &str,
) -> Result<(Vec<Row>, usize)> {
    let hashed = metadata::key(field, nonce);
    let table = container
        .get(&hashed)
        .ok_or_else(|| format!("Instrument {label} articulation vocabulary missing"))?;
    parse_table(table, expected_channels)
        .ok_or_else(|| format!("Instrument {label} articulation vocabulary malformed"))
}

/// Reads the articulation vocabularies of a model description by their hashed stage field IDs.
pub fn read(root: &Value, nonce: u64) -> Result<Vocabularies> {
    let pitch_key = metadata::key(PITCH, nonce);
    let mut candidates = Vec::new();
    collect_containers(root, &pitch_key, &mut candidates);
    if candidates.len() != 1 {
        return Err("Instrument articulation vocabulary container absent/ambiguous".into());
    }
    let container = candidates.remove(0);
    let (pitch, pitch_channels) = read_stage(container, PITCH, nonce, None, "pitch")?;
    let (latent, latent_channels) = read_stage(container, LATENT, nonce, None, "latent")?;
    let auxiliary_key = metadata::key(AUXILIARY, nonce);
    let (auxiliary, _) = read_stage(
        container,
        AUXILIARY,
        nonce,
        Some(AUXILIARY_CHANNELS),
        "auxiliary",
    )?;
    for (key, value) in container {
        if key == &auxiliary_key {
            continue;
        }
        if let Some((second, _)) = parse_table(value, Some(AUXILIARY_CHANNELS))
            && second != auxiliary
        {
            return Err("Instrument auxiliary articulation vocabularies disagree".into());
        }
    }
    Ok(Vocabularies {
        main_channels: pitch_channels.max(latent_channels),
        pitch_channels,
        latent_channels,
        pitch,
        latent,
        auxiliary,
    })
}
