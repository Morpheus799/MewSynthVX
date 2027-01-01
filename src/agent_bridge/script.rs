//! Synchronous JS runs on a worker with a disposable project. Only the editor
//! thread can commit its checked result, including after an approval dialog.
pub(super) mod api;
mod summary;
mod tokens;
pub(super) use tokens::Cache;

use super::{actions::vocals, *};
use crate::{model::Project, scripting::Engine};
use std::{
    cell::RefCell,
    rc::Rc,
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
    time::{Duration, Instant},
};

type ScriptResult<T> = std::result::Result<T, String>;

pub(super) struct Candidate {
    original: Arc<Project>,
    preview_id: Uuid,
    resources: Option<crate::synthesis::runtime::VoiceLibrary>,
    progress: activity::Progress,
    cost: usize,
    pub(super) project: Project,
    context: Value,
    result: Value,
}
impl Candidate {
    fn resources_match(&self, s: &Runtime) -> bool {
        self.resources
            .as_ref()
            .is_none_or(|r| r.same_resources(&s.library))
    }
    fn matches(&self, e: &Editor) -> bool {
        *self.original == e.project && self.context == vocals::context(e)
    }
    pub(super) fn apply(self, e: &mut Editor, s: &Runtime, call: Call) {
        if !self.matches(e)
            || !self.resources_match(s)
            || call.request.expected_revision.as_deref() != Some(&actions::revision(e))
        {
            call.reject(STALE);
        } else if !call.request.live() {
            call.reject(EXPIRED);
        } else {
            e.begin("Agent script");
            e.project = self.project;
            e.finish();
            call.script_reply(e, self.result);
        }
    }
}

struct Stop(Arc<AtomicBool>);
impl Drop for Stop {
    fn drop(&mut self) {
        self.0.store(true, Ordering::Release)
    }
}
#[derive(Debug)]
struct RunError {
    message: String,
    details: Value,
}
impl From<String> for RunError {
    fn from(message: String) -> Self {
        Self {
            message,
            details: json!({}),
        }
    }
}
type RunResult = std::result::Result<(Candidate, Preview), RunError>;

pub(super) struct Worker {
    call: Call,
    revision: String,
    _stop: Stop,
    result: mpsc::Receiver<RunResult>,
}
impl Worker {
    pub(super) fn cancel(self) {
        self.call.reject(CANCELLED)
    }
}

fn run(
    mut state: api::State,
    source: String,
    stop: Arc<AtomicBool>,
    budget: Duration,
) -> RunResult {
    let deadline = Instant::now() + budget;
    let original = state
        .baseline
        .take()
        .unwrap_or_else(|| Arc::new(state.project.clone()));
    // Keep credential handling in the transport. The VM only sees typed project data.
    let shared = Rc::new(RefCell::new((state, None::<String>)));
    let callback = shared.clone();
    let cancelled = stop.clone();
    let mut engine = Engine::new(stop.clone(), move |input| {
        let mut inner = callback.borrow_mut();
        if let Some(err) = &inner.1 {
            return Err(err.clone());
        }
        if Instant::now() >= deadline || cancelled.load(Ordering::Acquire) {
            return Err("Script interrupted".into());
        }
        // Fail closed even if the JS catches a rejected host operation.
        inner.1 = Some("Script operation failed".into());
        let result = inner.0.request(input);
        if result.is_err()
            && let Ok(op) = serde_json::from_str::<Value>(input)
        {
            let details = &mut inner.0.failure_details;
            if let Some(method) = op["method"].as_str() {
                details["operation"] = json!(method.chars().take(64).collect::<String>());
                if matches!(
                    method,
                    "curve"
                        | "sample"
                        | "addPoint"
                        | "setCurve"
                        | "clearRange"
                        | "replaceCurveRange"
                ) {
                    details["key"] = json!(
                        op["args"][2]
                            .as_str()
                            .unwrap_or("")
                            .chars()
                            .take(138)
                            .collect::<String>()
                    );
                }
            }
        }
        inner.1 = result.as_ref().err().cloned();
        result
    })?;
    engine.set_sync_deadline(deadline);
    engine.eval(include_str!("script/api.js"), "mew-api.js")?;
    let evaluation = engine.eval(
        &format!("(function(){{'use strict';\n{source}\n}})()"),
        "agent.js",
    );
    drop(engine);
    let (mut state, error) = Rc::into_inner(shared).unwrap().into_inner();
    if Instant::now() >= deadline || stop.load(Ordering::Acquire) {
        return Err(String::from("Script interrupted").into());
    }
    let checked = error
        .map_or(evaluation, Err)
        .and_then(|_| state.validate())
        .and_then(|_| summary::describe(&original, &state));
    let (mut result, preview) = checked.map_err(|message| {
        let mut details = std::mem::take(&mut state.failure_details);
        details["outputBeforeError"] = json!(state.output);
        RunError { message, details }
    })?;
    result["output"] = json!(state.output);
    let cost = if state.resources.is_some() && *original != state.project {
        tokens::estimate(&state.project, &result, &preview)
    } else {
        0
    };
    Ok((
        Candidate {
            preview_id: Uuid::new_v4(),
            resources: state.resources,
            cost,
            progress: state.progress,
            original,
            project: state.project,
            context: state.context,
            result,
        },
        preview,
    ))
}

impl Call {
    fn script_reply(self, e: &Editor, result: Value) {
        let q = &self.request;
        let _ = self.reply.send(
            json!({"protocolVersion":3,"id":q.id,"sessionId":q.session_id,
            "ok":true,"projectId":e.project_id.to_string(),"revision":actions::revision(e),"result":result}),
        );
    }
    fn script_error(self, failure: RunError) {
        if !self.request.live() {
            self.reject(EXPIRED);
            return;
        }
        let RunError { message, details } = failure;
        let q = &self.request;
        let mut response = error(
            &q.id,
            &q.session_id,
            Failure("SCRIPT_ERROR", "Script failed"),
        );
        response["error"]["applied"] = json!(false);
        if let Value::Object(details) = details {
            response["error"].as_object_mut().unwrap().extend(details);
        }
        response["error"]["message"] = message.chars().take(2048).collect::<String>().into();
        let _ = self.reply.send(response);
    }
}
fn validate(q: &Request, e: &Editor, busy: bool, permission: Permission) -> Result<()> {
    if !q.live() {
        return Err(EXPIRED);
    }
    if q.action == "run_script" {
        return actions::validate_write(q, e, busy, permission, false);
    }
    capabilities::validate(q)?;
    if q.expected_revision.is_some() || q.target.is_some() || q.expected_effect.is_some() {
        return Err(INVALID);
    }
    if e.is_editing() {
        return Err(BUSY);
    }
    Ok(())
}

impl Bridge {
    pub(super) fn start_script(&mut self, call: Call, e: &mut Editor, s: &Runtime, busy: bool) {
        let q = &call.request;
        if let Err(err) = validate(q, e, busy, self.permission) {
            call.reject(err);
            return;
        }
        if q.action == "preview_render_audio_range" {
            if !self.audio_enabled {
                call.reject(audio::DISABLED);
                return;
            }
            if let Some(token) = q.args["previewToken"].as_str() {
                match self.previews.audition(token, e, s) {
                    Ok(candidate) => self.audio.audition(call, e, s, candidate),
                    Err(err) => call.reject(err),
                }
                return;
            }
        }
        if q.action == "run_script"
            && let Some(token) = q.args["previewToken"].as_str()
        {
            match self.previews.take(token, e, s) {
                Ok((candidate, preview)) => {
                    self.indicator = Some(Indicator::new(
                        e,
                        candidate.progress.clone(),
                        Phase::Editing,
                    ));
                    self.finish_script(call, e, s, candidate, preview);
                }
                Err(err) => call.reject(err),
            }
            return;
        }
        let Some(source) = q.args["code"].as_str().map(str::to_owned) else {
            call.reject(INVALID);
            return;
        };
        let budget = Duration::from_millis(q.deadline_epoch_ms.saturating_sub(now()).min(5000));
        let mut state = api::State::new(e.project.clone(), vocals::context(e), s);
        if q.action == "preview_script" {
            state.baseline = self.previews.baseline(e);
            state.resources = Some(s.library.snapshot());
        }
        let progress = state.progress.clone();
        let phase = if q.kind == "query" {
            Phase::Preview
        } else {
            Phase::Editing
        };
        let cancel = Arc::new(AtomicBool::new(false));
        let stop = Stop(cancel.clone());
        let (tx, result) = mpsc::sync_channel(1);
        if std::thread::Builder::new()
            .name("agent-script".into())
            .stack_size(4 * 1024 * 1024)
            .spawn(move || {
                let _ = tx.send(run(state, source, cancel, budget));
            })
            .is_err()
        {
            call.script_error(String::from("Cannot start worker").into());
            return;
        }
        self.indicator = Some(Indicator::new(e, progress, phase));
        self.worker = Some(Worker {
            call,
            revision: actions::revision(e),
            _stop: stop,
            result,
        })
    }
    pub(super) fn poll_script(&mut self, e: &mut Editor, s: &Runtime, busy: bool) {
        let worker = self.worker.take().unwrap();
        let q = &worker.call.request;
        if let Err(err) = validate(q, e, busy, self.permission) {
            worker.call.reject(err);
            return;
        }
        if worker.revision != actions::revision(e) {
            worker.call.reject(STALE);
            return;
        }
        let (candidate, preview) = match worker.result.try_recv() {
            Err(mpsc::TryRecvError::Empty) => {
                self.worker = Some(worker);
                return;
            }
            Err(_) => {
                worker
                    .call
                    .script_error(String::from("Worker stopped").into());
                return;
            }
            Ok(Err(msg)) => {
                worker.call.script_error(msg);
                return;
            }
            Ok(Ok(result)) => result,
        };
        self.finish_script(worker.call, e, s, candidate, preview);
    }

    fn finish_script(
        &mut self,
        call: Call,
        e: &mut Editor,
        s: &Runtime,
        mut candidate: Candidate,
        preview: Preview,
    ) {
        let q = &call.request;
        let dry = q.kind == "query";
        let changed = candidate.project != *candidate.original;
        candidate.result["dryRun"] = dry.into();
        candidate.result["changed"] = (!dry && changed).into();
        candidate.result["wouldChange"] = changed.into();
        if !candidate.matches(e) {
            call.reject(STALE)
        } else if q.action == "preview_render_audio_range" {
            if let Some(marker) = self.indicator.as_mut() {
                marker.finish(e, Phase::Preview);
            }
            self.audio
                .audition(call, e, s, (candidate.project, candidate.preview_id));
        } else if !dry && !changed && q.expected_effect.as_deref() == Some("mustChange") {
            call.reject(Failure("NO_CHANGE", "The script made no changes"));
        } else if dry || !changed {
            if changed && let Some(marker) = self.indicator.as_mut() {
                marker.finish(e, Phase::Preview)
            }
            let mut result = candidate.result.clone();
            if changed {
                result["baseRevision"] = json!(actions::revision(e));
                if let Some(token) = self.previews.insert(e, candidate, preview) {
                    result["previewToken"] = json!(token.to_string());
                    result["expiresInMs"] = json!(tokens::TTL.as_millis());
                } else {
                    result["previewUnavailable"] = json!("capacity");
                }
            }
            call.script_reply(e, result)
        } else if self.permission == Permission::Ask {
            if let Some(marker) = self.indicator.as_mut() {
                marker.review()
            }
            self.pending = Some(Pending {
                call,
                script: Some(Box::new(candidate)),
                preview,
                first_frame: true,
                focused: false,
            });
        } else {
            let rev = e.revision;
            candidate.apply(e, s, call);
            if rev != e.revision
                && let Some(marker) = self.indicator.as_mut()
            {
                marker.finish(e, Phase::Applied)
            }
        }
    }
}
