//! SV1 AI duration models with a G5d root (_pdcnv0/1/2).

use super::{Sv1DurationResult, frontend, postprocess};
use crate::synthesis::{
    r2_std::automatic_f0::{duration_version, g5_duration},
    stages::{
        duration::{DurationPrediction, DurationRecord, DurationResult, PhoneFeatures},
        f0::TimedPhone,
    },
    voice::{PreparedTree, Result, VoiceError},
};

pub(crate) struct Sv1G5dDurationStage<'a> {
    tree: &'a PreparedTree,
}

pub(crate) fn is_g5d(tree: &PreparedTree) -> bool {
    tree.node(tree.root_index())
        .map(|node| duration_version(node.type_id).is_some())
        .unwrap_or(false)
}

impl<'a> Sv1G5dDurationStage<'a> {
    pub(crate) fn prepare(tree: &'a PreparedTree) -> Result<Self> {
        g5_duration::validate(tree).map_err(|error| VoiceError::new(error.to_string()))?;
        let root = tree.node(tree.root_index())?;
        let formatter = tree.node(root.children[0])?;
        if !crate::synthesis::voice::embedded::matches_tag(formatter.type_id, "_durfv1") {
            return Err(VoiceError::new("SV1 duration formatter is not _durfv1"));
        }
        Ok(Self { tree })
    }

    pub(crate) fn predict(
        &self,
        records: &[DurationRecord],
        scales: Option<&[f32]>,
    ) -> Result<Sv1DurationResult> {
        let mut notes = Vec::with_capacity(records.len());
        let mut phones = Vec::new();
        for record in records {
            let (_, seconds) = frontend::timing(record)?;
            if record.phones.is_empty() {
                continue;
            }
            let note_index = notes.len();
            notes.push(seconds);
            for phone in &record.phones {
                if phone.onset_offset_seconds.is_some_and(|offset| offset != 0.0) {
                    return Err(VoiceError::new("SV1 synthesis does not yet support phoneme onset offsets"));
                }
                phones.push(TimedPhone {
                    xsampa: phone.xsampa,
                    note_index,
                    language: phone.language.clone(),
                    token: phone.token.clone(),
                    frames: 0,
                });
            }
        }
        // Keep the exact inventory mapping used to build the network input.
        let mut identities = Vec::with_capacity(phones.len());
        let values = if phones.is_empty() {
            Vec::new()
        } else {
            g5_duration::predict(self.tree, notes.into_iter(), &phones, |id| identities.push(id))
                .map_err(|error| VoiceError::new(error.to_string()))?
        };
        let classes: Vec<_> = identities.iter().map(|id| id.source_class).collect();
        let (durations, record_seconds) = postprocess::allocate(
            records, &classes, values.len(), scales, |range, _| Ok(values[range].to_vec()),
        )?;
        let features = durations.iter().zip(identities).map(|(phone, id)| {
            let record = &records[phone.record_index];
            PhoneFeatures {
                unified_phone_index: id.unified_phone_index,
                language_index: id.language_index,
                left_index: phone.phone_index,
                right_index: record.phones.len() - phone.phone_index - 1,
                pitch: record.note.pitch + record.pitch_offset,
                duration: phone.duration_seconds as f32,
                record_index: phone.record_index,
                used_silence_fallback: id.used_silence_fallback,
            }
        }).collect();
        Ok(Sv1DurationResult {
            result: DurationResult {
                natural_frames: durations.iter().map(|phone| phone.frames).collect(),
                durations,
                prediction: DurationPrediction {
                    phones: features,
                    scalars: values.into_iter().map(|value| value as f32).collect(),
                    impulse_values: Vec::new(),
                    impulse_positions: Vec::new(),
                },
            },
            record_seconds,
        })
    }
}
