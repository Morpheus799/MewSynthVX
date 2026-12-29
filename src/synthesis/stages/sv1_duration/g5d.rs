//! SV1 AI duration models whose root is a G5d duration graph (`_pdcnv0/1/2`).

use crate::synthesis::{
    r2_std::automatic_f0::g5,
    stages::{
        duration::{
            DurationPrediction, DurationRecord, DurationResult, PhoneDuration, PhoneFeatures,
        },
        f0::{frontend::FrontendNote, TimedPhone},
    },
    voice::{PreparedTree, Result, VoiceError},
};

pub(crate) struct Sv1G5dDurationStage<'a> {
    tree: &'a PreparedTree,
}

pub(crate) fn is_g5d(tree: &PreparedTree) -> bool {
    tree.node(tree.root_index())
        .map(|node| g5::duration_version(node.type_id).is_some())
        .unwrap_or(false)
}

impl<'a> Sv1G5dDurationStage<'a> {
    pub(crate) fn prepare(tree: &'a PreparedTree) -> Result<Self> {
        g5::duration::validate(tree).map_err(|error| VoiceError::new(error.to_string()))?;
        Ok(Self { tree })
    }

    pub(crate) fn predict(&self, records: &[DurationRecord]) -> Result<(DurationResult, Vec<f64>)> {
        let mut notes = Vec::with_capacity(records.len());
        let mut phones = Vec::new();
        let mut note_of_record = Vec::with_capacity(records.len());
        for record in records.iter() {
            if record.phones.is_empty() {
                note_of_record.push(None);
                continue;
            }
            let index = notes.len();
            note_of_record.push(Some(index));
            notes.push(FrontendNote {
                leading_gap_seconds: 0.0,
                gap_prefix: Vec::new(),
                gap_suffix: 0,
                phones: record.phones.iter().map(|phone| phone.token.clone()).collect(),
                pitch: record.note.pitch + record.pitch_offset,
                pitch_offset: record.pitch_offset,
                duration_seconds: record.note.duration_seconds,
                frame_seconds: record.note.hop_samples / f64::from(record.note.sample_rate),
                kind: 0,
                flag: false,
                even_syllable_duration: false,
                sv2_parts: false,
                tag: None,
                parts: record.parts,
                part_index: record.part_index,
                appended_durations: Vec::new(),
                performance: crate::model::NotePerformance::default(),
            });
            for phone in &record.phones {
                phones.push(TimedPhone {
                    xsampa: phone.xsampa,
                    note_index: index,
                    language: phone.language.clone(),
                    token: phone.token.clone(),
                    frames: 0,
                });
            }
        }
        let score = crate::synthesis::r2_std::dds_pitch::Score {
            notes,
            note_rows: Vec::new(),
            phones,
            durations: Vec::new(),
        };
        let values = g5::duration::predict(self.tree, &score)
            .map_err(|error| VoiceError::new(error.to_string()))?;
        let mut durations = Vec::with_capacity(values.len());
        let mut features = Vec::with_capacity(values.len());
        let mut record_seconds = Vec::with_capacity(records.len());
        let mut cursor = 0_usize;
        for (record_index, record) in records.iter().enumerate() {
            if note_of_record.get(record_index).copied().flatten().is_none() {
                record_seconds.push(record.note.duration_seconds);
                continue;
            }
            let mut total = 0.0_f64;
            for phone_index in 0..record.phones.len() {
                let seconds = *values.get(cursor).ok_or_else(|| {
                    VoiceError::new("SV1 duration prediction is shorter than the phone timeline")
                })?;
                durations.push(PhoneDuration {
                    record_index,
                    phone_index,
                    duration_seconds: seconds,
                    frames: 0,
                });
                features.push(PhoneFeatures {
                    unified_phone_index: 0,
                    language_index: 0,
                    left_index: 0,
                    right_index: 0,
                    pitch: record.note.pitch + record.pitch_offset,
                    duration: seconds as f32,
                    record_index,
                    used_silence_fallback: false,
                });
                total += seconds;
                cursor += 1;
            }
            record_seconds.push(total);
        }
        if cursor != values.len() {
            return Err(VoiceError::new("SV1 duration prediction has surplus values"));
        }
        if let Some(first) = records.first() {
            let step = super::frontend::timing(first)?.0;
            assign_phone_frames(&mut durations, step)?;
        }
        let natural_frames = durations.iter().map(|phone| phone.frames).collect();
        Ok((
            DurationResult {
                durations,
                natural_frames,
                prediction: DurationPrediction {
                    phones: features,
                    scalars: values.iter().map(|value| *value as f32).collect(),
                    impulse_values: Vec::new(),
                    impulse_positions: Vec::new(),
                },
            },
            record_seconds,
        ))
    }
}

fn assign_phone_frames(phones: &mut [PhoneDuration], step: f64) -> Result<()> {
    let reciprocal_step = f64::from(1.0_f32 / step as f32);
    let mut accumulated = 0.0;
    let mut previous = 0_usize;
    for phone in phones {
        accumulated += phone.duration_seconds;
        let boundary = (accumulated * reciprocal_step).round();
        if !boundary.is_finite() || boundary < 0.0 || boundary >= f64::from(i32::MAX) {
            return Err(VoiceError::new(
                "SV1 acoustic phone boundary exceeds its frame range",
            ));
        }
        let end = (boundary as usize).max(previous + 1);
        phone.frames = end - previous;
        previous = end;
    }
    Ok(())
}
