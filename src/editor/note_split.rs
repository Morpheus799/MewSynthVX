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
}
