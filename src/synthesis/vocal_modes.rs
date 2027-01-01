use std::collections::BTreeMap;
use crate::model::PublicModeMap;
use super::{plan::OwnerInput, voice::{PreparedVoice, PreparedTree, Result, VoiceError, VoiceFamily}};

#[derive(Clone, Copy, Debug, PartialEq)]
struct ModeWeight { pitch: f32, primary_ppg: f32, secondary_timbre: f32 }

#[derive(Clone, Debug, PartialEq)]
pub struct VocalModeCoefficients {
    values: BTreeMap<String, ModeWeight>,
    overrides: BTreeMap<String, super::voice::r3_config::Mode>,
    automation: Option<crate::synthesis::score::PreparedAutomation>,
    origin_seconds: f64,
    normalization:Vec<(String,f32)>,
    experimental_range:Option<(f32,f32)>,
    sv1_style_shaping: bool,
}

pub fn validate_public(controls: &PublicModeMap) -> Result<()> {
    for control in controls.values() {
        control.validate().map_err(VoiceError::new)?;
    }
    Ok(())
}

pub(crate) fn validate_range(controls: &PublicModeMap, range: Option<(f32, f32)>) -> Result<()> {
    let Some((minimum, maximum)) = range else {
        return validate_public(controls);
    };
    if !minimum.is_finite() || !maximum.is_finite()
        || minimum < -3.0 || maximum > 3.0 || minimum > 0.0 || maximum < 1.5
    {
        return Err(VoiceError::new("Invalid experimental style range"));
    }
    let minimum = f64::from(minimum) * 100.0;
    let maximum = f64::from(maximum) * 100.0;
    for control in controls.values() {
        for value in [control.pitch, control.timbre, control.pronunciation].into_iter().flatten() {
            if !value.is_finite() || !(minimum..=maximum).contains(&value) {
                return Err(VoiceError::new("Experimental style value is outside the selected range"));
            }
        }
    }
    Ok(())
}

pub fn resolve_for_voice(voice: &PreparedVoice, controls: Option<&PublicModeMap>)
    -> Result<Option<VocalModeCoefficients>>
{
    resolve_for_voice_with_range(voice,controls,None)
}

fn resolve_for_voice_with_range(voice:&PreparedVoice,controls:Option<&PublicModeMap>,range:Option<(f32,f32)>)
    ->Result<Option<VocalModeCoefficients>> {
    let Some(controls) = controls.filter(|modes| !modes.is_empty()) else { return Ok(None); };
    if !voice.speakers.is_empty() {
        return Err(VoiceError::new("Choir coefficients must be resolved separately for each selected member"));
    }
    let Some(catalogue) = voice.vocal_modes.as_deref() else { return Ok(None); };
    if !catalogue.iter().any(|name| controls.contains_key(name)) { return Ok(None); }
    if let Some(id)=voice.speaker
        && !voice.member_vocal_modes.iter().any(|m|m.speaker_id==id && Some(m.public_names.as_slice())==voice.vocal_modes.as_deref())
    {
        return Err(VoiceError::new("Selected choir member has no matching vocal-mode catalogue"));
    }
    let mut coefficients = resolve_registered_with_range(controls, catalogue, range)?;
    if voice.family == VoiceFamily::Sv2 {
        coefficients.overrides = voice.model("f0")?.r3.modes.clone();
    }
    Ok(Some(coefficients))
}

pub fn validate_for_voice(voice:&PreparedVoice,controls:Option<&PublicModeMap>) -> Result<()> {
    if voice.speakers.is_empty() {resolve_for_voice(voice,controls)?;}
    else {for speaker in &voice.speakers {resolve_for_voice(&voice.member(speaker)?,controls)?;}}
    Ok(())
}

fn resolve_registered_with_range(controls:&PublicModeMap,catalogue:&[String],range:Option<(f32,f32)>)->Result<VocalModeCoefficients> {
    validate_range(controls, range)?;
    let mut values = BTreeMap::new();
    for (name, control) in controls {
        if !catalogue.contains(name) {
            continue;
        }
        if let Some((low, high)) = range {
            if [control.pitch, control.timbre, control.pronunciation].into_iter().flatten().any(|v|
                !v.is_finite() || v < f64::from(low) * 100.0 || v > f64::from(high) * 100.0) {
                return Err(VoiceError::new("Experimental style value is outside the selected range"));
            }
        } else {
            control.validate().map_err(VoiceError::new)?;
        }
        let percent = |value: Option<f64>| (value.unwrap_or(0.0) as f32) / 100.0_f32;
        values.insert(name.clone(), ModeWeight {
            pitch: percent(control.pitch),
            primary_ppg: percent(control.pronunciation),
            secondary_timbre: percent(control.timbre),
        });
    }
    Ok(VocalModeCoefficients { overrides: BTreeMap::new(), values, automation:None, origin_seconds:0.0,normalization:Vec::new(),experimental_range:range,sv1_style_shaping:false })
}

pub fn for_phrase(voice:&PreparedVoice, phrase:&crate::synthesis::score::PreparedPhrase)
    ->Result<Option<VocalModeCoefficients>>
{
    let mut controls=phrase.vocal_modes.clone().unwrap_or_default();
    let mut has_curves=false;
    if let Some(curves)=&phrase.automation {
        for name in curves.mode_names() {
            if voice.vocal_modes.as_deref().is_some_and(|names|names.iter().any(|n|n==name)) {
                controls.entry(name.into()).or_default();has_curves=true;
            }
        }
    }
    let mut coefficients=resolve_for_voice_with_range(voice,Some(&controls),phrase.experimental_style_range)?;
    if has_curves && let Some(coefficients)=&mut coefficients {
        coefficients.automation=phrase.automation.clone();
        coefficients.origin_seconds=phrase.start_seconds;
    }
    if let Some(coefficients)=&mut coefficients {
        coefficients.sv1_style_shaping = voice.family == VoiceFamily::Sv1;
        let tree=voice.model("timbre")?;
        let node=*tree.node(tree.root_index())?.children.get(1).ok_or_else(|| VoiceError::new("Missing vocal-mode module"))?;
        let node=crate::synthesis::voice::speakers::style(tree,node,voice.speaker)?;
        let module=tree.node(node)?;
        let normalizer=*module.children.get(1).ok_or_else(||VoiceError::new("Missing mode normalization coefficients"))?;
        let values=tree.tensor(normalizer)?.vector().ok_or_else(||VoiceError::new("Mode normalization is not a vector"))?;
        let names=ordered_style_names(tree,node,values.len())?;
        if values.iter().any(|v|!v.is_finite()) {return Err(VoiceError::new("Nonfinite mode normalization coefficient"));}
        coefficients.normalization=names.into_iter().zip(values.iter().copied()).collect();
    }
    Ok(coefficients)
}

impl VocalModeCoefficients {
    pub fn normalization_at(&self,frame:usize)->f32 {
        let mut weights:Vec<f32>=self.normalization.iter()
            .map(|(name,_)|self.weight(name,Some(frame),"timbre"))
            .collect();
        if self.sv1_style_shaping {
            shape_sv1_weights(&mut weights);
        }
        let mut logarithm=0.0_f32;
        for (value,(_,coefficient)) in weights.into_iter().zip(&self.normalization) {
            logarithm+=value*coefficient;
        }
        for mode in self.overrides.values() {
            if mode.gain != 0.0 {
                let base = self.values.get(&mode.name).map_or(0.0, |v| v.secondary_timbre);
                let amount = self.at(&mode.name, base, frame, "timbre");
                logarithm -= amount * mode.gain * (std::f32::consts::LN_10 / 20.0);
            }
        }
        logarithm.exp().max(0.000_01)
    }
    pub fn animated(&self)->bool {self.automation.is_some()}
    fn at(&self,name:&str,base:f32,frame:usize,component:&str)->f32 {
        if !self.values.contains_key(name) { return base; }
        match &self.automation {
            None=>base,
            Some(curves)=>{
                let seconds=self.origin_seconds+frame as f64*crate::synthesis::score::FRAME_SECONDS;
                let mut value=base+curves.value(&format!("vocalMode_{name}"),seconds,0.0)/100.0;
                if self.experimental_range.is_some() {
                    let extra=curves.value(&format!("vocalModeComponent_{component}:{name}"),seconds,0.0)/100.0;
                    if extra!=0.0 {value+=extra;}
                }
                let (minimum,maximum)=self.experimental_range.unwrap_or((0.0,1.5));
                value.clamp(minimum,maximum)
            },
        }
    }
    fn weight(&self, original: &str, frame: Option<usize>, component: &str) -> f32 {
        let mode = self.overrides.get(original);
        let name = mode.map_or(original, |m| m.name.as_str());
        let Some(value) = self.values.get(name) else { return 0.0 };
        let (base, scale) = match component {
            "pitch" => (value.pitch, mode.map_or(1.0, |m| m.scale_f0)),
            "pronunciation" => (value.primary_ppg, mode.map_or(1.0, |m| m.scale_ppg)),
            _ => (value.secondary_timbre, mode.map_or(1.0, |m| m.scale_tim)),
        };
        frame.map_or(base, |index| self.at(name, base, index, component)) * scale
    }

    fn collect_weights(&self, names: &[String], frame: Option<usize>, component: &str) -> Vec<f32> {
        let mut out: Vec<_> = names.iter().map(|name| self.weight(name, frame, component)).collect();
        if self.sv1_style_shaping {
            shape_sv1_weights(&mut out);
        }
        out
    }

    pub fn pitch_weights_at(&self, names: &[String], frame: usize) -> Vec<f32> {
        self.collect_weights(names, Some(frame), "pitch")
    }
    pub fn weights_at(&self, names: &[String], primary: bool, frame: usize) -> Vec<f32> {
        self.collect_weights(names, Some(frame), if primary { "pronunciation" } else { "timbre" })
    }
    pub fn pitch_weights(&self, names: &[String]) -> Vec<f32> {
        self.collect_weights(names, None, "pitch")
    }
    pub fn weights(&self, names: &[String], primary: bool) -> Vec<f32> {
        self.collect_weights(names, None, if primary { "pronunciation" } else { "timbre" })
    }
}

pub(crate) fn shape_sv1_weights(weights: &mut [f32]) -> f32 {
    let mut sum = 0.0_f32;
    for value in weights.iter_mut() {
        let mut shaped = value.max(0.0);
        if shaped > 1.45 {
            shaped = ((shaped - 1.45) * 5.0).tanh() * 0.2 + 1.45;
        }
        *value = shaped;
        sum += shaped.min(1.0);
    }
    if sum > 1.0 {
        let scale = 1.0 / sum;
        for value in weights.iter_mut() {
            *value *= scale;
        }
        scale
    } else {
        1.0
    }
}

pub fn from_owner(input: &OwnerInput, family: VoiceFamily) -> Result<Option<PublicModeMap>> {
    if !input.voice.track_default_is_self
        && input.voice.instance_options.get("voice").and_then(|voice| voice.get("vocalModeInherited"))
            .and_then(serde_json::Value::as_bool).unwrap_or(family == VoiceFamily::Sv1)
    {
        return from_voice_options(
            &input.voice.track_default_options,
            family,
            input.experiments.settings.style_coefficient_range(),
        );
    }
    from_voice_options(
        &input.voice.instance_options,
        family,
        input.experiments.settings.style_coefficient_range(),
    )
}

fn from_voice_options(
    instance: &crate::model::Extra,
    family: VoiceFamily,
    range: Option<(f32, f32)>,
) -> Result<Option<PublicModeMap>> {
    if family.is_standard() {
        return Ok(None);
    }
    let (low, high) = range.unwrap_or((0.0, 1.5));
    Ok(instance.get("voice").and_then(|voice| voice.get("vocalModeParams"))
        .map(|value| crate::model::project_vocal_modes(value, f64::from(low) * 100.0, f64::from(high) * 100.0)))
}

pub fn ordered_style_names(tree: &PreparedTree, node: usize, expected: usize) -> Result<Vec<String>> {
    let bytes = tree.payload(node)?;
    let mut offset = 0usize;
    let u32_at = |offset: &mut usize| -> Result<u32> {
        let end = offset.checked_add(4).filter(|end| *end <= bytes.len())
            .ok_or_else(|| VoiceError::new("Truncated acoustic mode name metadata"))?;
        let value = u32::from_le_bytes(bytes[*offset..end].try_into().expect("bounded"));
        *offset = end; Ok(value)
    };
    let count = u32_at(&mut offset)? as usize;
    if count != expected || count > bytes.len() / 4 {
        return Err(VoiceError::new("Acoustic mode names differ from the named basis rows"));
    }
    let mut names = Vec::with_capacity(count);
    for _ in 0..count {
        let length = u32_at(&mut offset)? as usize;
        let end = offset.checked_add(length).filter(|end| *end <= bytes.len())
            .ok_or_else(|| VoiceError::new("Truncated acoustic mode name"))?;
        let name = std::str::from_utf8(&bytes[offset..end])
            .map_err(|_| VoiceError::new("Invalid acoustic mode name"))?.to_owned();
        if names.contains(&name) { return Err(VoiceError::new("Duplicate acoustic mode name")); }
        names.push(name); offset = end;
    }
    if offset != bytes.len() { return Err(VoiceError::new("Trailing acoustic mode name metadata")); }
    Ok(names)
}
