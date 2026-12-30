use crate::synthesis::{
    stages::{duration::DurationRecord, f0::frontend::FrontendNote},
    voice::{PreparedTree, Result, VoiceError, VoiceFamily},
};

pub(super) fn link_sustains(
    records: &mut [DurationRecord],
    notes: &[FrontendNote],
    family: VoiceFamily,
) -> Result<()> {
    // A blank lyric has its own pitch row but no phones to allocate.
    // Let the previous phone span its time without setting the sustain flag.
    let mut previous: Option<usize> = None;
    for (index, note) in notes.iter().enumerate() {
        if note.kind == 2 || (note.kind == 0 && note.phones.is_empty()) {
            let previous = previous.ok_or_else(|| VoiceError::new("A sustain note lacks a preceding note record"))?;
            let seconds = if family == VoiceFamily::Sv1 {
                note.duration_seconds
            } else {
                crate::synthesis::stages::f0::frontend::frame_count(note)? as f64 * note.frame_seconds
            };
            records[previous].linked_durations_seconds.push(seconds);
        } else if !records[index].phones.is_empty() {
            previous = Some(index);
        }
    }
    Ok(())
}

pub(super) fn redistribute_onsets_with_sv1_vibmod(
    tree: &PreparedTree,
    records: &mut [DurationRecord],
    notes: &mut [FrontendNote],
    phone_sources:&mut [Vec<Option<super::PhoneSource>>],
    family: VoiceFamily,
    sv1_f0_vibmod: bool,
) -> Result<()> {
    if records.len() != notes.len() || records.len()!=phone_sources.len() {
        return Err(VoiceError::new(
            "Onset redistribution requires matching frontend records",
        ));
    }

    let mut prefixes = Vec::with_capacity(records.len());
    for record in records.iter() {
        let classes = record
            .phones
            .iter()
            .map(|phone| -> Result<(Option<&str>, bool)> {
                if phone.separator {
                    return Ok((None, false));
                }
                let resolved = tree.resolve_phone_alphabet(&phone.language, &phone.token, phone.xsampa)?;
                let sv2_break = matches!(phone.token.as_str(), "sil" | "pau")
                    || matches!(resolved.source_class, Some("silence" | "breath"));
                Ok((resolved.source_class, sv2_break))
            })
            .collect::<Result<Vec<_>>>()?;
        prefixes.push(onset_prefix_len(&classes, family, sv1_f0_vibmod));
    }

    let mut previous: Option<usize> = None;
    for (index, &prefix) in prefixes.iter().enumerate() {

        if notes[index].kind == 2 || (notes[index].kind == 0 && notes[index].phones.is_empty()) {
            continue;
        }
        if let Some(previous) = previous {
            let drain = if notes[index].leading_gap_seconds > 0.0 {
                if !records[index].phones[0].separator {
                    return Err(VoiceError::new("Gap prefix lacks its source separator"));
                }
                let take = prefix
                    .max(1)
                    .min(records[index].phones.len().saturating_sub(1));
                if take == 0 {
                    return Err(VoiceError::new("Gap note lacks source phones"));
                }
                notes[index].gap_prefix = records[index].phones[..take]
                    .iter()
                    .map(|p| p.token.clone())
                    .collect();
                notes[previous].gap_suffix = take;
                take
            } else {
                prefix
            };
            if drain > 0 {
                let (earlier, current) = records.split_at_mut(index);
                earlier[previous]
                    .phones
                    .extend(current[0].phones.drain(..drain));
                let (earlier, current) = phone_sources.split_at_mut(index);
                earlier[previous].extend(current[0].drain(..drain));
            }
        }
        previous = Some(index);
    }

    if matches!(family, VoiceFamily::R1Std | VoiceFamily::R2Std) {
        return Err(VoiceError::new("STD banks use their own phoneme allocation"));
    }

    for (record, note) in records.iter().zip(notes) {
        note.phones = record
            .phones
            .iter()
            .map(|phone| phone.token.clone())
            .collect();
    }
    Ok(())
}

fn onset_prefix_len(
    classes: &[(Option<&str>, bool)],
    family: VoiceFamily,
    sv1_f0_vibmod: bool,
) -> usize {
    let mut has_core = false;
    let mut first_stop = None;
    for (index, &(source_class, sv2_break)) in classes.iter().enumerate() {
        let vowel = matches!(source_class, Some("vowel" | "diphthong"));
        let core = match family {
            VoiceFamily::Sv1 | VoiceFamily::R1Std | VoiceFamily::R2Std => vowel,
            VoiceFamily::Sv2Compatible | VoiceFamily::Sv2 => vowel || sv2_break,
        };
        let stop = core
            || (family == VoiceFamily::Sv1
                && !sv1_f0_vibmod
                && index > 0
                && source_class == Some("semivowel"));
        if core {
            has_core = true;
        }
        if stop && first_stop.is_none() {
            first_stop = Some(index);
        }
    }
    if has_core {
        first_stop.unwrap_or(0)
    } else {
        0
    }
}
