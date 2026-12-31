//! Standalone restart state. Only paths and presentation state are persisted.
//! Opening a file still goes through the usual version, voice and cleanup checks.
use super::{App, Editor, FileAction, ViewState, tabs::same_path, ui};
use crate::{model::QUARTER, storage::ProjectFormat};
use eframe::egui::{Context, Id, ViewportBuilder};
use serde::{Deserialize, Serialize};
use std::{
    collections::VecDeque,
    path::{Path, PathBuf},
};
use uuid::Uuid;

#[derive(Clone, Copy, Default, Serialize, Deserialize)]
pub(super) struct Window {
    size: Option<[f32; 2]>,
    position: Option<[f32; 2]>,
    scale: Option<f32>,
    maximized: bool,
}

impl Window {
    pub(super) fn observe(&mut self, ctx: &Context) {
        // Startup ViewportBuilder units are native logical pixels, independent
        // of the editor zoom applied after window creation.
        let zoom = ctx.zoom_factor();
        ctx.input(|input| {
            let v = input.viewport();
            if v.minimized == Some(true) || v.fullscreen == Some(true) {
                return;
            }
            if let Some(maximized) = v.maximized {
                self.maximized = maximized;
            }
            if self.maximized {
                return;
            }
            let size = v.inner_rect.unwrap_or_else(|| input.viewport_rect()).size() * zoom;
            if size.is_finite() && size.x > 0. && size.y > 0. {
                self.size = Some([size.x, size.y]);
            }
            let rect = if cfg!(target_os = "macos") {
                v.inner_rect
            } else {
                v.outer_rect
            };
            if let Some(rect) = rect {
                let pos = rect.min * zoom;
                self.position = Some([pos.x, pos.y]);
                self.scale = v.native_pixels_per_point;
            }
        });
    }

    fn position(&self) -> Option<[f32; 2]> {
        let [x, y] = self.position?;
        if !x.is_finite() || !y.is_finite() || x.abs() > 100_000. || y.abs() > 100_000. {
            return None;
        }
        #[cfg(windows)]
        {
            // Reject stale coordinates after disconnecting a display. Test a
            // point inside the title bar so snapped windows with negative borders work.
            #[repr(C)]
            struct Point {
                x: i32,
                y: i32,
            }
            #[link(name = "user32")]
            unsafe extern "system" {
                fn MonitorFromPoint(point: Point, flags: u32) -> isize;
            }
            let scale = self.scale.unwrap_or(1.);
            let point = Point {
                x: ((x + 40.) * scale).round() as i32,
                y: ((y + 16.) * scale).round() as i32,
            };
            // SAFETY: POINT is passed by value; MONITOR_DEFAULTTONULL returns 0 off-screen.
            if unsafe { MonitorFromPoint(point, 0) } == 0 {
                return None;
            }
        }
        Some([x, y])
    }
}

#[derive(Serialize, Deserialize)]
struct SavedTab {
    path: PathBuf,
    view: ViewState,
    track: usize,
    reference: Option<usize>,
    position: i64,
    scroll: f32,
    tool: ui::piano::Tool,
    show_pitch: bool,
    show_waveform: bool,
    show_retakes: bool,
    show_time_tracks: bool,
    piano_collapsed: bool,
}

#[derive(Default, Serialize, Deserialize)]
pub struct Desktop {
    pub(super) window: Window,
    active: Option<PathBuf>,
    projects: VecDeque<SavedTab>,
    #[serde(skip)]
    loading: Option<SavedTab>,
    #[serde(skip)]
    pub(super) quitting_from: Option<Uuid>,
    #[serde(skip)]
    pub(super) close_on_restore: bool,
}

impl Desktop {
    pub fn load() -> Self {
        crate::platform::settings_directory()
            .ok()
            .and_then(|p| std::fs::read(p.join("desktop-session.json")).ok())
            .and_then(|bytes| serde_json::from_slice(&bytes).ok())
            .unwrap_or_default()
    }

    pub fn viewport(&self) -> ViewportBuilder {
        let size = self
            .window
            .size
            .filter(|[w, h]| (820.0..=32768.).contains(w) && (560.0..=32768.).contains(h))
            .unwrap_or([1360., 860.]);
        let mut builder = ViewportBuilder::default()
            .with_inner_size(size)
            .with_min_inner_size([820., 560.])
            .with_maximized(self.window.maximized);
        if let Some(pos) = self.window.position() {
            builder = builder.with_position(pos);
        }
        builder
    }

    pub(super) fn restoring(&self) -> bool {
        self.loading.is_some() || !self.projects.is_empty() || self.active.is_some()
    }
}

fn scroll_id(editor: &Editor) -> Id {
    Id::new(("track-scroll", editor.instance))
}

impl App {
    pub fn resume_desktop(&mut self, session: Desktop) {
        if !self.host.is_plugin() {
            self.desktop = session;
            self.context.request_repaint();
        }
    }

    fn tab_snapshot(&self, id: Uuid) -> Option<SavedTab> {
        let (
            path,
            editor,
            view,
            tool,
            show_pitch,
            show_waveform,
            show_retakes,
            show_time_tracks,
            piano_collapsed,
        ) = if self.editor.project_id == id {
            (
                self.path.as_ref()?,
                &self.editor,
                &self.view,
                self.piano_tool,
                self.show_pitch,
                self.show_waveform,
                self.show_retakes,
                self.show_time_tracks,
                self.piano_collapsed,
            )
        } else {
            let doc = self.tabs.parked.get(&id)?;
            (
                doc.path.as_ref()?,
                &doc.editor,
                &doc.view,
                doc.piano_tool,
                doc.show_pitch,
                doc.show_waveform,
                doc.show_retakes,
                doc.show_time_tracks,
                doc.piano_collapsed,
            )
        };
        ProjectFormat::from_path(path)?;
        let track = editor
            .project
            .tracks
            .iter()
            .position(|t| t.id == editor.track)?;
        let reference = editor
            .current_track()
            .visible_references()
            .position(|r| Some(r.id) == editor.reference);
        Some(SavedTab {
            path: std::path::absolute(path).ok()?,
            view: view.clone(),
            track,
            reference,
            position: editor.transport.position,
            scroll: self
                .context
                .data(|d| d.get_temp::<f32>(scroll_id(editor)).unwrap_or_default()),
            tool,
            show_pitch,
            show_waveform,
            show_retakes,
            show_time_tracks,
            piano_collapsed,
        })
    }

    fn snapshot_desktop(&self) -> Desktop {
        let mut session = Desktop {
            window: self.desktop.window,
            ..Default::default()
        };
        // Saving or discarding during quit can temporarily change the active tab.
        let active = self.desktop.quitting_from.unwrap_or(self.editor.project_id);
        for &id in &self.tabs.order {
            if let Some(tab) = self.tab_snapshot(id) {
                if id == active {
                    session.active = Some(tab.path.clone());
                }
                session.projects.push_back(tab);
            }
        }
        session
    }

    pub(super) fn save_session(&mut self) {
        if self.host.is_plugin() || self.tabs.instance.is_none() {
            return;
        }
        let Some(path) = self
            .settings_path
            .as_ref()
            .map(|p| p.with_file_name("desktop-session.json"))
        else {
            return;
        };
        let mut saved = self.snapshot_desktop();
        // A quick exit during a long restore must not forget the remaining tabs.
        if self.desktop.active.is_some() {
            saved.active = self.desktop.active.take();
        }
        saved.projects.append(&mut self.desktop.projects);
        if let Ok(bytes) = serde_json::to_vec_pretty(&saved) {
            if let Err(error) = crate::storage::atomic_write(&path, &bytes) {
                eprintln!("Could not save desktop session: {error}");
            }
        }
    }

    // At most one open per frame. The next item waits for all normal open
    // dialogs to finish. Explicit command-line or forwarded paths follow this queue.
    pub(super) fn restore_next_tab(&mut self, ctx: &Context) -> bool {
        self.desktop.loading = None; // a cancelled or failed open
        while let Some(tab) = self.desktop.projects.pop_front() {
            if !tab.path.is_absolute()
                || ProjectFormat::from_path(&tab.path).is_none()
                || !tab.path.is_file()
                || self.tab_for_path(&tab.path).is_some()
            {
                continue;
            }
            let path = tab.path.clone();
            self.desktop.loading = Some(tab);
            self.request_file(FileAction::OpenPath(path), ctx);
            ctx.request_repaint();
            return true;
        }
        if let Some(active) = self.desktop.active.take()
            && self.tabs.incoming.is_empty()
            && let Some(id) = self.tab_for_path(&active)
        {
            self.activate_tab(id);
        }
        false
    }

    pub(super) fn restoring_path(&self, path: &Path) -> bool {
        self.desktop
            .loading
            .as_ref()
            .is_some_and(|tab| same_path(&tab.path, path))
    }

    pub(super) fn restore_loaded_view(&mut self) {
        if !self
            .path
            .as_deref()
            .is_some_and(|path| self.restoring_path(path))
        {
            return;
        }
        let Some(mut tab) = self.desktop.loading.take() else {
            return;
        };
        if let Some(track) = self.editor.project.tracks.get(tab.track) {
            let id = track.id;
            let reference = tab
                .reference
                .and_then(|i| track.visible_references().nth(i))
                .map(|r| r.id);
            self.editor.select_track(id);
            if let Some(reference) = reference {
                self.editor.select_reference(id, reference);
            }
        }
        let position = tab
            .position
            .clamp(0, self.editor.project.end().max(32 * QUARTER));
        self.editor.transport.sync_host(false, position);
        self.synthesis
            .sync_transport(false, self.editor.project.time.seconds_at(position), true);
        tab.view.sync_timeline_bounds(&self.editor);
        if tab.view.valid() {
            for lane in &mut tab.view.lanes {
                lane.id = crate::model::new_id();
            }
            tab.view.instrument_lanes.curve.id = crate::model::new_id();
            self.view = tab.view;
        }
        if tab.scroll.is_finite() {
            self.context
                .data_mut(|d| d.insert_temp(scroll_id(&self.editor), tab.scroll.max(0.)));
        }
        self.piano_tool = tab.tool;
        self.show_pitch = tab.show_pitch;
        self.show_waveform = tab.show_waveform;
        self.show_retakes = tab.show_retakes;
        self.show_time_tracks = tab.show_time_tracks;
        self.piano_collapsed = tab.piano_collapsed;
    }
}
