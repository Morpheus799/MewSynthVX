use crate::{
    model::*,
    synthesis::{
        phone_conversion::PhoneConversion,
        settings::SynthesisSettings,
        voice::{VoiceCatalog, VoiceFamily},
    },
};
use std::collections::{HashMap, HashSet};

#[derive(Clone, Copy, PartialEq, Eq)]
enum Alphabet {
    Legacy,
    Modern,
    Unresolved,
}

pub(super) fn mark(project: &mut Project) {
    for dictionary in project.dictionaries.values_mut() {
        dictionary
            .legacy_entries
            .extend(dictionary.entries.keys().cloned());
    }
    for group in project
        .library
        .iter_mut()
        .chain(project.tracks.iter_mut().map(|track| &mut track.main_group))
    {
        for note in &mut group.notes {
            if !note.phonemes.is_empty()
                && note
                    .attributes
                    .get("phoneset")
                    .and_then(serde_json::Value::as_str)
                    != Some("system")
            {
                note.extra
                    .insert("rynthvLegacyPhonemes".into(), note.phonemes.clone().into());
            }
        }
    }
}

/// Resolve legacy alphabets before writing a modern native SVP. RVP retains
/// deferred provenance, so a missing bank never loses its original symbols.
pub(super) fn for_export(project: &mut Project) -> Result<(), String> {
    let legacy_dictionary = project
        .dictionaries
        .values()
        .any(|dictionary| !dictionary.legacy_entries.is_empty());
    let legacy_notes = project
        .library
        .iter()
        .chain(project.tracks.iter().map(|track| &track.main_group))
        .flat_map(|group| &group.notes)
        .any(Note::has_legacy_phonemes);
    if !legacy_dictionary && !legacy_notes {
        return Ok(());
    }
    let pending = project
        .library
        .iter()
        .chain(project.tracks.iter().map(|track| &track.main_group))
        .filter(|group| group.notes.iter().any(Note::has_legacy_phonemes))
        .map(|group| group.uuid.clone())
        .collect::<HashSet<_>>();
    let settings = SynthesisSettings::load()?;
    let mut catalog = VoiceCatalog::default();
    for (_, root) in settings.scan_roots() {
        if let Ok(found) = VoiceCatalog::scan(&root) {
            catalog.entries.extend(found.entries);
        }
    }
    let mut contexts = HashMap::<String, Vec<(Language, bool)>>::new();
    let mut unresolved_groups = HashSet::new();
    let mut dictionaries = HashMap::<String, Alphabet>::new();
    for track in &project.tracks {
        for reference in track.references() {
            let needs_notes = pending.contains(&reference.group_id);
            let name = dictionary_name(track, reference);
            let needs_dictionary = legacy_dictionary && project.dictionaries.get(name)
                .is_some_and(|dictionary| !dictionary.legacy_entries.is_empty());
            if !needs_notes && !needs_dictionary {
                continue;
            }
            // Missing, unavailable and ambiguous banks cannot establish an alphabet.
            let configuration = catalog.resolve(&track.main_ref.database, &reference.database)
                .ok().flatten()
                .and_then(|selection| catalog.entry(&selection))
                .and_then(|entry| entry.configuration.as_ref());
            let alphabet = match configuration.map(|config| &config.family) {
                Some(VoiceFamily::Sv2 | VoiceFamily::Sv2Compatible) => Alphabet::Modern,
                Some(VoiceFamily::Sv1 | VoiceFamily::R1Std | VoiceFamily::R2Std) => Alphabet::Legacy,
                None => Alphabet::Unresolved,
            };
            if needs_dictionary {
                dictionaries.entry(name.to_owned())
                    .and_modify(|previous| {
                        if *previous != alphabet {
                            *previous = Alphabet::Unresolved;
                        }
                    })
                    .or_insert(alphabet);
            }
            if !needs_notes {
                continue;
            }
            let Some(configuration) = configuration else {
                unresolved_groups.insert(reference.group_id.clone());
                continue;
            };
            let native = Language::parse(&configuration.default_language)
                .ok_or("Unknown voice language")?;
            let language = database_language(
                &reference.database,
                database_language(&track.main_ref.database, native)?,
            )?;
            contexts.entry(reference.group_id.clone()).or_default()
                .push((language, alphabet == Alphabet::Modern));
        }
    }
    let directory = settings
        .phoneme_data
        .r3_ai_2
        .as_deref()
        .unwrap_or(std::path::Path::new(""));
    let mut conversion = None;
    for (name, dictionary) in &mut project.dictionaries {
        if dictionary.legacy_entries.is_empty() {
            continue;
        }
        match dictionaries.get(name) {
            Some(Alphabet::Legacy) => dictionary.legacy_entries.clear(),
            Some(Alphabet::Modern) => {
                if conversion.is_none() {
                    conversion = Some(
                        PhoneConversion::discover(directory, settings.phone_conversion.as_deref())
                            .map_err(|error| error.to_string())?,
                    );
                }
                let converter = conversion.as_ref().expect("conversion was loaded");
                for word in &dictionary.legacy_entries {
                    if let Some(phones) = std::sync::Arc::make_mut(&mut dictionary.entries).get_mut(word) {
                        let tokens = phones.split_whitespace().map(str::to_owned).collect::<Vec<_>>();
                        *phones = converter.direction(0, dictionary.language.id(), &tokens)
                            .map_err(|error| error.to_string())?.join(" ");
                        std::sync::Arc::make_mut(&mut dictionary.xsampa_entries).remove(word);
                    }
                }
                dictionary.legacy_entries.clear();
            }
            // Preserve provenance for unreferenced, missing and mixed-family dictionaries.
            None | Some(Alphabet::Unresolved) => {}
        }
    }
    if !legacy_notes {
        return Ok(());
    }
    for group in project
        .library
        .iter_mut()
        .chain(project.tracks.iter_mut().map(|track| &mut track.main_group))
    {
        if unresolved_groups.contains(&group.uuid) {
            continue;
        }
        for note in &mut group.notes {
            if !note.has_legacy_phonemes() {
                continue;
            }
            let override_language = note
                .attributes
                .get("languageOverride")
                .and_then(serde_json::Value::as_str)
                .filter(|value| !value.is_empty())
                .and_then(Language::parse);
            // Without one installed voice context the target alphabet is unknown, so
            // the note keeps its original legacy phonemes and provenance unchanged.
            let Some(entries) = contexts.get(&group.uuid) else {
                continue;
            };
            let mut versions = entries
                .iter()
                .map(|(language, modern)| (override_language.unwrap_or(*language), *modern));
            let Some(first) = versions.next() else {
                continue;
            };
            if versions.any(|value| value != first) {
                continue;
            }
            if first.1 {
                if conversion.is_none() {
                    conversion = Some(
                        PhoneConversion::discover(directory, settings.phone_conversion.as_deref())
                            .map_err(|error| error.to_string())?,
                    );
                }
                let tokens = note
                    .phonemes
                    .split_whitespace()
                    .map(str::to_owned)
                    .collect::<Vec<_>>();
                let upgraded = conversion
                    .as_ref()
                    .expect("conversion was loaded")
                    .direction(0, first.0.id(), &tokens)
                    .map_err(|error| error.to_string())?;
                if upgraded.len() != tokens.len() {
                    return Err("Legacy phoneme migration changed control ownership".into());
                }
                note.phonemes = upgraded.join(" ");
                note.attributes.insert("phoneset".into(), "system".into());
            }
            note.extra.remove("rynthvLegacyPhonemes");
        }
    }
    Ok(())
}
