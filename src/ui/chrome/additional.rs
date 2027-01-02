use super::{App, Column, edit};
use crate::ui;
use eframe::egui::Context;

pub(super) fn dispatch(app: &mut App, ctx: &Context) -> bool {
    if app.editor.is_editing() {
        return false;
    }
    let Some(id) = app.preferences.shortcuts.consume_action(ctx, ACTIONS) else {
        return false;
    };
    match id {
        "previous-note" | "next-note" => {
            let direction = if id == "next-note" { 1 } else { -1 };
            if let Some(next) = ui::instruments::neighbor_note(app, direction) {
                ui::lanes::parameter_deactivate(app);
                app.editor.selected = [next].into_iter().collect();
                app.editor.group_focus = false;
                app.editor.track_focus = false;
            }
        }
        "select-resource" => {
            if !app.editor.current_track().is_instrumental() {
                app.view.open(Column::Voice);
                app.resource_picker_requested = true;
            }
        }
        "import-tracks" => app.begin_midi_import(crate::app::MidiImportMode::Tracks, ctx),
        "recovery" => app.open_recovery_folder(),
        "split-unison" => {
            if super::can_split_unison(app) {
                ui::unison_split::open(app);
            }
        }
        "extract-notes" => {
            if let Some(track) = app.target_audio_track() {
                app.open_extract_notes(track, ctx);
            }
        }
        "analyze-tempo" => {
            if !app.editor.is_editing()
                && let Some(track) = app.target_audio_track()
            {
                app.detect_track_tempo(track, ctx);
            }
        }
        "background-notes" => {
            app.preferences.show_other_tracks = !app.preferences.show_other_tracks
        }
        "deselect" => edit::clear(app),
        "reset-pitch" => {
            if edit::vocal_notes_selected(app) {
                app.editor.reset_pitch();
            }
        }
        "reset-phones" => {
            if edit::vocal_notes_selected(app) {
                app.editor.reset_phonemes();
            }
        }
        "reset-timing" => {
            if edit::vocal_notes_selected(app) {
                app.editor.reset_timing_and_phonemes();
            }
        }
        "reset-tuning" => {
            if edit::notes_selected(app) {
                app.editor.reset_detuned_notes();
            }
        }
        "merge-groups" => {
            if app.editor.can_merge_groups() {
                app.editor.merge_selected_groups();
            }
        }
        "unlink-group" => {
            if edit::can_unlink_groups(app) {
                edit::unlink_groups(app);
            }
        }
        "quantize" => {
            if edit::notes_selected(app) {
                ui::modify_dialogs::open_smart_quantize(app);
            }
        }
        "remove-gaps" => {
            if edit::notes_selected(app) {
                ui::modify_dialogs::open_remove_silences(app);
            }
        }
        "ornament" => {
            if edit::vocal_notes_selected(app) {
                ui::modify_dialogs::open_ornament(app);
            }
        }
        "trace-pitch" => {
            if ui::modify_dialogs::can_trace_pitch(app) {
                ui::modify_dialogs::open_trace_pitch(app);
            }
        }
        "import-audio" => {
            app.import_audio(None, ctx);
        }
        "export-midi" => {
            app.export_midi();
        }
        "export-ust" => {
            if app.can_export_current_group_ust() {
                app.export_current_group_ust();
            }
        }
        "export-audio" => {
            app.open_render_panel();
        }
        "add-voice" => {
            app.editor.add_track();
        }
        "add-instrument" => {
            app.editor.add_instrument_track();
        }
        "add-audio" => {
            app.import_audio(None, ctx);
        }
        "add-group" => {
            if !app.editor.current_track().is_instrumental() {
                app.editor.add_group();
            }
        }
        "loop-notes" => {
            if app.editor.selected_notes_span().is_some() {
                app.stop_midi_recording(true);
                if app.editor.loop_over_selected_notes().is_some() {
                    app.preferences.looping = true;
                }
            }
        }
        "seek-start" => {
            app.editor.transport.position = 0;
        }
        "go-to-bar" => {
            ui::transport::seek_measure::open(app);
        }
        "settings" => {
            app.settings = true;
        }
        "resources" => {
            if app.editor.current_track().is_instrument() {
                app.instrument_manager = true;
            } else {
                app.voice_manager = true;
            }
        }
        "previous-track" => {
            app.editor.go_to_adjacent_track(-1);
        }
        "next-track" => {
            app.editor.go_to_adjacent_track(1);
        }
        "previous-group" => {
            app.editor.go_to_adjacent_group(-1);
        }
        "next-group" => {
            app.editor.go_to_adjacent_group(1);
        }
        "voice-panel" => {
            app.view.toggle(Column::Voice);
        }
        "dictionary-panel" => {
            app.view.toggle(Column::Dictionary);
        }
        "effects-panel" => {
            app.view.toggle(Column::Effects);
        }
        "render-panel" => {
            app.view.toggle(Column::Render);
        }
        "script-panel" => {
            app.view.toggle(Column::Script);
        }
        "pitch-curve" => {
            app.show_pitch = !app.show_pitch;
        }
        "takes" => {
            app.show_retakes = !app.show_retakes;
        }
        "scale" => {
            app.view.scale.enabled = !app.view.scale.enabled;
        }
        "waveform" => {
            app.show_waveform = !app.show_waveform;
        }
        "toggle-snap" => {
            app.view.snap = !app.view.snap;
        }
        "tempo-tracks" => {
            app.show_time_tracks = !app.show_time_tracks;
        }
        "collapse-tracks" => {
            app.view.arrangement_collapsed = !app.view.arrangement_collapsed;
        }
        "tracks-first" => {
            app.view.arrangement_first = !app.view.arrangement_first;
        }
        "sync-parameters" => {
            app.preferences.sync_note_parameters = !app.preferences.sync_note_parameters;
        }
        _ => return false,
    }
    true
}

const ACTIONS: &[&str] = &[
    "previous-note",
    "next-note",
    "select-resource",
    "import-tracks",
    "recovery",
    "split-unison",
    "extract-notes",
    "analyze-tempo",
    "background-notes",
    "deselect",
    "reset-pitch",
    "reset-phones",
    "reset-timing",
    "reset-tuning",
    "merge-groups",
    "unlink-group",
    "quantize",
    "remove-gaps",
    "ornament",
    "trace-pitch",
    "import-audio",
    "export-midi",
    "export-ust",
    "export-audio",
    "add-voice",
    "add-instrument",
    "add-audio",
    "add-group",
    "loop-notes",
    "seek-start",
    "go-to-bar",
    "settings",
    "resources",
    "previous-track",
    "next-track",
    "previous-group",
    "next-group",
    "voice-panel",
    "dictionary-panel",
    "effects-panel",
    "render-panel",
    "script-panel",
    "pitch-curve",
    "takes",
    "scale",
    "waveform",
    "toggle-snap",
    "tempo-tracks",
    "collapse-tracks",
    "tracks-first",
    "sync-parameters",
];
