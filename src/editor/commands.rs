use super::Editor;
use crate::model::*;

impl Editor {

    pub fn add_note(&mut self, global: i64, duration: i64, pitch: i32) -> Option<EntityId> {
        let global = global.max(0);
        if !self.prepare_note_target(global) {
            return None;
        }
        let reference = self.active_ref()?;

        let mut note = Note::new(
            global - reference.blick_offset,
            duration.max(1),
            (pitch - reference.pitch_offset).clamp(0, 127),
        );
        if !self.current_track().is_instrument()
            && let Some(mode) = self.default_note_mode()
        {
            note.musical_type = mode.id().into();
            if self.group().and_then(|group| group.default_sv1_note_mode()) == Some(Sv1NoteMode::Manual) {
                Sv1NoteMode::Manual.apply(&mut note);
            }
        }
        let id = note.id;
        self.group_mut()?.notes.push(note);
        self.selected.clear();
        self.selected.insert(id);
        Some(id)
    }
    pub fn delete_selected(&mut self) {
        self.begin("Delete Note");
        let selected = self.selected.clone();
        if let Some(group) = self.group_mut() {
            super::note_links::delete(&mut group.notes, &selected);
        }
        self.selected.clear();
        self.finish();
    }
    pub fn transpose(&mut self, amount: i32) {
        self.begin("Transpose");
        let selected = self.selected.clone();
        if let Some(group) = self.group_mut() {
            for n in &mut group.notes {
                if selected.contains(&n.id) {
                    n.pitch = (n.pitch + amount).clamp(0, 127);
                }
            }
        }
        self.finish();
    }
    pub fn selected_notes_all_muted(&self) -> bool {
        let mut any = false;
        for note in self.notes().iter().filter(|n| self.selected.contains(&n.id)) {
            any = true;
            if !note.muted() {
                return false;
            }
        }
        any
    }
    pub fn mute_selected(&mut self) {
        self.begin("Mute Note");
        let selected = self.selected.clone();
        let mute = self
            .notes()
            .iter()
            .filter(|n| selected.contains(&n.id))
            .any(|n| !n.muted());
        if let Some(group) = self.group_mut() {
            for n in &mut group.notes {
                if selected.contains(&n.id) {
                    n.attributes.insert("muted".into(), mute.into());
                }
            }
        }
        self.finish();
    }
    pub fn add_track(&mut self) {
        self.begin("Create Track");
        let mut t = Track::new(self.project.tracks.len());
        t.name = format!("{} {}",crate::i18n::t("Unnamed Track"),self.project.tracks.iter().filter(|t|!t.is_instrument()&&!t.is_instrumental()).count()+1);
        t.disp_color = self.project.next_track_color();
        self.track = t.id;
        self.reference = None;
        self.project.tracks.push(t);
        self.selected.clear();
        self.selected_tracks=std::collections::BTreeSet::from([self.track]);
        self.track_anchor=self.track;
        self.track_focus=false;
        self.finish();
    }
    pub fn set_track_color(&mut self, id: EntityId, color: TrackColor) {
        let targets = self.track_edit_targets(id);
        if !self.project.tracks.iter().any(|track| targets.contains(&track.id) && track.disp_color != color) {
            return;
        }
        self.begin("Change Track Color");
        for track in &mut self.project.tracks {
            if targets.contains(&track.id) { track.disp_color = color; }
        }
        self.finish();
    }
    pub fn set_lyric(&mut self, id: EntityId, lyric: String) {
        self.begin("Insert Lyrics");
        if let Some(n) = self
            .group_mut()
            .and_then(|g| g.notes.iter_mut().find(|n| n.id == id))
            && n.lyrics!=lyric {
                n.lyrics = lyric;
                n.phonemes.clear();
                n.attributes.remove("phonemes");
            }
        self.finish();
    }
    pub fn set_phonemes(&mut self, id: EntityId, phonemes: String) {
        self.begin("Edit the phonemes");
        if let Some(note)=self.group_mut().and_then(|g|g.notes.iter_mut().find(|n|n.id==id))
            && (note.phonemes!=phonemes || note.has_legacy_phonemes()) {
                if note.has_legacy_phonemes() {
                    note.attributes.insert("phoneset".into(), "system".into());
                }
                note.phonemes=phonemes;
                note.extra.remove("rynthvLegacyPhonemes");
                note.attributes.remove("phonemes");
            }
        self.finish();
    }
}
