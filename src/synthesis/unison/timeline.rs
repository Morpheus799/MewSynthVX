use crate::synthesis::{
    score::{PreparedPhrase, FRAME_SECONDS},
    stages::f0::frontend::FrontendNote,
    voice::{Result, VoiceError},
};

/// One ensemble timeline entry. The part records of a multi-syllable note
/// share one word duration and a `part_index` split, so they disperse as one
/// unit instead of one unit per syllable.
pub(super) struct Unit {
    pub start: usize,
    pub count: usize,
}

pub(super) fn units(notes: &[FrontendNote]) -> Vec<Unit> {
    let mut units = Vec::with_capacity(notes.len());
    let mut index = 0;
    while index < notes.len() {
        let first = &notes[index];
        let count = first.parts as usize;
        if first.parts > 1
            && first.part_index == 0
            && count <= notes.len() - index
            && notes[index..index + count]
                .iter()
                .enumerate()
                .all(|(i, note)| note.parts == first.parts && note.part_index as usize == i)
        {
            units.push(Unit { start: index, count });
            index += count;
        } else {
            units.push(Unit { start: index, count: 1 });
            index += 1;
        }
    }
    units
}

pub(super) fn dispersed_boundaries(
    notes: &[FrontendNote],
    units: &[Unit],
    variations: &[[f64; 2]],
) -> Result<Vec<f64>> {
    if notes.is_empty() || units.is_empty() || units.len() != variations.len() {
        return Err(VoiceError::new("Unison dispersion and note timelines differ"));
    }
    let duration = |index: usize| -> Result<f64> {
        let unit = units
            .get(index)
            .ok_or_else(|| VoiceError::new("Unison dispersion unit is out of range"))?;
        notes
            .get(unit.start)
            .map(|note| note.duration_seconds)
            .ok_or_else(|| VoiceError::new("Unison dispersion note is out of range"))
    };
    let mut central = Vec::with_capacity(units.len() + 1);
    central.push(0.0);
    for index in 0..units.len() {
        central.push(central.last().unwrap() + duration(index)?);
    }
    for index in 1..units.len() {
        let shift = variations[index][0];
        let bounded = if shift < 0.0 {
            shift.max(-(central[index] - central[index - 1]) * 0.5)
        } else {
            shift.min((central[index + 1] - central[index]) * 0.5)
        };
        central[index] += bounded;
    }
    for index in 0..units.len() {
        central[index] = (central[index] / FRAME_SECONDS).round() * FRAME_SECONDS;
        if index > 0 {
            central[index] = central[index].max(central[index - 1]);
        }
    }
    let mut boundaries = Vec::with_capacity(central.len());
    boundaries.push(0.0);
    for pair in central.windows(2) {
        let duration = ((pair[1] - pair[0]) / FRAME_SECONDS).round() * FRAME_SECONDS;
        boundaries.push(boundaries.last().unwrap() + duration);
    }
    Ok(boundaries)
}

pub(super) fn apply(
    phrase: &mut PreparedPhrase,
    units: &[Unit],
    boundaries: &[f64],
    variations: &[[f64; 2]],
) -> Result<()> {
    let count = phrase.notes.len();
    if boundaries.len() != units.len() + 1
        || variations.len() != units.len()
        || phrase.unison_notes.len() != count
        || phrase.provider_source.len() != count
        || phrase.records.len() != count
        || units.iter().any(|unit| {
            unit.count == 0
                || unit
                    .start
                    .checked_add(unit.count)
                    .is_none_or(|end| end > count)
        })
    {
        return Err(VoiceError::new("Unison member timelines differ"));
    }

    for (unit_index, unit) in units.iter().enumerate() {
        let duration = boundaries[unit_index + 1] - boundaries[unit_index];
        for index in unit.start..unit.start + unit.count {
            let source = &mut phrase.unison_notes[index];
            let pitch = (f64::from(source.pitch) + variations[unit_index][1]) as f32;
            let pitch_delta = pitch - source.pitch;
            source.duration_seconds = duration;
            source.pitch = pitch;

            let note = &mut phrase.notes[index];
            note.duration_seconds = duration;
            note.pitch = (f64::from(note.pitch) + f64::from(pitch_delta)) as f32;

            let record = &mut phrase.records[index];
            record.note.duration_seconds = duration;
            record.note.pitch = note.pitch;

            let provider = &mut phrase.provider_source[index];
            provider.duration_seconds = duration;
            provider.pitch = (f64::from(provider.pitch) + f64::from(pitch_delta)) as f32;
        }
    }
    Ok(())
}
