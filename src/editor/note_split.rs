use super::Editor;
use crate::model::{EntityId, GroupRef, Note};
use std::collections::BTreeSet;

impl Editor {
    fn split_position(&self, at: i64) -> Option<(&GroupRef, i64)> {
        let reference = self.active_ref()?;
        if at <= reference.blick_absolute_begin || at >= reference.visible_end() {
            return None;
        }
        Some((reference, at.checked_sub(reference.blick_offset)?))
    }

    fn split_target(&self, note: &Note, local: i64, clicked: Option<EntityId>) -> bool {
        clicked.map_or_else(|| self.selected.contains(&note.id), |id| note.id == id)
            && local
                .checked_sub(note.onset)
                .is_some_and(|left| left > 0 && left < note.duration)
    }

    pub fn can_split_notes_at(&self, at: i64, clicked: Option<EntityId>) -> bool {
        let Some((reference, local)) = self.split_position(at) else {
            return false;
        };
        self.project
            .group(&reference.group_id)
            .is_some_and(|group| {
                group
                    .notes
                    .iter()
                    .any(|note| self.split_target(note, local, clicked))
            })
    }

    pub fn split_notes_at(&mut self, at: i64, clicked: Option<EntityId>) {
        let Some((reference, local)) = self.split_position(at) else {
            return;
        };
        let group_id = reference.group_id.clone();
        let Some(group) = self.project.group(&group_id) else {
            return;
        };
        let ids: BTreeSet<_> = group
            .notes
            .iter()
            .filter(|note| self.split_target(note, local, clicked))
            .map(|note| note.id)
            .collect();
        if ids.is_empty() {
            return;
        }
        self.begin("Split Note");
        let group = self
            .project
            .group_mut(&group_id)
            .expect("active note group");
        let mut continuations = Vec::with_capacity(ids.len());
        for note in &mut group.notes {
            if ids.contains(&note.id) {
                let left_duration = local - note.onset;
                let mut right = Note::new(local, note.duration - left_duration, note.pitch);
                right.lyrics = "-".into();
                right.musical_type.clone_from(&note.musical_type);
                super::note_links::disconnect(note);
                for key in ["muted", "articulationsFixed"] {
                    if let Some(value) = note.attributes.get(key) {
                        right.attributes.insert(key.into(), value.clone());
                    }
                }
                note.duration = left_duration;
                continuations.push(right);
            }
        }
        self.selected = continuations.iter().map(|note| note.id).collect();
        group.notes.extend(continuations);
        group.notes.sort_by_key(|note| note.onset);
        self.finish();
    }

    fn join_rows(&self) -> Option<Vec<&Note>> {
        if self.is_editing() || self.group_focus || self.track_focus || self.selected.len() < 2 {
            return None;
        }
        let reference = self.active_ref()?;
        let mut notes: Vec<_> = self
            .group()?
            .notes
            .iter()
            .filter(|note| self.selected.contains(&note.id))
            .collect();
        if notes.len() != self.selected.len() {
            return None;
        }
        notes.sort_unstable_by_key(|note| note.onset);
        let first = *notes.first()?;
        let mut end = first.onset;
        for note in &notes {
            let start = note.onset.checked_add(reference.blick_offset)?;
            let release = start.checked_add(note.duration)?;
            if note.duration <= 0
                || note.onset != end
                || start < reference.blick_absolute_begin
                || release > reference.visible_end()
            {
                return None;
            }
            end = note.onset.checked_add(note.duration)?;
        }
        Some(notes)
    }

    pub fn can_join_notes(&self) -> bool {
        self.join_rows().is_some()
    }

    pub fn join_notes(&mut self) {
        if let Some(first) = self
            .notes()
            .iter()
            .filter(|n| self.selected.contains(&n.id))
            .min_by_key(|n| n.onset)
        {
            self.join_notes_on(first.id);
        }
    }

    pub fn join_notes_on(&mut self, target: EntityId) {
        let Some(notes) = self.join_rows() else {
            return;
        };
        let Some(&original) = notes.iter().find(|n| n.id == target) else {
            return;
        };
        let onset = notes[0].onset;
        let last = notes.last().unwrap();
        let Some(duration) = (last.onset + last.duration).checked_sub(onset) else {
            return;
        };
        let mut merged = original.clone();
        if !self.current_track().is_instrument() {
            let lyrics: String = notes
                .iter()
                .filter(|n| n.lyrics != "-")
                .map(|n| n.lyrics.as_str())
                .collect();
            let lyrics = if lyrics.is_empty() {
                "-".into()
            } else {
                lyrics
            };
            if merged.lyrics != lyrics {
                merged.lyrics = lyrics;
                merged.phonemes.clear();
                merged.attributes.remove("phonemes");
                merged.extra.remove("rynthvLegacyPhonemes");
                merged.extra.insert("accent".into(), "".into());
            }
        }
        merged.onset = onset;
        merged.duration = duration;
        self.begin("Join Notes");
        let mut selection = std::mem::replace(&mut self.selected, [target].into_iter().collect());
        selection.remove(&target);

        let notes = &mut self.group_mut().unwrap().notes;
        *notes.iter_mut().find(|n| n.id == target).unwrap() = merged;
        super::note_links::delete(notes, &selection);
        self.finish();
    }
}
