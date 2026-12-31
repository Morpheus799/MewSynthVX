//! The foreground document occupies the existing UI fields. Inactive documents
//! own all persistent editing state and never share a selection or undo stack.
use super::{
    App, Editor, FileAction, ViewState, blank_project, language_detection, recovery::RecoveryState,
    ui,
};
use crate::{i18n::t, model::EntityId, synthesis::runtime::Runtime};
use eframe::egui::{Context, ViewportCommand};
use std::{
    collections::{HashMap, VecDeque},
    mem::swap,
    path::{Path, PathBuf},
    time::{Duration, Instant},
};
use uuid::Uuid;

pub(super) struct Document {
    pub editor: Editor,
    pub recovery: RecoveryState,
    pub runtime: Option<Box<Runtime>>,
    pub(super) view: ViewState,
    pub path: Option<PathBuf>,
    pub migration_source: Option<PathBuf>,
    language_detection: language_detection::State,
    pub(super) piano_tool: ui::piano::Tool,
    piano_anchor: ui::piano::AnchorSelection,
    parameters: ui::lanes::ParameterSelection,
    dynamics: ui::instruments::dynamics::Selection,
    phoneme_focus: Option<(EntityId, Option<EntityId>)>,
    pub(super) show_pitch: bool,
    pub(super) show_waveform: bool,
    pub(super) show_retakes: bool,
    pub(super) show_time_tracks: bool,
    pub(super) piano_collapsed: bool,
    status: String,
}
impl Document {
    fn new(app: &App, editor: Editor) -> Self {
        let mut view = app.view.clone();
        view.piano.start = 0.;
        view.arrangement.start = 0.;
        for lane in &mut view.lanes {
            lane.id = crate::model::new_id()
        }
        view.instrument_lanes.curve.id = crate::model::new_id();
        Self {
            editor,
            view,
            runtime: None,
            recovery: Default::default(),
            path: None,
            migration_source: None,
            language_detection: Default::default(),
            piano_tool: ui::piano::Tool::NoteSelect,
            piano_anchor: Default::default(),
            parameters: Default::default(),
            dynamics: Default::default(),
            phoneme_focus: None,
            show_pitch: app.show_pitch,
            show_waveform: app.show_waveform,
            show_retakes: app.show_retakes,
            show_time_tracks: app.show_time_tracks,
            piano_collapsed: app.piano_collapsed,
            status: String::new(),
        }
    }
    fn exchange(&mut self, app: &mut App) {
        swap(&mut self.editor, &mut app.editor);
        swap(&mut self.recovery, &mut app.recovery);
        swap(&mut self.view, &mut app.view);
        swap(&mut self.path, &mut app.path);
        swap(&mut self.migration_source, &mut app.migration_source);
        swap(&mut self.language_detection, &mut app.language_detection);
        swap(&mut self.piano_tool, &mut app.piano_tool);
        swap(&mut self.piano_anchor, &mut app.piano_anchor);
        swap(&mut self.parameters, &mut app.parameter_lane);
        swap(&mut self.dynamics, &mut app.dynamics_selection);
        swap(&mut self.phoneme_focus, &mut app.phoneme_focus);
        swap(&mut self.show_pitch, &mut app.show_pitch);
        swap(&mut self.show_waveform, &mut app.show_waveform);
        swap(&mut self.show_retakes, &mut app.show_retakes);
        swap(&mut self.show_time_tracks, &mut app.show_time_tracks);
        swap(&mut self.piano_collapsed, &mut app.piano_collapsed);
        swap(&mut self.status, &mut app.status);
    }
}
#[derive(Default)]
pub(super) struct Tabs {
    pub order: Vec<Uuid>,
    pub parked: HashMap<Uuid, Document>,
    pub initial: Option<Uuid>,
    next_untitled: usize,
    untitled: HashMap<Uuid, usize>,
    pub reveal: bool,
    pub scroll: f32,
    pub dragging: Option<Uuid>,
    pub incoming: VecDeque<PathBuf>,
    pub instance: Option<super::instance::Primary>,
    // Keep one warm standby, evict it when idle. All others use the disk cache.
    warm: Option<(Uuid, Instant)>,
    quit_checked: HashMap<Uuid, u64>,
}
impl Tabs {
    pub(super) fn number_blank(&mut self, id: Uuid) {
        self.next_untitled += 1;
        self.untitled.insert(id, self.next_untitled);
    }
}
pub(super) fn name(e: &Editor, path: Option<&Path>, tabs: &Tabs) -> String {
    path.and_then(Path::file_name)
        .map(|s| s.to_string_lossy().into_owned())
        .unwrap_or_else(|| {
            format!(
                "{} {}",
                t("untitled"),
                tabs.untitled.get(&e.project_id).copied().unwrap_or(1)
            )
        })
}
pub(super) fn same_path(a: &Path, b: &Path) -> bool {
    let a = a.canonicalize().unwrap_or_else(|_| a.to_owned());
    let b = b.canonicalize().unwrap_or_else(|_| b.to_owned());
    a == b
        || cfg!(windows)
            && a.to_string_lossy()
                .eq_ignore_ascii_case(&b.to_string_lossy())
}
impl App {
    pub(super) fn tab_name(&self, id: Uuid) -> String {
        if self.editor.project_id == id {
            name(
                &self.editor,
                self.path.as_deref().or(self.migration_source.as_deref()),
                &self.tabs,
            )
        } else if let Some(doc) = self.tabs.parked.get(&id) {
            name(
                &doc.editor,
                doc.path.as_deref().or(doc.migration_source.as_deref()),
                &self.tabs,
            )
        } else {
            String::new()
        }
    }
    pub(super) fn tab_for_path(&self, path: &Path) -> Option<Uuid> {
        if self.host.is_plugin() {
            return None;
        }
        if self
            .path
            .iter()
            .chain(&self.migration_source)
            .any(|p| same_path(p, path))
        {
            return Some(self.editor.project_id);
        }
        self.tabs.parked.iter().find_map(|(&id, d)| {
            d.path
                .iter()
                .chain(&d.migration_source)
                .any(|p| same_path(p, path))
                .then_some(id)
        })
    }
    pub(super) fn tabs_busy(&self) -> bool {
        self.pending.is_some()
            || self.recording.active()
            || self.recording.has_dialog()
            || self.gesture.is_some()
            || self.group_gesture.is_some()
            || self.audio_drag.is_some()
            || self.project_import.is_some()
            || self.midi_import.is_some()
            || self.audio_import.is_some()
            || self.tempo_detection.is_some()
            || self.extract_notes.is_some()
            || self.instrument_rewrite.is_some()
            || self.sv1_mode_switch.is_some()
            || self.version_prompt.is_some()
            || self.pending_open_dialog.is_some()
            || self.vocal_export.is_some()
            || self.synthesis.is_exporting()
            || self.scripts.has_dialog()
            || self.synthesis.context_import.dialog.is_some()
            || self.dropped_project.is_some()
    }
    fn settle_document(&mut self) {
        ui::piano::cancel_audition(self);
        ui::tempo_input::finish(self);
        ui::rename::commit(self);
        self.commit_lyric();
        self.editor.finish();
        self.editor.transport.playing = false;
        self.instrument_rewrite = None;
        self.piano_audition = Default::default();
        self.scripts.stop();
        self.rocoflex.clear();
        self.view_pan.cancel(&self.context);
        self.gesture = None;
        self.group_gesture = None;
        self.audio_drag = None;
        self.rename = None;
        self.time_edit = None;
        self.seek_measure = None;
        self.bpm_edit = None;
        self.fill_lyrics = None;
        self.modify_dialog = None;
        self.unison_split = None;
        self.instrument_mixer = false;
    }
    fn evict_standby(&mut self) {
        if let Some((id, _)) = self.tabs.warm.take()
            && let Some(d) = self.tabs.parked.get_mut(&id)
        {
            d.runtime = None;
        }
    }
    fn exchange_document(&mut self, mut next: Document, keep: bool) {
        self.settle_document();
        let outgoing = self.editor.project_id;
        let mut runtime = next
            .runtime
            .take()
            .filter(|r| r.compatible_with(&self.synthesis))
            .unwrap_or_else(|| self.synthesis.background_for());
        self.synthesis.switch_runtime(&mut runtime);
        next.exchange(self);
        if keep {
            self.evict_standby();
            next.runtime = Some(runtime);
            self.tabs.warm = Some((outgoing, Instant::now()));
            self.tabs.parked.insert(outgoing, next);
        } else {
            next.recovery.clear();
            if self
                .tabs
                .warm
                .is_some_and(|(id, _)| id == self.editor.project_id)
            {
                self.tabs.warm = None
            }
        }
        self.editor.transport.return_on_pause = self.preferences.return_on_pause;
        self.view.sync_timeline_bounds(&self.editor);
        let seconds = self
            .editor
            .project
            .time
            .seconds_at(self.editor.transport.position);
        self.synthesis.sync_transport(false, seconds, true);
        self.tabs.reveal = true;
        self.context.request_repaint();
    }
    pub(super) fn install_editor(&mut self, editor: Editor, blank: bool) {
        if self.host.is_plugin() {
            self.recovery.clear();
            self.synthesis.reset_project();
            self.language_detection = Default::default();
            self.editor = editor;
        } else {
            let original = self.editor.project_id;
            let replace = !blank
                && self.tabs.initial == Some(original)
                && self.tabs.order.len() == 1
                && self.path.is_none()
                && self.migration_source.is_none()
                && self.editor.revision == 0
                && !self.editor.dirty()
                && !self.editor.is_editing()
                && self.lyric.is_none();
            self.tabs.initial = None;
            if blank {
                self.tabs.number_blank(editor.project_id)
            }
            if replace {
                self.tabs.untitled.remove(&original);
                self.tabs.order.clear();
                self.bridge.project_closed(original);
            }
            self.tabs.order.push(editor.project_id);
            self.exchange_document(Document::new(self, editor), !replace);
        }
        self.restore_transport_choices();
    }
    pub(super) fn activate_tab(&mut self, id: Uuid) {
        if self.host.is_plugin() {
            return;
        }
        if self.tabs_busy() {
            self.status = t("Finish the current operation first.").into();
            return;
        }
        if let Some(next) = self.tabs.parked.remove(&id) {
            self.exchange_document(next, true);
        }
        self.tabs.reveal = true;
    }
    pub(crate) fn cycle_tab(&mut self, reverse: bool) {
        if let Some(i) = self
            .tabs
            .order
            .iter()
            .position(|id| *id == self.editor.project_id)
        {
            let n = self.tabs.order.len();
            self.activate_tab(self.tabs.order[(i + if reverse { n - 1 } else { 1 }) % n]);
        }
    }
    pub(crate) fn close_tab(&mut self, id: Uuid, ctx: &Context) {
        if self.host.is_plugin() {
            return;
        }
        if self.tabs_busy() {
            self.status = t("Finish the current operation first.").into();
            return;
        }
        if self
            .tabs
            .parked
            .get(&id)
            .is_some_and(|doc| !doc.editor.dirty())
        {
            let mut doc = self.tabs.parked.remove(&id).unwrap();
            if self.tabs.warm.is_some_and(|(warm, _)| warm == id) {
                self.tabs.warm = None
            }
            doc.recovery.clear();
            self.tabs.order.retain(|&key| key != id);
            self.tabs.untitled.remove(&id);
            self.bridge.project_closed(id);
            self.tabs.reveal = true;
            return;
        }
        self.activate_tab(id);
        if self.editor.project_id == id {
            self.request_file(FileAction::CloseTab, ctx)
        }
    }
    pub(super) fn drop_current(&mut self) {
        let id = self.editor.project_id;
        let Some(i) = self.tabs.order.iter().position(|key| *key == id) else {
            return;
        };
        self.tabs.order.remove(i);
        self.tabs.untitled.remove(&id);
        let next = if self.tabs.order.is_empty() {
            let editor = Editor::new(blank_project(self.preferences.default_instrument_track));
            self.tabs.initial = Some(editor.project_id);
            self.tabs.number_blank(editor.project_id);
            self.tabs.order.push(editor.project_id);
            Document::new(self, editor)
        } else {
            let id = self.tabs.order[i.min(self.tabs.order.len() - 1)];
            self.tabs.parked.remove(&id).expect("inactive project")
        };
        self.exchange_document(next, false);
        self.bridge.project_closed(id);
    }

    pub(crate) fn has_dirty_background(&self) -> bool {
        self.tabs.parked.values().any(|d| d.editor.dirty())
    }
    pub(super) fn cancel_quit(&mut self) {
        self.desktop.quitting_from = None;
        self.tabs.quit_checked.clear()
    }
    pub(super) fn continue_quit(&mut self, ctx: &Context) {
        self.tabs
            .quit_checked
            .insert(self.editor.project_id, self.editor.revision);
        let next = self.tabs.order.iter().copied().find(|id| {
            self.tabs.parked.get(id).is_some_and(|d| {
                d.editor.dirty() && self.tabs.quit_checked.get(id) != Some(&d.editor.revision)
            })
        });
        if let Some(id) = next {
            self.activate_tab(id);
            if self.editor.project_id == id {
                self.pending = Some(FileAction::Close)
            }
            return;
        }
        self.save_session();
        self.allow_close = true;
        self.persist_layout();
        ctx.send_viewport_cmd(ViewportCommand::Close);
    }

    pub(super) fn warm_tab(&mut self, id: Uuid, requested: bool) {
        if !self.tabs.parked.contains_key(&id) {
            return;
        }
        if self.tabs.warm.is_none_or(|(old, _)| old != id) {
            self.evict_standby();
        }
        let doc = self.tabs.parked.get_mut(&id).unwrap();
        if doc
            .runtime
            .as_ref()
            .is_none_or(|r| !r.compatible_with(&self.synthesis))
        {
            doc.runtime = Some(self.synthesis.background_for());
        }
        if requested || self.tabs.warm.is_none() {
            self.tabs.warm = Some((id, Instant::now()));
        }
        doc.runtime
            .as_mut()
            .unwrap()
            .poll_background(&self.synthesis, &doc.editor, requested);
    }
    pub(super) fn poll_background_tabs(&mut self, ctx: &Context) {
        if self.host.is_plugin() {
            return;
        }
        if let Some((id, at)) = self.tabs.warm {
            if at.elapsed() > Duration::from_secs(90) && self.bridge.target_project() != Some(id) {
                self.evict_standby();
            } else {
                self.warm_tab(id, false);
                ctx.request_repaint_after(Duration::from_millis(250));
            }
        }
        if let Some(instance) = &mut self.tabs.instance {
            if instance.poll(&mut self.tabs.incoming) {
                ctx.send_viewport_cmd(ViewportCommand::Minimized(false));
                ctx.send_viewport_cmd(ViewportCommand::Focus);
            }
        }
    }
    pub(super) fn poll_tabs(&mut self, ctx: &Context) {
        if self.host.is_plugin() { return; }
        self.poll_background_tabs(ctx);
        if (!self.desktop.restoring() && self.tabs.incoming.is_empty())
            || self.allow_close || self.tabs_busy() || self.agent_busy(ctx) {
            return;
        }
        if self.restore_next_tab(ctx) { return; }
        if !self.tabs.incoming.is_empty() {
            let path = self.tabs.incoming.pop_front().unwrap();
            self.request_file(FileAction::OpenPath(path), ctx);
            ctx.request_repaint();
        }
    }
}
