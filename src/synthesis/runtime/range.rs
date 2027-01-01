//! Snapshot only published, audible sources. Never seek or touch the player.
use super::{RangeMix, Runtime, mixer};
use crate::model::Project;
use std::{collections::BTreeMap, ops::Range};

#[derive(Debug, PartialEq)]
pub(crate) enum RangeError {
    Pending,
    Waiting(&'static str, Vec<Range<usize>>),
    Failed,
    Empty,
}

impl Runtime {
    /// Changes that can unblock a pending range. A timer covers sources that
    /// publish outside the voice worker, including third-party processors.
    pub(crate) fn range_generation(&self) -> (u64, u64, u64, bool, bool, bool, usize) {
        (
            self.request_serial,
            self.render_wake.audio,
            self.instrumentals.generation,
            self.library.is_scanning(),
            self.instruments.busy(),
            self.morphs.busy(),
            self.track_effect_progress()
                .map(|(_, frames, _)| frames)
                .sum(),
        )
    }
    pub(crate) fn schedule_range_check(&self, after: std::time::Duration) {
        self.repaint.request_repaint_after(after);
    }
    pub(crate) fn audio_range(
        &self,
        project: &Project,
        revision: u64,
        track: Option<u64>,
        dry: bool,
        frames: Range<usize>,
    ) -> Result<RangeMix, RangeError> {
        use RangeError::*;
        if self.last_revision != Some(revision) || self.last_time.as_ref() != Some(&project.time) {
            return Err(Pending);
        }
        if self.project_error.is_some() {
            return Err(Failed);
        }
        let overlaps = |other: &Range<usize>| other.start < frames.end && other.end > frames.start;
        let mut reason = "synthesis";
        let mut missing = Vec::new();
        let mut wait = |cause, window: &Range<usize>| {
            if missing.is_empty() {
                reason = cause;
            }
            let a = window.start.max(frames.start);
            let b = window.end.min(frames.end);
            if a < b {
                missing.push(a..b);
            }
        };
        let audible = |id| {
            track.is_none_or(|t| t == id)
                && (self.solo_tracks.is_empty() || self.solo_tracks.contains(&id))
        };
        let selected = project
            .tracks
            .iter()
            .filter(|t| {
                audible(t.id) && t.mixer.get("mute").and_then(|v| v.as_bool()) != Some(true)
            })
            .map(|t| (t.id, t))
            .collect::<BTreeMap<_, _>>();
        if selected.is_empty() {
            return Err(Empty);
        }
        for (&id, t) in &selected {
            if t.is_instrument() {
                if let Some(output) = self.instruments.mixer.tracks.get(&id) {
                    if output.error.is_some() {
                        return Err(Failed);
                    }
                    if let Some(range) = &output.pending
                        && overlaps(range)
                    {
                        wait("instrumentEffects", range);
                    }
                }
                for r in t.visible_references().filter(|r| !r.mute) {
                    if self.instruments.errors.contains_key(&r.id) {
                        return Err(Failed);
                    }
                    if let Some(pending) = self.instruments.pending.get(&r.id) {
                        if overlaps(pending) {
                            wait("instrument", pending);
                        }
                    } else if self.instruments.reference_busy(r.id) {
                        wait("instrument", &frames);
                    }
                }
            } else if let Some(clip) = t.audio_clip() {
                if let Some((start, end)) = t.audio_window()
                    && overlaps(
                        &((start * 48000.).round() as usize..(end * 48000.).ceil() as usize),
                    )
                {
                    if self.instrumentals.error(&clip.path).is_some() {
                        return Err(Failed);
                    }
                    if self.instrumentals.asset(&clip.path).is_none() {
                        wait(
                            "backingAudio",
                            &((start * 48000.).round() as usize..(end * 48000.).ceil() as usize),
                        );
                    }
                }
            } else if !dry {
                if self.morph_error(id).is_some() {
                    return Err(Failed);
                }
                if self.morph_pending(id)
                    && self.morph_pending_range(id).as_ref().is_none_or(overlaps)
                {
                    wait(
                        "morph",
                        self.morph_pending_range(id).as_ref().unwrap_or(&frames),
                    );
                }
                if let Some(window) = self
                    .effects
                    .pending_window(id, &frames)
                    .map_err(|_| Failed)?
                {
                    wait("effects", &window);
                }
            }
        }
        let plan = self.planner.plan();
        let published = self
            .export_owners
            .iter()
            .map(|o| (o.owner, o))
            .collect::<BTreeMap<_, _>>();
        let mut owners = Vec::new();
        for (owner, request) in &plan.requests {
            let controls = plan.output_controls.get(owner).ok_or(Failed)?;
            let covered = mixer::morph_range(request.coverage).map_err(|_| Failed)?;
            if controls.reference_muted
                || !selected.contains_key(&controls.track_id)
                || !overlaps(&covered)
            {
                continue;
            }
            if self
                .failures
                .iter()
                .any(|(id, _)| id == owner || *id == owner.reference())
            {
                return Err(Failed);
            }
            if let Some(v) = self
                .routes
                .get(&owner.reference())
                .and_then(|key| self.voices.get(key))
                && (!v.ready && v.error.is_some()
                    || matches!(v.state, super::VoiceState::Failed(_)))
            {
                return Err(Failed);
            }
            if !dry && (controls.rocoflex || mixer::has_effects(&controls.mixer)) {
                if !self.effects.contains(controls.track_id)
                    && !self.morph_enabled(controls.track_id)
                {
                    wait("effects", &covered);
                }
                continue;
            }
            let Some(&ready) = published.get(owner) else {
                if self.pending_voices.contains(&owner.reference())
                    || self.routes.contains_key(&owner.reference())
                    || self.library.is_scanning()
                {
                    wait(
                        if self.library.is_scanning() {
                            "library"
                        } else if self.pending_voices.contains(&owner.reference()) {
                            "voice"
                        } else {
                            "synthesis"
                        },
                        &covered,
                    );
                    continue;
                }
                return Err(Failed);
            };
            if ready.coverage != request.coverage {
                wait("publication", &covered);
                continue;
            }
            let mut source = ready.clone();
            source.controls = controls.clone();
            if dry {
                source.controls.mixer.remove("fxParams");
                source.controls.rocoflex = false;
            }
            owners.push(source);
        }
        if !missing.is_empty() {
            missing.sort_by_key(|r| r.start);
            let mut merged: Vec<Range<usize>> = Vec::new();
            for r in missing {
                if let Some(last) = merged.last_mut()
                    && r.start <= last.end
                {
                    last.end = last.end.max(r.end);
                } else {
                    merged.push(r);
                }
            }
            return Err(Waiting(reason, merged));
        }
        let mut layers = Vec::new();
        if !dry {
            if self.recording_error.is_some()
                && (track.is_none() || selected.values().any(|t| t.is_instrument()))
            {
                return Err(Failed);
            }
            layers.extend(
                self.recordings
                    .layers
                    .iter()
                    .filter(|l| selected.contains_key(&l.track_id))
                    .cloned(),
            );
            layers.extend(
                self.morph_layers()
                    .into_iter()
                    .filter(|l| selected.contains_key(&l.track_id)),
            );
            layers.extend(
                self.effects
                    .layers()
                    .filter(|l| selected.contains_key(&l.track_id)),
            );
        }
        let mix = mixer::prepare_mix(&owners, &self.solo_tracks, &layers, Some(frames))
            .map_err(|_| Failed)?;
        if mix.is_empty() {
            return Err(Empty);
        }
        Ok(mix)
    }
}
