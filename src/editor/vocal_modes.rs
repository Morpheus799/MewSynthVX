use super::Editor;
use crate::{
    model::{EntityId, Extra, GroupRef, PublicModeComponent, PublicModeMap},
    synthesis::voice::{VoiceInventory, VoiceFamily},
};
use serde_json::{Map, Value};

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct VocalModeEditCapability {
    catalogue: Vec<String>,
    independent_lanes: bool,
    native_sv1: bool,
    minimum:i32,
    maximum:i32,
}

impl VocalModeEditCapability {
    pub fn from_inventory(inventory: &VoiceInventory) -> Result<Self, String> {
        let config = inventory.configuration.as_ref().ok_or("Voice configuration has not loaded.")?;
        if !config.speakers.is_empty() {
            let prepared=inventory.preparation().ok_or("Waiting for choir member models and vocal mode catalogs.")?;
            if prepared.member_vocal_modes.len()!=config.speakers.len()
                || prepared.summary().stage_preparation_error.is_some()
            {return Err("Choir member vocal mode catalogs or models are not ready.".into());}
        }
        Self::from_catalogue(config.family, config.vocal_mode_names(), crate::synthesis::experiments::ExperimentalSettings::ui())
    }

    pub(crate) fn from_catalogue(family: VoiceFamily, modes: &[String], settings: crate::synthesis::experiments::ExperimentalSettings) -> Result<Self,String> {
        let mut capability=Self::from_parts(family,Some(modes))?;
        let range=settings.style_range();
        capability.minimum=range.0 as i32;capability.maximum=range.1 as i32;
        Ok(capability)
    }

    fn from_parts(family: VoiceFamily, resolved: Option<&[String]>) -> Result<Self, String> {
        let catalogue = resolved.ok_or("The vocal mode catalog has not loaded.")?;
        if catalogue.is_empty() { return Err("This voice has no public vocal modes.".into()); }
        Ok(Self { catalogue: catalogue.to_vec(), independent_lanes: family==VoiceFamily::Sv2,native_sv1:family==VoiceFamily::Sv1,minimum:0,maximum:150 })
    }

    pub fn independent_lanes(&self)->bool {self.independent_lanes}

    fn inherits_track_modes(&self, reference: &GroupRef, main_reference_id: EntityId) -> bool {
        reference.id != main_reference_id
            && reference.extra.get("voice")
                .and_then(|voice| voice.get("vocalModeInherited"))
                .and_then(Value::as_bool)
                .unwrap_or(self.native_sv1)
    }
}

pub struct VocalModeSelection {
    pub reference_id: EntityId,
    pub controls: PublicModeMap,
}

fn controls(extra: &Extra) -> Result<PublicModeMap, String> {
    let Some(voice) = extra.get("voice") else { return Ok(PublicModeMap::new()); };
    let voice = voice.as_object().ok_or("The voice field is not an object; its original value is preserved and vocal modes cannot be edited.")?;
    let Some(value) = voice.get("vocalModeParams") else { return Ok(PublicModeMap::new()); };
    Ok(crate::model::project_vocal_modes(value, -300.0, 300.0))
}

impl Editor {
    pub fn vocal_mode_selection_for(&self, capability: &VocalModeEditCapability) -> Result<VocalModeSelection, String> {
        let mut selection = self.vocal_mode_selection()?;
        let track = self.current_track();
        let reference = self.active_ref().unwrap_or(&track.main_ref);
        if capability.inherits_track_modes(reference, track.main_ref.id) {
            selection.controls = controls(&track.main_ref.extra)?;
        }
        Ok(selection)
    }

    pub fn vocal_mode_selection(&self) -> Result<VocalModeSelection, String> {
        let track = self.current_track();
        if track.is_instrumental() { return Err("Audio tracks cannot have vocal modes.".into()); }
        let reference = self.active_ref().unwrap_or(&track.main_ref);
        let local = controls(&reference.extra)?;

        Ok(VocalModeSelection {reference_id:reference.id, controls:local})
    }

    pub fn set_vocal_mode_component(
        &mut self, reference_id: EntityId, capability: &VocalModeEditCapability,
        name: &str, component: PublicModeComponent, value: f64,
    ) -> Result<bool, String> {
        self.set_vocal_mode_components(reference_id, capability, name, &[(component, value)])
    }

    pub fn set_vocal_mode_components(
        &mut self, reference_id: EntityId, capability: &VocalModeEditCapability,
        name: &str, changes: &[(PublicModeComponent, f64)],
    ) -> Result<bool, String> {
        if self.is_editing() { return Err("Finish the current edit before adjusting vocal modes.".into()); }
        let reference = self.active_ref().unwrap_or(&self.current_track().main_ref);
        if reference.id != reference_id {
            return Err("The selected note group has changed; the previous vocal mode edit was canceled.".into());
        }
        let mut working = reference.clone();
        capability.patch(&mut working, &self.current_track().main_ref, name, changes)?;
        let next = working.extra;
        if next == reference.extra { return Ok(false); }
        self.begin("Adjust vocal mode");
        let track = self.project.tracks.iter_mut().find(|track| track.id == self.track)
            .expect("selected track exists");
        let target = std::iter::once(&mut track.main_ref).chain(&mut track.groups)
            .find(|reference| reference.id == reference_id).expect("validated selected reference");
        target.extra = next;
        self.finish();
        Ok(true)
    }
}

impl VocalModeEditCapability {
    /// Apply a validated patch to a disposable reference. Both the editor and
    /// agent commit their working copy only after every change succeeds.
    pub(crate) fn patch(
        &self, reference: &mut GroupRef, main: &GroupRef, name: &str,
        changes: &[(PublicModeComponent, f64)],
    ) -> Result<(), String> {
        if changes.is_empty() { return Ok(()); }
        if !self.independent_lanes && ![
            PublicModeComponent::Pitch,PublicModeComponent::Timbre,PublicModeComponent::Pronunciation,
        ].iter().all(|component|changes.iter().any(|(changed,_)|changed==component)) {
            return Err("Upgrade the voice to version 2 to individually control pitch, timbre, and pronunciation.".into());
        }
        if changes.iter().any(|(_, value)| !value.is_finite() || !(f64::from(self.minimum)..=f64::from(self.maximum)).contains(value)) {
            return Err(format!("Vocal mode values must be finite numbers within {}..{}.",self.minimum,self.maximum));
        }
        if !self.catalogue.iter().any(|entry| entry == name) {
            return Err("The saved or selected vocal mode is not in this voice's public catalogue; the project was not changed.".into());
        }
        let inherits_track_modes = self.inherits_track_modes(reference, main.id);
        let selected = controls(if inherits_track_modes { &main.extra } else { &reference.extra })?;
        if changes.iter().all(|(_, value)| *value == 0.0) && !selected.contains_key(name) {
            return Ok(());
        }
        let voice = reference.extra.entry("voice".into()).or_insert_with(|| Value::Object(Map::new()))
            .as_object_mut().ok_or("voice must be an object")?;
        if inherits_track_modes {
            voice.insert("vocalModeInherited".into(), Value::Bool(false));
            voice.insert("vocalModeParams".into(), main.extra.get("voice").and_then(|v| v.get("vocalModeParams"))
                .cloned().unwrap_or_else(|| Value::Object(Map::new())));
        }
        let params = voice.entry("vocalModeParams").or_insert_with(|| Value::Object(Map::new()))
            .as_object_mut().ok_or("The vocalModeParams field must be an object")?;
        let initial = selected.get(name).cloned().unwrap_or_default();
        let stored = params.entry(name).or_insert_with(|| Value::Object(Map::new()));
        if stored.is_number() {
            *stored = serde_json::to_value(initial).map_err(|error| error.to_string())?;
        }
        let mode = stored
            .as_object_mut().ok_or("A vocal mode must be an object with separate pitch, timbre, and pronunciation fields")?;
        for &(component, value) in changes {
            let field = match component {
                PublicModeComponent::Timbre => "timbre",
                PublicModeComponent::Pronunciation => "pronunciation",
                PublicModeComponent::Pitch => "pitch",
            };
            mode.insert(field.into(), Value::from(value));
        }

        if mode.keys().all(|key| matches!(key.as_str(), "pitch" | "timbre" | "pronunciation"))
            && ["pitch","timbre","pronunciation"].iter().all(|key|
            mode.get(*key).is_none_or(|value| value.as_f64() == Some(0.0)))
        {
            params.remove(name);
        }
        Ok(())
    }
}
