mod download;
mod install;
mod plugin;
mod release;

use crate::{
    app::{App, FileAction},
    i18n::t,
    settings_store,
};
use download::{Package, Progress};
use eframe::egui::{Context, Id, Modal, ProgressBar, Ui};
use serde::{Deserialize, Serialize};
use std::{
    path::PathBuf,
    sync::{
        Arc,
        atomic::Ordering::Relaxed,
        mpsc::{self, Receiver, TryRecvError},
    },
    time::{Duration, SystemTime, UNIX_EPOCH},
};

#[derive(Default, Deserialize, Serialize)]
struct Preferences {
    last_check: u64,
    ignored: String,
}
#[derive(Default)]
pub(crate) struct Updater {
    prefs: Preferences,
    initialized: bool,
    worker: Option<Receiver<Result<Event, String>>>,
    visible: bool,
    offer: Option<Arc<release::Update>>,
    saved: Option<PathBuf>,
    progress: Arc<Progress>,
    message: Option<String>,
    downloading: bool,
    manual: bool,
    ready: Option<tempfile::TempDir>,
    waiting_for_host: bool,
}
enum Event {
    Checked(Option<(release::Update, u64)>),
    Saved(PathBuf),
    Downloaded(tempfile::TempDir, bool),
}

fn now() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_secs()
}
impl Updater {
    fn initialize(&mut self) {
        self.prefs = settings_store::path("updates.json")
            .and_then(|p| settings_store::load(&p))
            .unwrap_or_default();
        self.initialized = true;
    }
    pub fn visible(&self) -> bool {
        self.visible
    }
    fn save(&self) -> Result<(), String> {
        settings_store::save(&settings_store::path("updates.json")?, &self.prefs)
    }
    fn run(&mut self, ctx: &Context, job: impl FnOnce() -> Result<Event, String> + Send + 'static) {
        let (tx, rx) = mpsc::channel();
        let ctx = ctx.clone();
        self.worker = Some(rx);
        std::thread::spawn(move || {
            let _ = tx.send(job());
            ctx.request_repaint();
        });
    }
    pub fn check(&mut self, ctx: &Context, manual: bool, plugin: bool) {
        if !self.initialized {
            self.initialize();
        }
        self.visible = manual;
        self.manual = manual;
        if self.worker.is_some() {
            return;
        }
        self.prefs.last_check = now();
        let _ = self.save();
        self.message = None;
        self.offer = None;
        self.saved = None;
        self.progress = Arc::default();
        self.run(ctx, move || {
            let offer = release::latest(plugin)?.map(|update| {
                let cached = update.cached_bytes();
                (update, cached)
            });
            Ok(Event::Checked(offer))
        });
    }
    fn poll(&mut self, ctx: &Context) -> Option<tempfile::TempDir> {
        let rx = self.worker.as_ref()?;
        let result = match rx.try_recv() {
            Ok(result) => result,
            Err(TryRecvError::Empty) => return None,
            Err(_) => Err(t("Update worker stopped").into()),
        };
        self.worker = None;
        self.downloading = false;
        self.progress.verifying.store(false, Relaxed);
        // A click can arrive after the worker sends its result but before the
        // next frame handles it. A paused transfer must never trigger a restart.
        if self.progress.pause.swap(false, Relaxed) {
            self.message = Some(t("Download paused.").into());
            return None;
        }
        match result {
            Ok(Event::Checked(Some((update, cached)))) => {
                if self.visible
                    || (!self.manual
                        && !update.is_current()
                        && self.prefs.ignored != update.version_name)
                {
                    self.progress.bytes.store(cached, Relaxed);
                    self.offer = Some(Arc::new(update));
                    self.visible = true;
                    ctx.request_repaint();
                }
            }
            Ok(Event::Checked(None)) => self.message = Some(t("MewSynthVX is up to date.").into()),
            Err(error) => self.message = Some(error),
            Ok(Event::Saved(path)) => self.saved = Some(path),
            Ok(Event::Downloaded(dir, in_use)) => {
                self.waiting_for_host = in_use;
                return Some(dir);
            }
        }
        None
    }
}

impl Drop for Updater {
    fn drop(&mut self) {
        self.progress.pause.store(true, Relaxed);
    }
}

fn progress_bar(ui: &mut Ui, bytes: u64, total: u64) {
    let fraction = bytes as f32 / total as f32;
    ui.add(ProgressBar::new(fraction).show_percentage());
    ui.small(format!(
        "{:.2} / {:.2} MiB",
        bytes as f64 / 1048576.,
        total as f64 / 1048576.
    ));
}

pub(crate) fn dialog(app: &mut App, ctx: &Context) {
    let plugin = app.host.is_plugin();
    let blocked = app.recording.active()
        || app.recording.has_dialog()
        || app.pending.is_some()
        || app.first_run.is_some()
        || app.gesture.is_some()
        || app.lyric.is_some()
        || app.bpm_edit.is_some()
        || app.time_edit.is_some()
        || app.fill_lyrics.is_some()
        || app.group_gesture.is_some()
        || app.rename.is_some()
        || app.editor.is_editing()
        || app.settings
        || app.about
        || app.error.is_some();
    let other_dirty = app.has_dirty_background();
    let updater = &mut app.updater;
    if !updater.initialized {
        updater.initialize();
    }
    if !plugin && !updater.visible && updater.worker.is_none() {
        let remaining = updater
            .prefs
            .last_check
            .saturating_add(86400)
            .saturating_sub(now());
        if remaining == 0 || remaining > 86400 {
            updater.check(ctx, false, plugin);
        } else {
            ctx.request_repaint_after(Duration::from_secs(remaining));
        }
    }
    if blocked {
        return;
    }
    if let Some(dir) = updater.poll(ctx) {
        updater.ready = Some(dir);
    }
    if updater.ready.is_some() && !updater.waiting_for_host {
        if other_dirty {
            updater.ready = None;
            updater.message = Some(t("Save other projects before restarting.").into());
            return;
        }
        if app.editor.dirty() {
            use crate::ui::prompt::{Choice, unsaved};
            match unsaved(ctx, t("Update and restart")) {
                Some(Choice::Discard) => {}
                Some(Choice::Save) => {
                    if !app.save_project(false) {
                        return;
                    }
                }
                Some(Choice::Cancel) => {
                    app.updater.ready = None;
                    app.updater.offer = None;
                    app.updater.visible = false;
                    return;
                }
                None => return,
            }
        }
        if let Some(dir) = app.updater.ready.take() {
            match install::start(dir, app.path.as_deref()) {
                Ok(()) => {
                    app.updater.visible = false;
                    app.perform_file(FileAction::Close, ctx);
                    return;
                }
                Err(error) => {
                    app.updater.message =
                        Some(format!("{} ({error})", t("MewSynthVX update failed")))
                }
            }
        }
    }
    let updater = &mut app.updater;
    if !updater.visible {
        return;
    }
    let mut dismiss = false;
    let mut download = false;
    let mut retry = false;
    let modal = Modal::new(Id::new("updates"))
        .frame(crate::ui::prompt::form_frame())
        .show(ctx, |ui| {
            ui.set_width(410.);
            ui.heading(t("Check for Updates"));
            ui.add_space(10.);
            if updater.downloading {
                let progress = &updater.progress;
                if let Some(update) = &updater.offer {
                    ui.strong(format!("MewSynthVX {}", update.version_name));
                    let verifying = progress.verifying.load(Relaxed);
                    let paused = progress.pause.load(Relaxed);
                    ui.label(t(if paused {
                        "Pausing download..."
                    } else if verifying {
                        "Verifying update..."
                    } else {
                        "Downloading update..."
                    }));
                    progress_bar(ui, progress.bytes.load(Relaxed), update.size);
                    if !paused && !verifying && ui.button(t("Pause")).clicked() {
                        progress.pause.store(true, Relaxed);
                    }
                } else {
                    ui.spinner();
                }
                ctx.request_repaint_after(Duration::from_millis(100));
            } else if let Some(path) = &updater.saved {
                ui.strong(t("Download complete and verified."));
                ui.label(path.display().to_string());
                ui.horizontal(|ui| {
                    if ui.button(t("Show in folder")).clicked()
                        && let Some(dir) = path.parent()
                        && let Err(error) = crate::platform::open_in_file_manager(dir)
                    {
                        app.error = Some(error);
                    }
                    dismiss = ui.button(t("Close")).clicked();
                });
            } else if updater.waiting_for_host {
                ui.label(t(
                    "The MewSynthVX plug-in is in use. Close its host, then try again.",
                ));
                ui.horizontal(|ui| {
                    retry = ui.button(t("Try again")).clicked();
                    dismiss = ui.button(t("Cancel")).clicked();
                });
            } else if let Some(update) = &updater.offer {
                ui.strong(format!("MewSynthVX {}", update.version_name));
                let reinstall = update.is_current();
                if reinstall {
                    ui.label(t("MewSynthVX is up to date."));
                }
                let url = format!("{}/tag/v{}", release::REPO, update.version_name);
                if ui.link(t("Release notes")).clicked() {
                    if let Err(error) = open::that_detached(&url) {
                        app.error = Some(error.to_string());
                    }
                }
                eframe::egui::ScrollArea::vertical()
                    .max_height(220.)
                    .show(ui, |ui| {
                        for line in update
                            .notes
                            .lines()
                            .map(str::trim)
                            .filter(|s| !s.is_empty())
                        {
                            if let Some(item) =
                                line.strip_prefix("- ").or_else(|| line.strip_prefix("* "))
                            {
                                ui.label(format!("• {item}"));
                            } else if line.starts_with('#') {
                                ui.strong(line.trim_start_matches('#').trim());
                            } else {
                                ui.label(line);
                            }
                        }
                    });
                if plugin {
                    ui.label(t(
                        "The MewSynthVX plug-in is in use. Close its host before installing.",
                    ));
                }
                ui.add_space(8.);
                let cached = updater.progress.bytes.load(Relaxed);
                if let Some(message) = &updater.message {
                    ui.label(message);
                }
                if cached > 0 {
                    progress_bar(ui, cached, update.size);
                    if cached == update.size {
                        ui.label(t("Cached package will be verified before use."));
                    }
                }
                ui.horizontal_wrapped(|ui| {
                    let action = if plugin {
                        "Download installer"
                    } else if update.asset == release::PORTABLE {
                        "Download portable ZIP"
                    } else if reinstall {
                        "Reinstall and restart"
                    } else {
                        "Update and restart"
                    };
                    let label = if cached > 0 && cached < update.size {
                        format!("{} · {}", t("Resume download"), t(action))
                    } else if updater.message.is_some() && cached == 0 {
                        format!("{} · {}", t("Retry"), t(action))
                    } else {
                        t(action).into()
                    };
                    download = ui.button(label).clicked();
                    if ui
                        .button(t(if reinstall {
                            "Close"
                        } else {
                            "Remind me tomorrow"
                        }))
                        .clicked()
                    {
                        if !reinstall {
                            updater.prefs.ignored.clear();
                            updater.prefs.last_check = now();
                        }
                        dismiss = true;
                    }
                    if !reinstall && ui.button(t("Skip this version")).clicked() {
                        updater.prefs.ignored = update.version_name.clone();
                        dismiss = true;
                    }
                });
            } else if let Some(message) = &updater.message {
                ui.label(message);
                if ui.link(t("Release notes")).clicked() {
                    if let Err(error) = open::that_detached(release::REPO) {
                        app.error = Some(error.to_string());
                    }
                }
                ui.horizontal(|ui| {
                    retry = ui.button(t("Try again")).clicked();
                    dismiss = ui.button(t("Close")).clicked();
                });
            } else {
                ui.horizontal(|ui| {
                    ui.spinner();
                    ui.label(t("Checking for updates..."));
                });
            }
        });
    if download && let Some(update) = updater.offer.clone() {
        let manual = plugin || update.asset == release::PORTABLE;
        updater.message = None;
        updater.downloading = true;
        let progress = updater.progress.clone();
        progress.pause.store(false, Relaxed);
        updater.run(ctx, move || {
            let package = update
                .download(&progress, manual)
                .map_err(|e| e.to_string())?;
            match package {
                Package::Manual(path) => Ok(Event::Saved(path)),
                Package::Installer(dir) => check_host(dir),
            }
        });
    } else if retry && let Some(dir) = updater.ready.take() {
        updater.waiting_for_host = false;
        updater.downloading = true;
        updater.progress.verifying.store(true, Relaxed);
        updater.run(ctx, move || check_host(dir));
    } else if retry {
        updater.check(ctx, true, plugin);
    } else if dismiss || (modal.should_close() && !updater.downloading) {
        updater.ready = None;
        updater.waiting_for_host = false;
        updater.offer = None;
        updater.saved = None;
        updater.message = None;
        updater.visible = false;
        if let Err(e) = updater.save() {
            app.error = Some(e);
        }
        ctx.request_repaint();
    }
}

fn check_host(dir: tempfile::TempDir) -> Result<Event, String> {
    Ok(Event::Downloaded(dir, plugin::in_use()?))
}
