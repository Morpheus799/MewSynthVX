use std::collections::BTreeMap;
use serde::{Deserialize, Deserializer, Serialize};

#[derive(Clone, Debug, Default, PartialEq, Deserialize, Serialize)]
#[serde(try_from = "ModeRepresentation")]
pub struct PublicModeControl {
    #[serde(default, deserialize_with = "optional_number", skip_serializing_if = "Option::is_none")]
    pub pitch: Option<f64>,
    #[serde(default, deserialize_with = "optional_number", skip_serializing_if = "Option::is_none")]
    pub timbre: Option<f64>,
    #[serde(default, deserialize_with = "optional_number", skip_serializing_if = "Option::is_none")]
    pub pronunciation: Option<f64>,
}

#[derive(Deserialize)]
#[serde(untagged)]
enum ModeRepresentation {
    Shared(f64),
    Components(ModeComponents),
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct ModeComponents {
    #[serde(default, deserialize_with = "optional_number")]
    pitch: Option<f64>,
    #[serde(default, deserialize_with = "optional_number")]
    timbre: Option<f64>,
    #[serde(default, deserialize_with = "optional_number")]
    pronunciation: Option<f64>,
}

impl TryFrom<ModeRepresentation> for PublicModeControl {
    type Error = String;
    fn try_from(value: ModeRepresentation) -> Result<Self, String> {
        let value = match value {
            ModeRepresentation::Shared(value) => Self {
                pitch: Some(value), timbre: Some(value), pronunciation: Some(value),
            },
            ModeRepresentation::Components(value) => Self {
                pitch: value.pitch, timbre: value.timbre, pronunciation: value.pronunciation,
            },
        };
        value.validate_storage()?;
        Ok(value)
    }
}

pub type PublicModeMap = BTreeMap<String, PublicModeControl>;

pub fn project_vocal_modes(raw: &serde_json::Value, low: f64, high: f64) -> PublicModeMap {
    let number = |value: &serde_json::Value| value.as_f64().filter(|v| v.is_finite()).map(|v| v.clamp(low, high));
    let mut modes = PublicModeMap::new();
    if let Some(entries) = raw.as_object() {
        for (name, value) in entries {
            let control = if let Some(shared) = number(value) {
                PublicModeControl { pitch: Some(shared), timbre: Some(shared), pronunciation: Some(shared) }
            } else if let Some(lanes) = value.as_object() {
                let lane = |key: &str| lanes.get(key).and_then(number);
                let control = PublicModeControl { pitch: lane("pitch"), timbre: lane("timbre"), pronunciation: lane("pronunciation") };
                if !lanes.is_empty() && control == PublicModeControl::default() { continue; }
                control
            } else {
                continue;
            };
            modes.insert(name.clone(), control);
        }
    }
    modes
}


#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PublicModeComponent { Pitch, Timbre, Pronunciation }

impl PublicModeControl {
    pub fn component(&self, component: PublicModeComponent) -> Option<f64> {
        match component {
            PublicModeComponent::Pitch => self.pitch,
            PublicModeComponent::Timbre => self.timbre,
            PublicModeComponent::Pronunciation => self.pronunciation,
        }
    }

    pub fn validate(&self) -> Result<(), String> {
        for value in [self.pitch, self.timbre, self.pronunciation].into_iter().flatten() {
            if !value.is_finite() || !(0.0..=150.0).contains(&value) {
                return Err("Vocal-mode public controls must be finite in 0..150".into());
            }
        }
        Ok(())
    }
    pub fn validate_storage(&self)->Result<(),String> {
        if [self.pitch,self.timbre,self.pronunciation].into_iter().flatten().any(|v|!v.is_finite() || !(-300.0..=300.0).contains(&v)) {
            return Err("Stored vocal modes must be finite in -300..300".into());
        }
        Ok(())
    }
}

fn optional_number<'de, D: Deserializer<'de>>(deserializer: D) -> Result<Option<f64>, D::Error> {
    f64::deserialize(deserializer).map(Some)
}
