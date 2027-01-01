use super::*;
use crate::{
    editor::{VocalModeEditCapability, write_voice_parameter},
    synthesis::parameters::VOICE_CONTROLS,
};

impl State {
    pub(super) fn panel_parameters(&self, t: usize, g: usize) -> Result<Value> {
        Ok(self
            .voices
            .panel_parameters(self.track(t)?, self.reference(t, g)?))
    }

    pub(super) fn panel_modes(&self, t: usize, g: usize) -> Result<Value> {
        Ok(self
            .voices
            .panel_modes(self.track(t)?, self.reference(t, g)?))
    }

    fn commit_panel(&mut self, t: usize, g: usize, working: GroupRef) -> Result<()> {
        let original = self.reference(t, g)?;
        if original.extra == working.extra {
            return Ok(());
        }
        self.edit(t, g)?;
        self.panel_tracks.insert(t);
        let track = &mut self.project.tracks[t - 1];
        let target = if g == 1 {
            &mut track.main_ref
        } else {
            &mut track.groups[g - 2]
        };
        target.extra = working.extra;
        Ok(())
    }

    pub(super) fn set_panel_parameters(&mut self, t: usize, g: usize, patch: Extra) -> Result<()> {
        check(!patch.is_empty(), "Empty voice parameter patch")?;
        let singer = self.singer(t, g)?;
        let mut working = self.reference(t, g)?.clone();
        for (key, value) in patch {
            let mut spec = VOICE_CONTROLS
                .into_iter()
                .find(|s| s.key == key)
                .ok_or_else(|| format!("Unknown voice parameter {key}"))?;
            if value.is_null() {
                if let Some(voice) = working.extra.get_mut("voice") {
                    voice
                        .as_object_mut()
                        .ok_or("Invalid voice object")?
                        .remove(&key);
                }
                continue;
            }
            spec.limit = singer
                .panel_limit(spec, self.voices.settings)
                .ok_or_else(|| format!("{key} is unavailable for this voice"))?;
            let limit = f64::from(spec.limit);
            check(
                number(&value, -limit, limit),
                "Voice parameter outside the supported range",
            )?;
            write_voice_parameter(&mut working.extra, spec, value.as_f64().unwrap() as f32)?;
        }
        self.commit_panel(t, g, working)
    }

    pub(super) fn set_panel_modes(
        &mut self,
        t: usize,
        g: usize,
        patch: Option<PublicModeMap>,
    ) -> Result<()> {
        use PublicModeComponent::*;
        let mut working = self.reference(t, g)?.clone();
        if let Some(patch) = patch {
            check(
                (1..=128).contains(&patch.len()),
                "Expected 1 to 128 vocal modes",
            )?;
            for name in patch.keys() {
                text(name, 128)?;
                self.check_mode_write(t, g, name)?;
            }
            let singer = self.singer(t, g)?;
            let capability = VocalModeEditCapability::from_catalogue(
                singer.family,
                &singer.vocal_modes,
                self.voices.settings,
            )?;
            let main = &self.track(t)?.main_ref;
            for (name, control) in patch {
                let changes: Vec<_> = [Pitch, Timbre, Pronunciation]
                    .into_iter()
                    .filter_map(|c| control.component(c).map(|value| (c, value)))
                    .collect();
                check(!changes.is_empty(), "Empty mode component patch")?;
                capability.patch(&mut working, main, &name, &changes)?;
            }
        } else {
            check(g != 1, "The track default cannot inherit its own modes")?;
            let voice = working
                .extra
                .entry("voice".into())
                .or_insert_with(|| json!({}));
            voice
                .as_object_mut()
                .ok_or("Invalid voice object")?
                .insert("vocalModeInherited".into(), Value::Bool(true));
        }
        self.commit_panel(t, g, working)
    }
}
