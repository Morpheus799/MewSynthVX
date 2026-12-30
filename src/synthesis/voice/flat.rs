mod crypto;
mod defaults;
mod materialize;

use super::{PreparedVoice, Result, VoiceError, config::VoiceConfiguration};
use serde_json::Value;
use std::{
    fs::File,
    io::Read,
    path::{Path, PathBuf},
};

pub(super) fn read(path: &Path, limit: usize) -> Result<Vec<u8>> {
    let file = File::open(path)?;
    let length = file.metadata()?.len();
    if length > limit as u64 {
        return Err(VoiceError::new("Flat source exceeds its size limit"));
    }
    let mut bytes = Vec::new();
    file.take(limit as u64 + 1).read_to_end(&mut bytes)?;
    if bytes.len() as u64 != length {
        return Err(VoiceError::new("Flat source changed during reading"));
    }
    Ok(bytes)
}
pub(super) fn is_profile(path: &Path) -> bool {
    if !path
        .extension()
        .is_some_and(|e| e.eq_ignore_ascii_case("nofs"))
    {
        return false;
    }
    let Ok(file) = File::open(path) else {
        return false;
    };
    let mut bytes = Vec::new();
    if file.take(196).read_to_end(&mut bytes).is_err() {
        return false;
    }
    bytes.get(192..196) == Some(b"SVDB")
        || bytes
            .strip_prefix(&[0xef, 0xbb, 0xbf])
            .unwrap_or(&bytes)
            .iter()
            .find(|b| !b.is_ascii_whitespace())
            == Some(&b'{')
}
pub(super) struct Profile {
    pub json: Value,
    pub path: PathBuf,
    pub configuration: VoiceConfiguration,
}
impl Profile {
    pub fn open(path: &Path) -> Result<Self> {
        let bytes = read(path, 4 * 1024 * 1024 + 256)?;
        let bytes = if bytes.get(192..196) == Some(b"SVDB") {
            if bytes.len() < 232 {
                return Err(VoiceError::new("Truncated Flat profile"));
            }
            crypto::decode(&bytes[196..212], &bytes[212..bytes.len() - 4])?
        } else {
            bytes
        };
        let json: Value =
            serde_json::from_slice(bytes.strip_prefix(&[0xef, 0xbb, 0xbf]).unwrap_or(&bytes))
                .map_err(|e| VoiceError::new(format!("Invalid Flat profile: {e}")))?;
        if json.get("enable").and_then(Value::as_bool) == Some(false) {
            return Err(VoiceError::new("Flat profile is disabled"));
        }
        let string = |key: &str| {
            json.get(key)
                .and_then(Value::as_str)
                .unwrap_or("")
                .to_owned()
        };
        let language = match json.get("language").and_then(Value::as_str) {
            Some(language) => normalize(language).ok_or_else(|| {
                VoiceError::new("Flat profile language must identify a recognized native language")
            })?,
            None => defaults::LANGUAGE.to_owned(),
        };
        let f0 = json
            .get("f0_enhancement")
            .and_then(Value::as_f64)
            .unwrap_or(1.0) as f32;
        let mut configuration = VoiceConfiguration::from_materialized(
            string("name"),
            string("version"),
            string("vendor"),
            language,
            f0,
        )?;
        let rap_languages = support_languages(&json)?;
        let mut singing_languages = rap_languages.clone();
        // Flat exposes the native language independently of .multi. It is valid
        // for .multi to omit it (including an empty array). This does not imply
        // that the native language supports rap.
        if !singing_languages.contains(&configuration.default_language) {
            singing_languages.push(configuration.default_language.clone());
        }
        configuration.sv1_features.hdvm = true;
        configuration.sv1_features.rap_languages = rap_languages;
        configuration.supported_languages = singing_languages;
        if let Some(styles) = json.get("styles").and_then(Value::as_array) {
            let names = styles
                .iter()
                .filter_map(|v| v.get("name").and_then(Value::as_str))
                .filter(|n| !matches!(*n, "(base)" | "(default)"))
                .map(str::to_owned)
                .collect::<Vec<_>>();
            configuration.styles = names.clone();
            configuration.resolve_embedded_styles(&names)?;
        }
        Ok(Self {
            json,
            path: path.to_owned(),
            configuration,
        })
    }
    pub fn model(&self, role: &str) -> Result<PathBuf> {
        let (current, legacy, folders, default) = match role {
            "timbre" => (
                "acoustic",
                "base_model",
                &["acoustic", "base"][..],
                defaults::ACOUSTIC_MODEL,
            ),
            "duration" => (
                "duration",
                "timing_model",
                &["duration", "timing"][..],
                defaults::DURATION_MODEL,
            ),
            "f0" => ("f0", "f0_model", &["f0"][..], defaults::F0_MODEL),
            "vocoder" => (
                "vocoder",
                "pitch_model",
                &["vocoder", "sing"][..],
                defaults::VOCODER_MODEL,
            ),
            _ => return Err(VoiceError::new("Unknown Flat model role")),
        };
        let reference = match self.json.get(current).or_else(|| self.json.get(legacy)) {
            None => default,
            Some(Value::String(reference)) => reference,
            Some(_) => {
                return Err(VoiceError::new(format!(
                    "Invalid Flat {role} model reference"
                )));
            }
        };
        if reference.is_empty() {
            return Err(VoiceError::new(format!(
                "R2 AI Flat manifest does not select a {role} model"
            )));
        }
        let reference = if reference.ends_with(".dnni") {
            reference.to_owned()
        } else {
            format!("{reference}.dnni")
        };
        let file = Path::new(&reference);
        if file
            .components()
            .any(|c| !matches!(c, std::path::Component::Normal(_)))
        {
            return Err(VoiceError::new("Invalid Flat model reference"));
        }

        // 1. Installed `.sfpk` packages bundle their models directly inside the voice directory.
        let mut local = Vec::new();
        if let Some(voice_dir) = self.path.parent() {
            let bundled = voice_dir.join("models");
            local.push(bundled.join(file));
            for directory in folders {
                local.push(bundled.join(directory).join(file));
                local.push(voice_dir.join(directory).join(file));
            }
            local.push(voice_dir.join(file));
        }
        if let Some(found) = pick_consistent_model(local)? {
            return Ok(found);
        }

        // 2. Otherwise resolve from configured unified voice folders (and any legacy model root).
        let settings =
            crate::synthesis::settings::SynthesisSettings::load().map_err(VoiceError::new)?;
        let mut search_bases = Vec::new();
        for ancestor in self.path.ancestors().skip(1).take(4) {
            search_bases.push(ancestor.to_path_buf());
        }
        #[cfg(windows)]
        if let Some(documents) = crate::platform::documents_directory() {
            search_bases.push(documents.join("OPSV/Dreamtonics/Synthesizer V Studio"));
        }
        search_bases.extend(crate::synthesis::install::apps::flat_resource_folders());
        for (_, root) in settings.scan_roots() {
            search_bases.push(root);
        }
        if let Some(legacy_models) = settings.r2_ai_flat_models.as_deref() {
            search_bases.push(legacy_models.to_path_buf());
        }
        let mut shared = Vec::new();
        for base in search_bases {
            if !base.is_dir() {
                continue;
            }
            let candidates = [
                base.clone(),
                base.join("models"),
                base.join("R2 AI Flat/models"),
                base.join("data/Dreamtonics/Synthesizer V Studio/models"),
            ];
            for root in &candidates {
                if !root.is_dir() {
                    continue;
                }
                for directory in folders {
                    shared.push(root.join(directory).join(file));
                }
                shared.push(root.join(file));
            }
        }
        pick_consistent_model(shared)?
            .ok_or_else(|| VoiceError::new(format!("Selected Flat {role} model is missing")))
    }
}
fn pick_consistent_model(mut choices: Vec<PathBuf>) -> Result<Option<PathBuf>> {
    choices.retain(|p| p.is_file());
    choices.sort();
    choices.dedup();
    let Some(first) = choices.first() else {
        return Ok(None);
    };
    if choices.len() > 1 {
        let expected = read(first, 128 * 1024 * 1024)?;
        for candidate in &choices[1..] {
            if read(candidate, 128 * 1024 * 1024)? != expected {
                return Err(VoiceError::new(
                    "Selected Flat model has conflicting source files",
                ));
            }
        }
    }
    Ok(Some(first.clone()))
}
fn support_languages(json: &Value) -> Result<Vec<String>> {
    // Singer::supportLanguages catches both a missing field and JSON type
    // failures; the original returns its fixed legacy default in either case.
    let entries = match json.get("support_languages").and_then(Value::as_array) {
        Some(values) if values.iter().all(Value::is_string) => values
            .iter()
            .filter_map(Value::as_str)
            .collect::<Vec<_>>(),
        _ => defaults::LANGUAGES.to_vec(),
    };
    let mut languages = Vec::new();
    for (index, text) in entries.into_iter().enumerate() {
        // The original Flat NOFS hook joins array members with spaces.
        for text in text.split_whitespace() {
            let language = normalize(text).ok_or_else(|| {
                VoiceError::new(format!(
                    "Flat profile support_languages[{index}] contains an unrecognized language"
                ))
            })?;
            if !languages.contains(&language) {
                languages.push(language);
            }
        }
    }
    Ok(languages)
}

fn normalize(text: &str) -> Option<String> {
    let normalized = text.trim().to_ascii_lowercase();
    let alias = match normalized.as_str() {
        "ja" | "jp" => "japanese",
        "zh" | "cn" => "mandarin",
        "en" => "english",
        "ko" | "kr" => "korean",
        "yue" => "cantonese",
        "es" => "spanish",
        _ => normalized.as_str(),
    };
    crate::model::Language::parse(alias).map(|language| language.id().to_owned())
}
pub(super) fn load(path: &Path) -> Result<(PreparedVoice, VoiceConfiguration)> {
    let profile = Profile::open(path)?;
    let mut voice = materialize::prepare(&profile)?;
    let mut configuration = profile.configuration;
    let tree = voice.model("timbre")?;
    let node = tree.node(tree.root_index())?.children[1];
    let count = tree
        .node(tree.node(node)?.children[0])?
        .children
        .len()
        .checked_sub(1)
        .ok_or_else(|| VoiceError::new("Flat style map is empty"))?;
    let names = crate::synthesis::vocal_modes::ordered_style_names(tree, node, count)?;
    configuration.resolve_embedded_styles(&names)?;
    voice = voice.with_vocal_modes(Some(names))?;
    if let Some(error) = &voice.summary().stage_preparation_error {
        return Err(VoiceError::new(error.clone()));
    }
    Ok((voice, configuration))
}
