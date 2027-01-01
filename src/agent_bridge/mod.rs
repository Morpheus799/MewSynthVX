mod actions;
mod activity;
mod audio;
use activity::Indicator;
pub(crate) use activity::{Activity, Phase};
mod capabilities;
pub mod client;
pub(crate) mod onboarding;
mod voices;
pub(crate) use actions::Preview;
mod projects;
mod script;
pub(crate) use projects::Info as ProjectInfo;
pub(crate) mod transport;
#[cfg(windows)]
mod windows;

use crate::{editor::Editor, synthesis::runtime::Runtime};
use eframe::egui::Context;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::{
    sync::mpsc,
    time::{SystemTime, UNIX_EPOCH},
};
use uuid::Uuid;

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Request {
    #[serde(skip)]
    cancelled: std::sync::Arc<std::sync::atomic::AtomicBool>,
    protocol_version: u32,
    project_id: Option<String>,
    #[serde(skip)]
    project_name: String,
    id: String,
    session_id: String,
    token: String,
    deadline_epoch_ms: u64,
    kind: String,
    action: String,
    args: Value,
    expected_revision: Option<String>,
    expected_effect: Option<String>,
    target: Option<String>,
}

fn now() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_millis() as u64
}

impl Request {
    fn live(&self) -> bool {
        let t = now();
        !self.cancelled.load(std::sync::atomic::Ordering::Acquire)
            && self.deadline_epoch_ms > t
            && self.deadline_epoch_ms <= t.saturating_add(60_000)
    }
}

#[derive(Debug, Clone, Copy)]
struct Failure(&'static str, &'static str);
const INVALID: Failure = Failure("INVALID_ARGUMENT", "Invalid bridge arguments");
const MISSING: Failure = Failure("NOT_FOUND", "The requested target does not exist");
const EXPIRED: Failure = Failure(
    "DEADLINE_EXCEEDED",
    "Request expired or exceeds the deadline limit",
);
type Result<T> = std::result::Result<T, Failure>;

fn error(id: &str, session: &str, f: Failure) -> Value {
    json!({"protocolVersion":3,"id":id,"sessionId":session,"ok":false,"error":{"code":f.0,"message":f.1}})
}

pub(crate) struct Call {
    request: Request,
    reply: mpsc::SyncSender<Value>,
}
const BUSY: Failure = Failure("BUSY", "Finish the active editor interaction first");
const STALE: Failure = Failure("STALE_REVISION", "Query the target again");
const CANCELLED: Failure = Failure("APPROVAL_CANCELLED", "The approval is no longer valid");
const REJECTED: Failure = Failure("USER_REJECTED", "The user rejected this edit");

#[derive(Default, Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Permission {
    Read,
    Auto,
    #[default]
    #[serde(other)]
    Ask,
}

impl Permission {
    pub(crate) fn label(self) -> &'static str {
        match self {
            Self::Read => "Read only",
            Self::Ask => "Ask for approval",
            Self::Auto => "Automatic",
        }
    }
}

impl Call {
    fn reject(self, failure: Failure) {
        let q = &self.request;
        let _ = self.reply.send(error(&q.id, &q.session_id, failure));
    }

    fn execute(
        self,
        editor: &mut Editor,
        synth: &Runtime,
        busy: bool,
        permission: Permission,
        audio_enabled: bool,
        approved: Option<&Preview>,
    ) -> Option<Pending> {
        let q = &self.request;
        match actions::dispatch(q, editor, synth, busy, permission, approved) {
            Ok(actions::Outcome::Ask(preview)) => {
                return Some(Pending {
                    script: None,
                    call: self,
                    preview,
                    first_frame: true,
                    focused: false,
                });
            }
            Ok(actions::Outcome::Answer(mut value, target)) => {
                if q.action == "get_project" {
                    value["name"] = json!(q.project_name);
                }
                if q.action == "ping" {
                    value["audioEnabled"] = json!(audio_enabled);
                }
                let mut response = json!({"protocolVersion":3,"id":q.id,"sessionId":q.session_id,"ok":true,
                    "projectId":editor.project_id.to_string(),"revision":actions::revision(editor),"result":value});
                if let Some(t) = target {
                    response["target"] = t.into();
                }
                let _ = self.reply.send(response);
            }
            Err(e) => self.reject(e),
        }
        None
    }
}

struct Pending {
    script: Option<Box<script::Candidate>>,
    call: Call,
    preview: Preview,
    first_frame: bool,
    focused: bool,
}

#[derive(Default, Clone, Copy, PartialEq, Eq, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) enum Status {
    #[default]
    Off,
    Starting,
    Ready,
    Occupied,
    Failed,
}

impl Status {
    pub(crate) fn label(self) -> &'static str {
        match self {
            Self::Off => "Bridge disabled",
            Self::Starting => "Starting bridge…",
            Self::Ready => "Bridge ready",
            Self::Occupied => "Another window owns the bridge",
            Self::Failed => "Bridge unavailable",
        }
    }
}

#[derive(Default)]
pub(crate) struct Bridge {
    host: Option<transport::Host>,
    permission: Permission,
    failure: Option<(Status, String)>,
    pending: Option<Pending>,
    worker: Option<script::Worker>,
    previews: script::Cache,
    audio: audio::Session,
    audio_enabled: bool,
    indicator: Option<Indicator>,
    routed: Option<Call>,
    destination: Option<Uuid>,
    project_label: String,
}

impl Bridge {
    pub fn status(&self, enabled: bool) -> Status {
        if !enabled {
            Status::Off
        } else if let Some((status, _)) = &self.failure {
            *status
        } else if self.host.is_some() {
            Status::Ready
        } else {
            Status::Starting
        }
    }

    pub fn failure(&self) -> Option<&str> {
        self.failure.as_ref().map(|(_, reason)| reason.as_str())
    }

    pub fn retry(&mut self) {
        self.failure = None;
    }

    pub fn awaiting_approval(&self) -> bool {
        self.pending.is_some()
    }
    pub(crate) fn reject_hidden_approval(&mut self) {
        if let Some(pending) = self.pending.take() {
            self.indicator = None;
            pending.call.reject(Failure(
                "APPROVAL_REQUIRES_WINDOW",
                "Restore the editor window to review this edit. No changes were applied.",
            ));
        }
    }

    pub(crate) fn activity(&self, e: &Editor) -> Option<Activity> {
        self.indicator.as_ref()?.show(e)
    }
    fn cancel_pending(&mut self) {
        self.destination = None;
        if let Some(call) = self.routed.take() {
            call.reject(CANCELLED)
        }
        self.indicator = None;
        self.audio.reset();
        self.previews = Default::default();
        if let Some(job) = self.worker.take() {
            job.cancel();
        }
        if let Some(pending) = self.pending.take() {
            pending.call.reject(CANCELLED);
        }
    }

    pub fn configure_with_audio(
        &mut self,
        enabled: bool,
        permission: Permission,
        audio_enabled: bool,
        ctx: &Context,
    ) {
        let audio_enabled = enabled && audio_enabled;
        // Rotate the session even on an upgrade: queued commands never inherit broader rights.
        if !enabled || permission != self.permission || audio_enabled != self.audio_enabled {
            self.audio_enabled = audio_enabled;
            self.cancel_pending();
            self.host = None;
            self.failure = None;
            self.permission = permission;
        }
        if !enabled || self.failure.is_some() {
            return;
        }
        if self.host.as_ref().is_some_and(|h| h.finished()) {
            self.cancel_pending();
            self.host = None;
            self.failure = Some((
                Status::Failed,
                crate::i18n::t("Agent bridge stopped").into(),
            ));
        } else if self.host.is_none() {
            match transport::Host::start(ctx.clone(), permission, audio_enabled) {
                Ok(host) => self.host = Some(host),
                Err(error) => {
                    let status = if error.kind() == std::io::ErrorKind::WouldBlock {
                        Status::Occupied
                    } else {
                        Status::Failed
                    };
                    self.failure = Some((status, error.to_string()));
                }
            }
        }
    }

    pub(crate) fn poll_target(&mut self, editor: &mut Editor, synth: &Runtime, busy: bool) {
        if self.destination != Some(editor.project_id) {
            return;
        }
        if self.worker.is_some() {
            self.poll_script(editor, synth, busy);
            if self.worker.is_none()
                && self.pending.is_none()
                && self.indicator.as_ref().is_some_and(Indicator::active)
            {
                self.indicator = None;
            }
            return;
        }
        if self.pending.is_none()
            && let Some(call) = self.routed.take()
        {
            if call.request.action == "render_audio_range" {
                self.audio.start(call, editor, synth, self.audio_enabled);
            } else if matches!(
                call.request.action.as_str(),
                "preview_script" | "run_script" | "preview_render_audio_range"
            ) {
                self.start_script(call, editor, synth, busy);
            } else {
                let revision = editor.revision;
                let marker = (call.request.kind == "command")
                    .then(|| Indicator::direct(&call.request, editor));
                self.pending = call.execute(
                    editor,
                    synth,
                    busy,
                    self.permission,
                    self.audio_enabled,
                    None,
                );
                if let Some(mut marker) = marker {
                    if editor.revision != revision {
                        marker.finish(editor, Phase::Applied);
                        self.indicator = Some(marker);
                    } else if self.pending.is_some() {
                        self.indicator = Some(marker)
                    }
                }
            }
        }
    }

    pub fn dialog(&mut self, ctx: &Context, editor: &mut Editor, synth: &Runtime, busy: bool) {
        let Some(mut pending) = self.pending.take() else {
            return;
        };
        let q = &pending.call.request;
        let focused = ctx.input(|i| i.focused);
        let invalid = if self.destination != Some(editor.project_id) {
            Some(STALE)
        } else if !q.live() {
            Some(EXPIRED)
        } else if self.permission != Permission::Ask
            || self.host.as_ref().is_none_or(|h| h.finished())
            || (pending.focused && !focused)
        {
            Some(CANCELLED)
        } else if q.expected_revision.as_deref() != Some(actions::revision(editor).as_str()) {
            Some(STALE)
        } else if busy || editor.is_editing() {
            Some(BUSY)
        } else {
            None
        };
        if let Some(reason) = invalid {
            self.indicator = None;
            pending.call.reject(reason);
            return;
        }
        pending.focused |= focused;
        let left = q.deadline_epoch_ms.saturating_sub(now());
        ctx.request_repaint_after(std::time::Duration::from_millis(left.min(500)));
        let answer = crate::ui::agent_approval::show(
            ctx,
            &pending.preview,
            &self.project_label,
            left.div_ceil(1000),
            pending.first_frame,
        );
        match answer {
            Some(true) if focused && !pending.first_frame => {
                let revision = editor.revision;
                if let Some(candidate) = pending.script {
                    candidate.apply(editor, synth, pending.call);
                } else {
                    self.pending = pending.call.execute(
                        editor,
                        synth,
                        busy,
                        self.permission,
                        self.audio_enabled,
                        Some(&pending.preview),
                    );
                }
                if editor.revision != revision
                    && let Some(marker) = self.indicator.as_mut()
                {
                    marker.finish(editor, Phase::Applied)
                } else {
                    self.indicator = None;
                }
            }
            Some(_) => {
                self.indicator = None;
                pending.call.reject(REJECTED)
            }
            None => {
                pending.first_frame = false;
                self.pending = Some(pending);
            }
        }
    }
}
