//! Immutable catalogue snapshot for a query or script. Only the public fields
//! below cross the bridge. Never load acoustic models to enumerate singers.
mod panel;
use crate::{
    model::{GroupRef, Parameter, Track},
    synthesis::{
        experiments::ExperimentalSettings,
        runtime::Runtime,
        voice::{VoiceCatalog, VoiceFamily, VoiceRevision},
    },
};
use serde::Serialize;
use serde_json::{Value, json};
use std::sync::Arc;

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub(super) struct Singer {
    pub database_id: String,
    pub revision: VoiceRevision,
    pub name: String,
    pub family: VoiceFamily,
    default_language: Option<String>,
    languages: Vec<String>,
    pub vocal_modes: Vec<String>,
    hidden_vocal_modes: Vec<String>,
    mode_catalogue_complete: bool,
    pub modes_ready: bool,
}

pub(super) struct Voices {
    catalog: Option<Arc<VoiceCatalog>>,
    pub entries: Vec<Singer>,
    pub settings: ExperimentalSettings,
}

impl Voices {
    pub fn new(runtime: &Runtime) -> Self {
        let catalog = runtime.library.shared_catalog();
        let entries = catalog
            .iter()
            .flat_map(|c| &c.entries)
            .filter(|e| e.availability.is_loadable())
            .filter_map(|e| {
                let family = e.family?;
                let loaded = runtime.inventory(&e.selection());
                let full = loaded.and_then(|v| v.configuration.as_ref());
                let config = full.or(e.configuration.as_ref());
                let choir = config.is_some_and(|c| !c.speakers.is_empty());
                let modes_ready = !choir
                    || loaded.is_some_and(|v| {
                        crate::editor::VocalModeEditCapability::from_inventory(v).is_ok()
                    });
                Some(Singer {
                    database_id: e.database_id.clone(),
                    revision: e.revision,
                    family,
                    name: e.display_name.clone(),
                    default_language: config.map(|c| c.default_language.clone()),
                    languages: config
                        .map_or_else(|| e.languages.clone(), |c| c.singing_languages()),
                    vocal_modes: config
                        .map(|c| c.vocal_mode_names().to_vec())
                        .unwrap_or_default(),
                    hidden_vocal_modes: config.map(|c| c.hidden_styles.clone()).unwrap_or_default(),
                    mode_catalogue_complete: family.is_standard()
                        || (full.is_some() && modes_ready),
                    modes_ready,
                })
            })
            .collect();
        Self {
            catalog,
            entries,
            settings: runtime.library.settings.experiments,
        }
    }

    pub fn resolve(&self, track: &Track, reference: &GroupRef) -> Option<&Singer> {
        let key = self
            .catalog
            .as_ref()?
            .resolve(&track.main_ref.database, &reference.database)
            .ok()??;
        self.entries
            .iter()
            .find(|s| s.database_id == key.database_id && s.revision == key.revision)
    }
}

impl Singer {
    pub fn check_mode(&self, name: &str) -> Result<(), String> {
        if !self.modes_ready {
            return Err("Load the choir and wait for its member modes before editing".into());
        }
        if self.vocal_modes.iter().any(|mode| mode == name) {
            return Ok(());
        }
        let hint = if self.mode_catalogue_complete {
            ""
        } else {
            " Load the singer to discover hidden modes."
        };
        Err(format!(
            "Unknown vocal mode {name} for {} {}. Available modes: {}.{hint}",
            self.name,
            self.revision,
            self.vocal_modes.join(", ")
        ))
    }

    pub fn capabilities(&self, settings: ExperimentalSettings) -> Value {
        let controls = crate::synthesis::parameters::VOICE_CONTROLS.map(|spec| {
            let limit = self.panel_limit(spec, settings);
            json!({"key":spec.key,"supported":limit.is_some(),"unit":spec.unit,
                "min":limit.map(|l| -l),"max":limit})
        });
        json!({"voice":self,"parameters":parameters(Some(self),settings),
            "sv1StaticShaping":(self.family==VoiceFamily::Sv1).then_some("Native SV1 uses timbre. Pitch and pronunciation are diagnostic projections for imported controls. Each lane floors at zero, softens above 145%, then scales by 1/max(1,sum(min(weight,1))). Add automation before per-frame shaping."),
            "voiceParameters":controls,
            "vocalModeRange":settings.style_range(),"vocalModeOffsetRange":settings.style_offset_range(),
            "independentModeComponents":self.family==VoiceFamily::Sv2})
    }

    pub fn panel_limit(
        &self,
        spec: crate::synthesis::parameters::ParameterSpec,
        settings: ExperimentalSettings,
    ) -> Option<f32> {
        if (self.family.is_standard() && spec.key == "paramToneShift")
            || (self.family == VoiceFamily::Sv2Compatible
                && !settings.active(settings.dds_controls))
        {
            return None;
        }
        let mut limit = spec.limit * settings.expression_factor();
        if self.family == VoiceFamily::R1Std
            && matches!(
                spec.key,
                "paramTension" | "paramBreathiness" | "paramGender"
            )
        {
            limit = limit.min(f32::from_bits(1.2_f32.to_bits() - 1));
        }
        Some(limit)
    }
}

pub(super) fn unsupported(
    p: &Parameter,
    family: VoiceFamily,
    settings: ExperimentalSettings,
) -> Option<&'static str> {
    use Parameter::*;
    use VoiceFamily::*;
    match p {
        Mouth if family != Sv2 => Some("Requires Sv2"),
        Rap => Some("Use the note attribute rIntonation"),
        ToneShift if family == R1Std => Some("Unavailable for R1Std"),
        Vibrato if family.is_standard() => Some("Unavailable for standard voices"),
        Loudness | Tension | Breathiness | Voicing | Gender | ToneShift
            if family == Sv2Compatible && !settings.active(settings.dds_controls) =>
        {
            Some("Enable experimental DDS controls for Sv2Compatible")
        }
        _ => None,
    }
}

pub(super) fn parameters(voice: Option<&Singer>, settings: ExperimentalSettings) -> Value {
    use VoiceFamily::*;
    let families = [Sv1, Sv2Compatible, Sv2, R1Std, R2Std];
    let mut result: Vec<_> = Parameter::ALL
        .into_iter()
        .map(|p| {
            let (min, max) = curve_range(&p, voice, settings);
            let mut item = json!({"key":p.key(),"min":min,"max":max,"default":p.default_value()});
            if let Some(voice) = voice {
                let reason = unsupported(&p, voice.family, settings);
                item["supported"] = json!(reason.is_none());
                if let Some(reason) = reason {
                    item["reason"] = json!(reason);
                }
            } else {
                item["supportedFamilies"] = json!(
                    families
                        .into_iter()
                        .filter(|&f| unsupported(&p, f, settings).is_none())
                        .collect::<Vec<_>>()
                );
                if p == Parameter::Rap {
                    item["reason"] = json!("Use the note attribute rIntonation");
                }
            }
            item
        })
        .collect();
    if let Some(voice) = voice {
        let (min, max) = settings.style_offset_range();
        for name in &voice.vocal_modes {
            result.push(json!({"key":format!("vocalMode_{name}"),"min":min,"max":max,
                "default":0.0,"unit":"percentage points","relative":true,"supported":voice.modes_ready}));
        }
    }
    Value::Array(result)
}

pub(super) fn curve_range(
    p: &Parameter,
    voice: Option<&Singer>,
    settings: ExperimentalSettings,
) -> (f64, f64) {
    if matches!(p, Parameter::VocalMode(_)) {
        return settings.style_offset_range();
    }
    if voice.is_some_and(|s| s.family == VoiceFamily::R1Std)
        && matches!(
            p,
            Parameter::Tension | Parameter::Breathiness | Parameter::Gender
        )
    {
        let high = f64::from(f32::from_bits(1.2_f32.to_bits() - 1));
        return (-high, high);
    }
    p.range()
}
