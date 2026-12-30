use super::{Editor, LoopRegion};
use crate::model::{EntityId, GroupRef, QUARTER};

impl Editor {
    /// Returns whether the currently selected track is muted.
    pub fn current_track_muted(&self) -> bool {
        self.current_track()
            .mixer
            .get("mute")
            .and_then(serde_json::Value::as_bool)
            .unwrap_or(false)
    }

    /// Returns whether the currently selected track is soloed.
    pub fn current_track_soloed(&self) -> bool {
        self.current_track()
            .mixer
            .get("solo")
            .and_then(serde_json::Value::as_bool)
            .unwrap_or(false)
    }

    /// Toggles mute on the current track with undo history.
    pub fn toggle_current_track_mute(&mut self) {
        let next = !self.current_track_muted();
        self.set_current_track_mixer_flag("mute", next);
    }

    /// Toggles solo on the current track with undo history.
    pub fn toggle_current_track_solo(&mut self) {
        let next = !self.current_track_soloed();
        self.set_current_track_mixer_flag("solo", next);
    }

    fn set_current_track_mixer_flag(&mut self, field: &str, value: bool) {
        let id = self.track;
        self.begin("Track Mix");
        self.update_track_mixer(id, field, value.into());
        self.finish();
    }

    /// Resets gain and pan on the current track back to 0.0.
    pub fn reset_current_track_mixer(&mut self) {
        let track = self.current_track();
        let gain = track
            .mixer
            .get("gainDecibel")
            .and_then(serde_json::Value::as_f64)
            .unwrap_or(0.0);
        let pan = track
            .mixer
            .get("pan")
            .and_then(serde_json::Value::as_f64)
            .unwrap_or(0.0);
        let targets = self.track_edit_targets(self.track);
        if gain == 0.0 && pan == 0.0 && !self.project.tracks.iter().any(|track| targets.contains(&track.id)
            && ["gainDecibel", "pan"].iter().any(|field| track.mixer.get(*field).and_then(serde_json::Value::as_f64).unwrap_or(0.0) != 0.0)) {
            return;
        }
        let id = self.track;
        self.begin("Reset Track Mixer");
        self.update_track_mixer(id, "gainDecibel", serde_json::json!(0.0));
        self.update_track_mixer(id, "pan", serde_json::json!(0.0));
        self.finish();
    }

    /// Returns the adjacent track ID in project order without wrapping.
    pub fn adjacent_track(&self, delta: isize) -> Option<EntityId> {
        let index = self.project.tracks.iter().position(|t| t.id == self.track)?;
        let next = index.checked_add_signed(delta)?;
        self.project.tracks.get(next).map(|t| t.id)
    }

    /// Switches to `id` and activates its first visible group reference when available.
    pub fn go_to_track(&mut self, id: EntityId) {
        self.select_track(id);
        let first_ref = (!self.current_track().is_instrumental())
            .then(|| self.current_track().visible_references().next().map(|r| r.id))
            .flatten();
        if let Some(ref_id) = first_ref {
            self.select_reference(id, ref_id);
        }
    }

    /// Moves selection to the adjacent track (`-1` previous, `1` next).
    pub fn go_to_adjacent_track(&mut self, delta: isize) -> bool {
        let Some(id) = self.adjacent_track(delta) else {
            return false;
        };
        self.go_to_track(id);
        true
    }

    /// Returns the adjacent visible group reference ID on the current track without wrapping.
    pub fn adjacent_group(&self, delta: isize) -> Option<EntityId> {
        let track = self.current_track();
        if track.is_instrumental() {
            return None;
        }
        let refs: Vec<EntityId> = track.visible_references().map(|r| r.id).collect();
        if refs.is_empty() {
            return None;
        }
        match self.reference.and_then(|id| refs.iter().position(|r| *r == id)) {
            Some(index) => index
                .checked_add_signed(delta)
                .and_then(|next| refs.get(next).copied()),
            None if delta > 0 => refs.first().copied(),
            None if delta < 0 => refs.last().copied(),
            None => None,
        }
    }

    /// Moves active group selection on the current track (`-1` previous, `1` next).
    pub fn go_to_adjacent_group(&mut self, delta: isize) -> bool {
        let Some(id) = self.adjacent_group(delta) else {
            return false;
        };
        self.select_reference(self.track, id);
        true
    }

    /// Returns the active (or first non-empty) group reference if it has notes to export as UST.
    pub fn exportable_group_ref(&self) -> Option<&GroupRef> {
        let track = self.current_track();
        if track.is_instrumental() {
            return None;
        }
        let reference = self
            .active_ref()
            .or_else(|| track.visible_references().next())?;
        let group = self.project.group(&reference.group_id)?;
        group
            .notes
            .iter()
            .any(|note| reference.note_range(note).is_some())
            .then_some(reference)
    }

    /// Returns the global `(start, end)` tick span of selected notes in the active group.
    pub fn selected_notes_span(&self) -> Option<(i64, i64)> {
        if self.selected.is_empty() {
            return None;
        }
        let reference = self.active_ref()?;
        let group = self.project.group(&reference.group_id)?;
        let mut span: Option<(i64, i64)> = None;
        for note in &group.notes {
            if !self.selected.contains(&note.id) {
                continue;
            }
            let Some((start, end)) = reference.note_range(note) else {
                continue;
            };
            span = Some(match span {
                Some((s, e)) => (s.min(start), e.max(end)),
                None => (start, end),
            });
        }
        span
    }

    /// Click a note in the active group. Shift expands the selected time span,
    /// while Ctrl toggles just the clicked note.
    pub fn click_note(&mut self, id: EntityId, ctrl: bool, shift: bool) {
        let Some(reference) = self.active_ref() else { return; };
        let Some((clicked_start, clicked_end)) = self.notes().iter()
            .find(|note| note.id == id)
            .and_then(|note| reference.note_range(note))
        else { return; };
        if shift && !ctrl {
            if self.selected.contains(&id) {
                return;
            }
            let Some((start, end)) = self.selected_notes_span() else {
                self.selected.insert(id);
                return;
            };
            let start = start.min(clicked_start);
            let end = end.max(clicked_end);
            let notes: Vec<_> = self.notes().iter()
                .filter_map(|note| {
                    let (left, right) = reference.note_range(note)?;
                    (left < end && start < right).then_some(note.id)
                })
                .collect();
            self.selected.extend(notes);
        } else if ctrl && !shift {
            if !self.selected.remove(&id) {
                self.selected.insert(id);
            }
        } else {
            self.selected.clear();
            self.selected.insert(id);
        }
    }

    /// Sets the loop region around the selected notes, enables looping, and starts playback.
    pub fn loop_over_selected_notes(&mut self) -> Option<(i64, i64)> {
        let (start, end) = self.selected_notes_span()?;
        let end = end.max(start.saturating_add(QUARTER));
        let region = LoopRegion::from_saved(start, end)?;
        self.transport.loop_region = region;
        self.transport.looping = true;
        self.transport.position = start;
        self.transport.play();
        Some((start, end))
    }

    /// Moves the playhead forward (`+1`) or backward (`-1`) by measure boundary.
    pub fn move_playhead_measure(&mut self, direction: isize) -> i64 {
        let (bar_index, bar_start) = self.project.time.bar_at(self.transport.position);
        let next = if direction >= 0 {
            self.project.time.bar_position(bar_index.saturating_add(1))
        } else if self.transport.position > bar_start {
            bar_start
        } else {
            self.project.time.bar_position((bar_index - 1).max(0))
        };
        self.transport.position = next.max(0);
        self.transport.position
    }

    /// Moves the playhead to the start of the 1-based measure `measure`.
    pub fn seek_to_measure(&mut self, measure: i32) -> i64 {
        let index = measure.saturating_sub(1).max(0);
        let pos = self.project.time.bar_position(index).max(0);
        self.transport.position = pos;
        pos
    }
}
