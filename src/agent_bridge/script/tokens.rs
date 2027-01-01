//! The editor owns this bounded, session-local cache. Admission to approval
//! removes an entry, so cancellation, denial and duplicate calls cannot replay it.
use super::*;
use std::{collections::VecDeque, io::Write};

pub(super) const TTL: Duration = Duration::from_secs(300);
const LIMIT: usize = 128 * 1024 * 1024;
const MAX: usize = 12;
const GONE: Failure = Failure(
    "PREVIEW_UNAVAILABLE",
    "Preview expired, consumed or unavailable for this project. Preview again.",
);

struct Counter(usize);
impl Write for Counter {
    fn write(&mut self, data: &[u8]) -> std::io::Result<usize> {
        self.0 = self.0.saturating_add(data.len());
        Ok(data.len())
    }
    fn flush(&mut self) -> std::io::Result<()> {
        Ok(())
    }
}

// Count on the script thread, without allocating a serialized project.
pub(super) fn estimate(p: &Project, result: &Value, preview: &Preview) -> usize {
    let mut n = Counter(0);
    if serde_json::to_writer(&mut n, p).is_err() || serde_json::to_writer(&mut n, result).is_err() {
        return usize::MAX;
    }
    let rows = preview
        .changes
        .iter()
        .map(|c| c.before.len() + c.after.len())
        .sum::<usize>();
    n.0.saturating_mul(2).saturating_add(rows)
}

struct Entry {
    token: Uuid,
    id: Uuid,
    revision: u64,
    created: Instant,
    candidate: Candidate,
    preview: Preview,
}
#[derive(Default)]
pub(in crate::agent_bridge) struct Cache(VecDeque<Entry>);
impl Cache {
    pub(in crate::agent_bridge) fn forget(&mut self, id: Uuid) {
        self.0.retain(|v| v.id != id);
    }
    pub(in crate::agent_bridge) fn prune(&mut self) {
        self.0.retain(|v| v.created.elapsed() < TTL);
    }
    pub(super) fn baseline(&mut self, e: &Editor) -> Option<Arc<Project>> {
        self.prune();
        self.0
            .retain(|v| v.id != e.project_id || v.revision == e.revision);
        self.0
            .iter()
            .find(|v| v.id == e.project_id && *v.candidate.original == e.project)
            .map(|v| v.candidate.original.clone())
    }
    pub(super) fn insert(
        &mut self,
        e: &Editor,
        candidate: Candidate,
        preview: Preview,
    ) -> Option<Uuid> {
        if candidate.cost > LIMIT {
            return None;
        }
        self.prune();
        while self.0.len() >= MAX
            || self.0.iter().map(|v| v.candidate.cost).sum::<usize>() > LIMIT - candidate.cost
        {
            self.0.pop_front();
        }
        let token = Uuid::new_v4();
        self.0.push_back(Entry {
            token,
            id: e.project_id,
            revision: e.revision,
            created: Instant::now(),
            candidate,
            preview,
        });
        Some(token)
    }
    fn find(&mut self, token: &str, e: &Editor, s: &Runtime) -> Result<usize> {
        self.prune();
        let id = Uuid::parse_str(token).map_err(|_| GONE)?;
        let index = self
            .0
            .iter()
            .position(|v| v.token == id && v.id == e.project_id)
            .ok_or(GONE)?;
        let item = &self.0[index];
        if item.revision != e.revision
            || !item.candidate.matches(e)
            || !item.candidate.resources_match(s)
        {
            self.0.remove(index);
            return Err(STALE);
        }
        Ok(index)
    }
    pub(super) fn take(
        &mut self,
        token: &str,
        e: &Editor,
        s: &Runtime,
    ) -> Result<(Candidate, Preview)> {
        let i = self.find(token, e, s)?;
        let entry = self.0.remove(i).ok_or(GONE)?;
        Ok((entry.candidate, entry.preview))
    }
    pub(super) fn audition(
        &mut self,
        token: &str,
        e: &Editor,
        s: &Runtime,
    ) -> Result<(Project, Uuid)> {
        let i = self.find(token, e, s)?;
        let entry = &self.0[i];
        Ok((entry.candidate.project.clone(), entry.candidate.preview_id))
    }
}
