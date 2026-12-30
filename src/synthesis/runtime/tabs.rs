use super::{Runtime, VoiceState};
use crate::editor::Editor;
use std::{mem::swap, sync::Arc};

impl Runtime {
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
