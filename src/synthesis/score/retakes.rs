use crate::{
    model::{RetakeSeeds, TakeSet},
    synthesis::{
        plan::NoteInput,
        voice::{Result, VoiceError, VoiceFamily},
    },
};
use serde_json::Value;

impl super::PreparedPhrase {
    pub(crate) fn timbre_seed(&self, index: usize) -> Option<u32> {
        match &self.choir_timbre_seeds {
            Some(seeds) => Some(seeds[index]),
            None => self.retake_seeds[index].map(|seeds| seeds.timbre),
        }
    }
}

#[derive(Clone, Copy, Debug, Default)]
pub(in crate::synthesis) struct LegacyTake {
    pub id: u32,
    pub seed: u32,
    pub expression: f32,
    pub enhancement: Option<f32>,
}

pub(in crate::synthesis) fn legacy_note(note: Option<&NoteInput>, key: &str) -> Result<LegacyTake> {
    legacy_option(note.map(|note| &note.extensions), key)
}

pub(in crate::synthesis) fn legacy_option(extensions: Option<&crate::model::Extra>, key: &str) -> Result<LegacyTake> {
    extensions
        .and_then(|extra| extra.get(key))
        .map(legacy_active)
        .unwrap_or(Ok(LegacyTake::default()))
}

pub(super) fn legacy_active(value: &Value) -> Result<LegacyTake> {
    let invalid = || VoiceError::new("Invalid SV1 retake list");
    let object = value.as_object().ok_or_else(invalid)?;
    if object.keys().any(|key| !matches!(key.as_str(), "activeTakeId" | "takes")) {
        return Err(invalid());
    }
    let active = object.get("activeTakeId").and_then(Value::as_u64).ok_or_else(invalid)?;
    let takes = object.get("takes").and_then(Value::as_array).ok_or_else(invalid)?;
    let mut selected = None;
    let mut identifiers = std::collections::BTreeSet::new();
    for take in takes {
        let take = take.as_object().ok_or_else(invalid)?;
        if take.keys().any(|key| !matches!(key.as_str(), "id" | "expr" | "liked" | "enh" | "seed")) {
            return Err(invalid());
        }
        let id = take.get("id").and_then(Value::as_u64)
            .and_then(|id| u32::try_from(id).ok()).ok_or_else(invalid)?;
        let expression = take.get("expr").and_then(Value::as_f64)
            .filter(|value| value.is_finite() && (-1.0..=1.0).contains(value)).ok_or_else(invalid)?;
        let enhancement = match take.get("enh") {
            None => None,
            Some(value) => Some(
                value
                    .as_f64()
                    .filter(|value| value.is_finite() && (-1.0..=1.0).contains(value))
                    .ok_or_else(invalid)? as f32,
            ),
        };
        let seed = match take.get("seed") {
            None => id,
            Some(value) => {
                let parsed = value
                    .as_u64()
                    .and_then(|seed| u32::try_from(seed).ok())
                    .ok_or_else(invalid)?;
                if parsed > 0 { parsed } else { id }
            }
        };
        if !identifiers.insert(id) || !take.get("liked").is_some_and(Value::is_boolean) {
            return Err(invalid());
        }
        if u64::from(id) == active {
            selected = Some(LegacyTake {
                id,
                seed,
                expression: expression as f32,
                enhancement,
            });
        }
    }
    selected.ok_or_else(invalid)
}

pub(super) fn neutral_legacy(value:&Value)->bool {
    let Some(object)=value.as_object() else{return false};
    object.keys().all(|key|matches!(key.as_str(),"activeTakeId"|"takes"))
        && object.get("activeTakeId").and_then(Value::as_u64)==Some(0)
        && object.get("takes").and_then(Value::as_array).is_some_and(|takes|takes.len()==1
            && takes[0].as_object().is_some_and(|take|take.keys().all(|key|matches!(key.as_str(),"id"|"expr"|"liked"|"enh"|"seed"))
                && take.get("enh").is_none()
                && take.get("seed").is_none_or(|seed| seed.as_u64() == Some(0))
                && take.get("id").and_then(Value::as_u64)==Some(0)
                && take.get("expr").and_then(Value::as_f64)==Some(0.0)
                && take.get("liked").and_then(Value::as_bool)==Some(false)))
}

pub(super) fn validate(value: &Value, family: VoiceFamily) -> Result<()> {
    let takes = TakeSet::from_value(value).map_err(VoiceError::new)?;
    validate_seeds(takes.active().seeds(), family)
}

pub(super) fn validate_instance(value: &Value, family: VoiceFamily) -> Result<()> {
    let takes = TakeSet::from_value(value).map_err(VoiceError::new)?;
    // SV2 2.3.1 builds the R3 record from the active note take (0x9b2d70).
    // Keep the instance metadata without mixing it into the note seeds.
    if family != VoiceFamily::Sv2 && takes.active().seeds() != RetakeSeeds::default() {
        return Err(VoiceError::new(
            "Note group instance retakes are unsupported; use note retakes.",
        ));
    }
    Ok(())
}

pub(super) fn validate_seeds(seeds: RetakeSeeds, family: VoiceFamily) -> Result<()> {
    if family != VoiceFamily::Sv2 && seeds.duration != 0 {
        return Err(VoiceError::new(
            "Duration retakes require a second-generation voice; pitch and timbre retakes are available for this voice.",
        ));
    }
    Ok(())
}

pub(in crate::synthesis) fn note_seeds(
    note: &NoteInput,
    instance_options: &crate::model::Extra,
    family: VoiceFamily,
) -> Result<RetakeSeeds> {
    if family == VoiceFamily::Sv1 && !note.extensions.contains_key("takes") {
        let note_pitch = legacy_note(Some(note), "pitchTakes")?;
        let group_pitch = legacy_option(Some(instance_options), "pitchTakes")?;
        let pitch = if note_pitch.id == 0 {
            note_pitch.seed
        } else {
            note_pitch.seed ^ group_pitch.seed
        };
        return Ok(RetakeSeeds {
            duration: 0,
            pitch,
            timbre: legacy_note(Some(note), "timbreTakes")?.seed,
        });
    }
    let seeds = TakeSet::from_extra(&note.extensions)
        .map_err(VoiceError::new)?
        .active()
        .seeds();
    validate_seeds(seeds, family)?;
    Ok(seeds)
}
