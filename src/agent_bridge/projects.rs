//! Resolve a request once, before dispatch. An in-flight job stays with its
//! original document across GUI tab switches, including approval and audio.
use super::{Bridge, EXPIRED, Editor, Failure, INVALID, actions, capabilities};
use serde_json::{Value, json};
use uuid::Uuid;

pub(crate) struct Info {
    id: Uuid,
    name: String,
    revision: String,
    tracks: usize,
    dirty: bool,
}
impl Info {
    pub fn new(e: &Editor, name: String) -> Self {
        Self {
            id: e.project_id,
            name,
            revision: actions::revision(e),
            tracks: e.project.tracks.len(),
            dirty: e.dirty(),
        }
    }
    fn row(&self, active: Uuid) -> Value {
        json!({"projectId":self.id.to_string(),"name":self.name,"revision":self.revision,
            "active":self.id==active,"trackCount":self.tracks,"dirty":self.dirty})
    }
}
const CLOSED: Failure = Failure(
    "PROJECT_NOT_FOUND",
    "Project closed or unknown. Call list_projects and select the intended project.",
);
const AMBIGUOUS: Failure = Failure(
    "PROJECT_REQUIRED",
    "Multiple projects are open. Use list_projects and specify projectId or select_project.",
);
impl Bridge {
    pub(crate) fn target_project(&self) -> Option<Uuid> {
        if self.routed.is_some() || self.pending.is_some() || self.worker.is_some() {
            self.destination
        } else {
            self.audio.target()
        }
    }
    pub(crate) fn project_closed(&mut self, id: Uuid) {
        self.audio.forget_project(id);
        self.previews.forget(id);
        if self.destination == Some(id) {
            self.destination = None;
            self.indicator = None;
            if let Some(call) = self.routed.take() {
                call.reject(CLOSED)
            }
            if let Some(job) = self.worker.take() {
                job.cancel()
            }
            if let Some(approval) = self.pending.take() {
                approval.call.reject(CLOSED)
            }
        }
    }
    pub(crate) fn route(
        &mut self,
        active: Uuid,
        inventory: impl FnOnce() -> Vec<Info>,
    ) -> Option<Uuid> {
        self.previews.prune();
        if self.routed.is_some() || self.worker.is_some() || self.pending.is_some() {
            return self.destination;
        }
        let mut call = self.host.as_ref()?.calls.try_recv().ok()?;
        let q = &call.request;
        if !q.live() {
            call.reject(EXPIRED);
            return None;
        }
        let items = inventory();
        if items.is_empty() {
            call.reject(Failure(
                "BUSY",
                "The editor is restoring projects. Wait for startup to finish, then list projects.",
            ));
            return None;
        }
        let select = q.action == "select_project";
        if select || q.action == "list_projects" {
            if capabilities::validate(q).is_err()
                || q.expected_revision.is_some()
                || q.expected_effect.is_some()
                || q.target.is_some()
                || q.project_id.is_some()
            {
                call.reject(INVALID);
                return None;
            }
            let result = if select {
                let Some(chosen) = items
                    .iter()
                    .find(|p| q.args["projectId"] == p.id.to_string())
                else {
                    call.reject(CLOSED);
                    return None;
                };
                chosen.row(active)
            } else {
                json!({"activeProjectId":active.to_string(),"projects":items.iter().map(|p|p.row(active)).collect::<Vec<_>>()})
            };
            let _=call.reply.send(json!({"id":q.id,"sessionId":q.session_id,"protocolVersion":3,"ok":true,"result":result}));
            return None;
        }
        let selected = if let Some(id) = &q.project_id {
            items.iter().find(|p| p.id.to_string() == *id)
        } else if items.len() == 1 || q.action == "ping" {
            items.iter().find(|p| p.id == active)
        } else {
            call.reject(AMBIGUOUS);
            return None;
        };
        let Some(selected) = selected else {
            call.reject(CLOSED);
            return None;
        };
        self.destination = Some(selected.id);
        call.request.project_name = selected.name.clone();
        self.project_label = format!("{}  ·  {}", selected.name, &selected.id.to_string()[..8]);
        self.routed = Some(call);
        self.destination
    }
}
