use super::{Runtime, VoiceState};
use crate::editor::Editor;
use std::{mem::swap, sync::Arc};

impl Runtime {
    /// Prepare a private, playback-free runtime. Stateful track processors
    /// need history, so keep the whole target track when they are enabled.
    pub(crate) fn audition_runtime(
        &self,
        project: &mut crate::model::Project,
        track_id: u64,
        dry: bool,
        seconds: std::ops::Range<f64>,
    ) -> Result<(Box<Self>, bool), super::RangeError> {
        use super::{RangeError, mixer};
        let any_solo = project
            .tracks
            .iter()
            .any(|t| t.mixer.get("solo").and_then(|v| v.as_bool()) == Some(true));
        project.tracks.retain(|t| t.id == track_id);
        let track = project.tracks.first_mut().ok_or(RangeError::Empty)?;
        if track.mixer.get("mute").and_then(|v| v.as_bool()) == Some(true)
            || (any_solo && track.mixer.get("solo").and_then(|v| v.as_bool()) != Some(true))
        {
            return Err(RangeError::Empty);
        }
        if dry {
            track.mixer.remove("fxParams");
            track.rocoflex = None;
        }
        let full =
            mixer::has_effects(&track.mixer) || track.rocoflex.as_ref().is_some_and(|r| r.enabled);
        let mut runtime = self.background_for();
        runtime.desired_seconds = seconds.start;
        if !full {
            runtime.planner.preview_window = Some(seconds);
        }
        Ok((runtime, full))
    }

    pub(crate) fn poll_audition(&mut self, project: &crate::model::Project, revision: u64) {
        debug_assert!(self.background);
        self.poll();
        if self.last_revision.is_none() {
            self.sync_mixer(project);
        }
        self.sync_project(project, revision);
    }
    pub(crate) fn background_for(&self) -> Box<Self> {
        let mut runtime = Box::new(Self::with_library(
            self.repaint.clone(),
            self.library.snapshot(),
            true,
        ));
        runtime.inherit(self);
        runtime
    }

    fn inherit(&mut self, source: &Self) {
        self.shared_voices.clear();
        for (key, slot) in &source.voices {
            if let VoiceState::Loaded(inventory) = &slot.state {
                self.shared_voices
                    .insert(key.clone(), Arc::downgrade(inventory));
            }
        }
        self.set_rocoflex_provider(source.background_provider());
        self.set_auto_pronunciation_adjustments(source.planner.auto_pronunciation_adjustments);
    }

    pub(crate) fn compatible_with(&self, source: &Self) -> bool {
        self.library.same_resources(&source.library)
    }

    pub(crate) fn poll_background(&mut self, source: &Self, editor: &Editor, requested: bool) {
        debug_assert!(self.background);
        self.inherit(source);
        self.poll();
        // Poll existing workers, but defer new speculative work while the
        // foreground project is playing, synthesizing or refreshing its library.
        if source.library.is_scanning() || source.library.scanning_dictionaries() {
            return;
        }
        if requested || (!source.desired_playing && !source.is_busy()) {
            self.sync_mixer(&editor.project);
            self.sync_project(&editor.project, editor.revision);
        }
    }

    /// Switch the synthesis state without transferring ownership of a device,
    /// library scan or MIDI connection to a parked document.
    pub(crate) fn switch_runtime(&mut self, other: &mut Self) {
        debug_assert!(!self.background && other.background);
        self.sync_transport(false, self.desired_seconds, false);
        self.playback.clear();
        self.set_loop_range(None);
        let metronome = self.metronome_enabled();
        swap(self, other);
        swap(&mut self.background, &mut other.background);
        swap(&mut self.playback, &mut other.playback);
        swap(&mut self.library, &mut other.library);
        swap(&mut self.context_import, &mut other.context_import);
        swap(&mut self.output, &mut other.output);
        self.inherit(other);
        self.set_metronome(metronome);
        self.last_revision = None;
        self.desired_playing = false;
        self.loop_range = None;
        self.demand_block = None;
    }
}
