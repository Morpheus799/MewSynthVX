use super::Editor;
use crate::model::EntityId;
use mewsynthvx::style_presets::StylePreset;

fn preset_field(key: &str) -> bool {
    use crate::synthesis::parameters::{CONSONANT_CONTROLS, TUNING_CONTROLS, VOICE_CONTROLS};
    VOICE_CONTROLS.iter().chain(&TUNING_CONTROLS).chain(&CONSONANT_CONTROLS).any(|s| s.key == key)
        || matches!(key, "tF0Offset" | "tF0Left" | "tF0Right" | "dF0Left" | "dF0Right"
            | "tF0VbrStart" | "tF0VbrLeft" | "tF0VbrRight" | "dF0Vbr" | "fF0Vbr" | "pF0Vbr")
        || matches!(key, "vocalModeInherited" | "vocalModePreset" | "relaxedPronunciation" | "europeanPronunciation"
            | "choirNumStems" | "choirPartName" | "choirSeatingSeed" | "choirSeatingFullSize"
            | "choirSeatingCenterIndex" | "choirSeatingSeparation")
}

impl Editor {
    pub fn voice_preset(&self, revision: &str) -> Result<(EntityId, String, StylePreset), String> {
        let track = self.current_track();
        if track.is_instrumental() { return Err("Instrumental tracks cannot use voice presets".into()); }
        let reference = self.active_ref().unwrap_or(&track.main_ref);
        let mut voice = reference.extra.get("voice").cloned().unwrap_or_else(||serde_json::json!({}))
            .as_object().cloned().ok_or("voice must be an object")?;
        let modes = voice.remove("vocalModeParams")
            .map(|value| crate::model::project_vocal_modes(&value, -300.0, 300.0)).unwrap_or_default();
        voice.retain(|key,_| preset_field(key));
        let name = reference.extra.get("voicePresetName").and_then(|v|v.as_str()).unwrap_or("").to_owned();
        let experiments=reference.extra.get("rynthvExperiments").map(|_|crate::synthesis::experiments::ExperimentControls::from_extra(&reference.extra)).transpose().map_err(|e|e.to_string())?;
        Ok((reference.id, name, StylePreset { revision:revision.into(), modes, voice:voice.into_iter().collect(),experiments }))
    }

    pub fn apply_voice_preset(&mut self, reference: EntityId, catalogue: &[String], preset: &StylePreset, name: &str) -> Result<bool,String> {
        if self.is_editing() { return Err("Finish the current edit first".into()); }
        let target = self.active_ref().unwrap_or(&self.current_track().main_ref);
        if target.id != reference { return Err("The selected note group has changed".into()); }
        if target.extra.get("voice").is_some_and(|value| !value.is_object()) { return Err("voice must be an object".into()); }
        preset.validate_for(&preset.revision,catalogue)?;
        let mut extra = target.extra.clone();
        let mut voice = extra.get("voice").and_then(|v| v.as_object()).cloned().unwrap_or_default();
        voice.retain(|key,_| !preset_field(key));
        voice.extend(preset.voice.iter().filter(|(key,_)| preset_field(key)).map(|(k,v)| (k.clone(), v.clone())));
        if !catalogue.is_empty() {
            let value = voice.entry("vocalModeParams").or_insert_with(|| serde_json::json!({}));
            let modes = value.as_object_mut().ok_or("vocalModeParams must be an object")?;
            for key in catalogue {
                let replacement = preset.modes.get(key);
                let mut lanes = modes.get(key).and_then(|v| v.as_object()).cloned().unwrap_or_default();
                lanes.retain(|key,_| !matches!(key.as_str(), "pitch" | "timbre" | "pronunciation"));
                if let Some(control) = replacement {
                    for (field, amount) in [("pitch",control.pitch),("timbre",control.timbre),("pronunciation",control.pronunciation)] {
                        if let Some(amount) = amount { lanes.insert(field.into(), amount.into()); }
                    }
                }
                if lanes.is_empty() && replacement.is_none() { modes.remove(key); }
                else { modes.insert(key.clone(), lanes.into()); }
            }
        }
        extra.insert("voice".into(),serde_json::Value::Object(voice));
        extra.insert("voicePresetName".into(),name.into());
        if let Some(controls)=&preset.experiments {extra.insert("rynthvExperiments".into(),serde_json::to_value(controls).map_err(|e|e.to_string())?);}
        else {extra.remove("rynthvExperiments");}
        if crate::synthesis::parameters::VOICE_CONTROLS.iter().any(|spec|
            preset.voice.get(spec.key).and_then(|v|v.as_f64()).is_some_and(|v|v.abs()>f64::from(spec.limit))) {
            let mut controls=crate::synthesis::experiments::ExperimentControls::from_extra(&extra).map_err(|e|e.to_string())?;
            controls.extended_expression=true;
            extra.insert("rynthvExperiments".into(),serde_json::to_value(controls).map_err(|e|e.to_string())?);
        }
        self.update_preset_settings(reference, extra)
    }

    pub fn name_current_voice_preset(&mut self, reference: EntityId, name: &str) -> Result<bool,String> {
        let target = self.active_ref().unwrap_or(&self.current_track().main_ref);
        let mut extra = target.extra.clone();
        extra.insert("voicePresetName".into(),name.into());
        self.update_preset_settings(reference, extra)
    }

    fn update_preset_settings(&mut self, reference: EntityId, extra: crate::model::Extra) -> Result<bool,String> {
        if self.is_editing() { return Err("Finish the current edit first".into()); }
        let target = self.active_ref().unwrap_or(&self.current_track().main_ref);
        if reference != target.id { return Err("The selected note group has changed".into()); }
        if extra == target.extra { return Ok(false); }
        self.begin("Apply Voice Preset");
        let track = self.project.tracks.iter_mut().find(|t|t.id==self.track).expect("validated track");
        std::iter::once(&mut track.main_ref).chain(&mut track.groups).find(|r|r.id==reference).expect("validated reference").extra=extra;
        self.finish();
        Ok(true)
    }
}
