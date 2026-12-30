//! Snapshot only published, audible sources. Never seek or touch the player.
use super::{RangeMix, Runtime, mixer};
use crate::model::Project;
use std::{collections::BTreeMap, ops::Range};

#[derive(Debug, PartialEq)]
pub(crate) enum RangeError {
    Pending,
    Failed,
    Empty,
}

impl Runtime {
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
                    if output.pending.as_ref().is_some_and(overlaps) {
                        return Err(Pending);
                    }
                }
                for r in t.visible_references().filter(|r| !r.mute) {
                    if self.instruments.errors.contains_key(&r.id) {
                        return Err(Failed);
                    }
                    if let Some(pending) = self.instruments.pending.get(&r.id) {
                        if overlaps(pending) {
                            return Err(Pending);
                        }
                    } else if self.instruments.reference_busy(r.id) {
                        return Err(Pending);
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
                        return Err(Pending);
                    }
                }
            } else if !dry {
                if self.morph_error(id).is_some() {
                    return Err(Failed);
                }
                if self.morph_pending(id)
                    && self.morph_pending_range(id).as_ref().is_none_or(overlaps)
                {
                    return Err(Pending);
                }
                if !self.effects.range_ready(id, &frames).map_err(|_| Failed)? {
                    return Err(Pending);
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
            if controls.reference_muted
                || !selected.contains_key(&controls.track_id)
                || !overlaps(&mixer::morph_range(request.coverage).map_err(|_| Failed)?)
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
            if !dry && (controls.rocoflex || mixer::has_effects(&controls.mixer)) {
                if !self.effects.contains(controls.track_id)
                    && !self.morph_enabled(controls.track_id)
                {
                    return Err(Pending);
                }
                continue;
            }
            let Some(&ready) = published.get(owner) else {
                if self.pending_voices.contains(&owner.reference())
                    || self.routes.contains_key(&owner.reference())
                    || self.library.is_scanning()
                {
                    return Err(Pending);
                }
                return Err(Failed);
            };
            if ready.coverage != request.coverage {
                return Err(Pending);
            }
            let mut source = ready.clone();
            source.controls = controls.clone();
            if dry {
                source.controls.mixer.remove("fxParams");
                source.controls.rocoflex = false;
            }
            owners.push(source);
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
