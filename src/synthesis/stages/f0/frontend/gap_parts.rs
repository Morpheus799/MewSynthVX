use super::{FrontendNote, frame_count};
use crate::synthesis::voice::{Result, VoiceError};

pub(crate) struct Part {
    pub source: usize,
    pub note: FrontendNote,
    pub frames: usize,
}

fn phones(note: &FrontendNote) -> Result<Vec<String>> {
    let end = note
        .phones
        .len()
        .checked_sub(note.gap_suffix)
        .ok_or_else(|| VoiceError::new("Cached gap suffix exceeds source phones"))?;
    Ok(note.phones[..end].to_vec())
}

pub(crate) fn prepare(notes: &[FrontendNote]) -> Result<Option<Vec<Part>>> {
    prepare_parts(notes, false)
}

pub(crate) fn prepare_pitch(notes: &[FrontendNote]) -> Result<Option<Vec<Part>>> {
    prepare_parts(notes, true)
}

pub(in crate::synthesis::stages::f0) fn round_pitch_part(note: &mut FrontendNote) {
    let boundary = |i: u32| {
        let fraction = f64::from(i) / f64::from(note.parts);
        (fraction * note.duration_seconds / note.frame_seconds).round()
    };
    let length = boundary(note.part_index + 1) - boundary(note.part_index);
    note.duration_seconds = length * note.frame_seconds;
    note.parts = 1;
    note.part_index = 0;
}

fn prepare_parts(notes: &[FrontendNote], pitch: bool) -> Result<Option<Vec<Part>>> {
    if !notes.iter().any(|n| n.leading_gap_seconds > 0.0) {
        return Ok(None);
    }
    let mut result = Vec::new();
    let mut index = 0;
    while index < notes.len() {
        let note = &notes[index];
        if note.leading_gap_seconds <= 0.0 {
            let mut cached = note.clone();
            cached.phones = phones(note)?;
            result.push(Part {
                source: index,
                note: cached,
                frames: frame_count(note)?,
            });
            index += 1;
            continue;
        }
        if !note.leading_gap_seconds.is_finite() || note.part_index != 0 || note.parts == 0 {
            return Err(VoiceError::new("Invalid cached syllable gap clock"));
        }
        let end = index
            .checked_add(note.parts as usize)
            .filter(|&end| end <= notes.len())
            .ok_or_else(|| VoiceError::new("Cached syllable word extent exceeds notes"))?;
        if notes[index..end]
            .iter()
            .enumerate()
            .any(|(i, n)| n.parts != note.parts || n.part_index != i as u32)
        {
            return Err(VoiceError::new("Cached syllable word partition changed"));
        }
        let old = notes[index..end]
            .iter()
            .map(frame_count)
            .collect::<Result<Vec<_>>>()?
            .iter()
            .sum::<usize>();
        // A dispersed unison timeline gives each syllable its own duration, so
        // the rebuilt word cannot reuse the first note's duration. Rebuild the
        // word from the summed base clock instead; associated durations stay
        // on their own syllables and are added once.
        let base_frames = notes[index..end].iter().try_fold(0usize, |sum, n| {
            let mut base = n.clone();
            base.appended_durations.clear();
            Ok::<usize, VoiceError>(sum + frame_count(&base)?)
        })?;
        let first_base_frames = {
            let mut whole = note.clone();
            whole.parts = 1;
            whole.part_index = 0;
            whole.appended_durations.clear();
            frame_count(&whole)?
        };
        let count = note
            .parts
            .checked_add(1)
            .ok_or_else(|| VoiceError::new("Cached syllable count overflow"))?;
        let before = result.len();
        for part_index in 0..count {
            let mut part = note.clone();
            if base_frames != first_base_frames {
                part.duration_seconds = base_frames as f64 * note.frame_seconds;
            }
            part.parts = count;
            part.part_index = part_index;
            let source = index + part_index.saturating_sub(1) as usize;
            part.phones = if part_index == 0 {
                note.gap_prefix.clone()
            } else {
                phones(&notes[source])?
            };
            if part.phones.is_empty() {
                return Err(VoiceError::new("Cached gap syllable has no source phones"));
            }
            part.appended_durations = if part_index == 0 {
                Vec::new()
            } else {
                notes[source].appended_durations.clone()
            };
            if pitch {
                round_pitch_part(&mut part);
            }
            result.push(Part {
                source,
                frames: frame_count(&part)?,
                note: part,
            });
        }
        if result[before..].iter().map(|p| p.frames).sum::<usize>() != old {
            return Err(VoiceError::new(
                "Cached syllable partition changed the model clock",
            ));
        }
        index = end;
    }
    Ok(Some(result))
}
