//! Session-scoped audio previews. The file bridge carries metadata only.
mod levels;
use super::{
    BUSY, Call, EXPIRED, Editor, Failure, INVALID, MISSING, Request, Result, Runtime, STALE, Value,
    actions, capabilities, json, transport,
};
use crate::{
    model::Project,
    synthesis::{
        audio::{pcm16, preview_header},
        runtime::{MixStamp, RangeError, RangeMix},
    },
};
use levels::Levels;
use std::{
    collections::VecDeque,
    fs::File,
    io::{Read, Seek, Write},
    ops::Range,
    path::{Path, PathBuf},
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
        mpsc,
    },
    time::{Duration, Instant},
};
use tempfile::TempPath;

const RATE: usize = 48_000;
impl super::Bridge {
    pub(crate) fn audio_target(&self) -> Option<uuid::Uuid> {
        self.audio.target()
    }
    pub(crate) fn poll_audio(&mut self, e: &Editor, s: &Runtime) {
        self.audio.poll(e, s);
    }
}
const CACHE_BYTES: u64 = 512 * 1024 * 1024;
const CACHE_FILES: usize = 256;
pub(super) const DISABLED: Failure = Failure(
    "AUDIO_DISABLED",
    "Enable audio clip access in Settings > Experimental > Automation first",
);
const FAILED: Failure = Failure(
    "AUDIO_FAILED",
    "Cannot render the selected sources. Check the singer, instrument, backing audio and effects.",
);
const STORAGE: Failure = Failure("AUDIO_CACHE_ERROR", "Cannot access the private audio cache");
const CANCEL: Failure = Failure("AUDIO_CANCELLED", "Audio request cancelled");

#[derive(PartialEq, Debug, Clone)]
struct Clip {
    revision: String,
    track: Option<u64>,
    frames: Range<usize>,
    requested: Range<usize>,
    preview_id: Option<uuid::Uuid>,
    bytes: u64,
    mode: String,
}
impl Clip {
    fn parse(args: &Value, project: &Project, revision: String) -> Result<Self> {
        if args["revision"].as_str().is_some_and(|r| r != revision) {
            return Err(STALE);
        }
        let mode = args["mode"].as_str().ok_or(INVALID)?;
        let track = match (mode, args["trackIndex"].as_u64()) {
            ("mix", None) => None,
            ("instrument" | "vocal" | "dry", Some(index)) => {
                let t = project
                    .tracks
                    .get(index.checked_sub(1).ok_or(INVALID)? as usize)
                    .ok_or(MISSING)?;
                if t.is_instrumental() || t.is_instrument() != (mode == "instrument") {
                    return Err(Failure(
                        "WRONG_TRACK_TYPE",
                        "Use instrument for a virtual instrument, vocal or dry for a singer, mix for all audible tracks",
                    ));
                }
                Some(t.id)
            }
            _ => {
                return Err(Failure(
                    "INVALID_ARGUMENT",
                    "Specify trackIndex for vocal, dry and instrument. Omit it for mix.",
                ));
            }
        };
        let (start, end) = match (
            args["startBar"].as_i64(),
            args["endBar"].as_i64(),
            args["startSeconds"].as_f64(),
            args["endSeconds"].as_f64(),
        ) {
            (Some(a), Some(b), None, None) if a >= 1 && a < b && b <= i64::from(i32::MAX) => {
                let seconds = |bar: i64| {
                    project
                        .time
                        .seconds_at(project.time.bar_position((bar - 1) as i32))
                };
                (seconds(a), seconds(b))
            }
            (None, None, Some(a), Some(b)) if a >= 0. && a < b => (a, b),
            _ => {
                return Err(Failure(
                    "INVALID_RANGE",
                    "Provide increasing startBar/endBar OR startSeconds/endSeconds, end exclusive",
                ));
            }
        };
        let first = (start * RATE as f64).round() as usize;
        let last = (end * RATE as f64).round() as usize;
        if end * RATE as f64 >= usize::MAX as f64 {
            return Err(INVALID);
        }
        if !start.is_finite() || !end.is_finite() || last <= first {
            return Err(Failure("INVALID_RANGE", "Empty timeline range"));
        }
        let pad = args["paddingMs"].as_u64().unwrap_or_default() as usize * (RATE / 1000);
        let frames = first.saturating_sub(pad)..last.checked_add(pad).ok_or(INVALID)?;
        let bytes = wave_size(frames.len() as u64).ok_or(INVALID)?;
        Ok(Self {
            bytes,
            requested: first..last,
            preview_id: None,
            revision,
            track,
            frames,
            mode: mode.to_owned(),
        })
    }
}

fn wave_size(frames: u64) -> Option<u64> {
    let header = preview_header(frames)?;
    frames.checked_mul(4)?.checked_add(header.len() as u64)
}

#[derive(Clone)]
struct Artifact {
    file: Arc<TempPath>,
    digest: String,
    levels: Levels,
    range: Option<Levels>,
}
struct Entry {
    clip: Clip,
    stamp: MixStamp,
    artifact: Artifact,
}
struct Job {
    waited: Duration,
    stamp: MixStamp,
    rx: mpsc::Receiver<Result<(Artifact, bool)>>,
}
#[derive(Default)]
pub(super) struct Session {
    cache: VecDeque<Entry>,
    tickets: VecDeque<Ticket>,
}

fn directory() -> Result<PathBuf> {
    let root = crate::platform::settings_directory().map_err(|_| STORAGE)?;
    if !root.is_absolute() {
        return Err(STORAGE);
    }
    Ok(root.join("AgentCache"))
}

// Even an invalid bridge response cannot direct the MCP reader to an arbitrary path.
fn read_checked(path: &Path, frames: u64, digest: &str, cancel: &AtomicBool) -> Result<File> {
    let len = wave_size(frames).ok_or(STORAGE)?;
    if transport::plain(path, false).map_err(|_| STORAGE)?.len() != len {
        return Err(STORAGE);
    }
    let mut file = File::open(path).map_err(|_| STORAGE)?;
    let header = preview_header(frames).ok_or(STORAGE)?;
    let mut buf = vec![0; 128 * 1024];
    let mut hash = blake3::Hasher::new();
    let mut left = len;
    while left > 0 {
        if cancel.load(Ordering::Acquire) {
            return Err(CANCEL);
        }
        let n = left.min(buf.len() as u64) as usize;
        file.read_exact(&mut buf[..n]).map_err(|_| STORAGE)?;
        if left == len && !buf[..n].starts_with(&header) {
            return Err(STORAGE);
        }
        hash.update(&buf[..n]);
        left -= n as u64;
    }
    if hash.finalize().to_hex().as_str() != digest {
        return Err(STORAGE);
    }
    file.rewind().map_err(|_| STORAGE)?;
    Ok(file)
}
pub(super) fn read_inline(result: &Value, cancel: &AtomicBool) -> Result<std::io::Take<File>> {
    let id = result["audioId"]
        .as_str()
        .filter(|id| id.len() == 24 && id.bytes().all(|b| b.is_ascii_alphanumeric()))
        .ok_or(STORAGE)?;
    let dir = directory()?;
    transport::plain(&dir, true).map_err(|_| STORAGE)?;
    let path = dir.join(format!("mew-{id}.wav"));
    let frames = result["frames"]
        .as_u64()
        .filter(|&v| v > 0)
        .ok_or(STORAGE)?;
    read_checked(
        &path,
        frames,
        result["digest"].as_str().ok_or(STORAGE)?,
        cancel,
    )
    .map(|file| file.take(wave_size(frames).unwrap()))
}

fn render(
    mix: RangeMix,
    hit: Option<Artifact>,
    clip: &Clip,
    cancel: &AtomicBool,
) -> Result<(Artifact, bool)> {
    let frames = clip.frames.len() as u64;
    let dir = directory()?;
    transport::private_dir(&dir).map_err(|_| STORAGE)?;
    if cancel.load(Ordering::Acquire) {
        return Err(CANCEL);
    }
    if let Some(hit) = hit
        && read_checked(&hit.file, frames, &hit.digest, cancel).is_ok()
    {
        return Ok((hit, true));
    }
    let header = preview_header(frames).ok_or(STORAGE)?;
    let mut file = tempfile::Builder::new()
        .prefix("mew-")
        .rand_bytes(24)
        .suffix(".wav")
        .tempfile_in(dir)
        .map_err(|_| STORAGE)?;
    let mut hash = blake3::Hasher::new();
    file.write_all(&header).map_err(|_| STORAGE)?;
    hash.update(&header);
    let mut block = Vec::new();
    let mut levels = Levels::default();
    let mut range = (clip.frames != clip.requested).then(Levels::default);
    let mut cursor = clip.frames.start;
    mix.stream(|samples| {
        if cancel.load(Ordering::Acquire) {
            return Err(CANCEL);
        }
        block.clear();
        block.reserve(samples.len() * 2);
        for (i, &sample) in samples.iter().enumerate() {
            if !sample.is_finite() {
                return Err(FAILED);
            }
            let pcm = pcm16(sample);
            levels.push(i % 2, sample, pcm);
            if let Some(stats) = &mut range
                && clip.requested.contains(&cursor)
            {
                stats.push(i % 2, sample, pcm);
            }
            cursor += i % 2;
            block.extend_from_slice(&pcm);
        }
        file.write_all(&block).map_err(|_| STORAGE)?;
        hash.update(&block);
        Ok(())
    })?;
    if file.as_file().metadata().map_err(|_| STORAGE)?.len() != wave_size(frames).ok_or(STORAGE)? {
        return Err(STORAGE);
    }
    Ok((
        Artifact {
            file: Arc::new(file.into_temp_path()),
            digest: hash.finalize().to_hex().to_string(),
            levels,
            range,
        },
        false,
    ))
}

const NO_AUDIO: Failure = Failure(
    "NO_AUDIO",
    "No audible sources in this range. Check timing, mute and solo.",
);
const PENDING: Failure = Failure(
    "AUDIO_PENDING",
    "Requested audio is not ready. Check range status or increase waitMs.",
);
const FALLBACK: Duration = Duration::from_millis(150);

fn range_info(error: &RangeError, clip: &Clip) -> Value {
    let (state, reason, windows) = match error {
        RangeError::Pending => (
            "pending",
            "synchronizing",
            std::slice::from_ref(&clip.frames),
        ),
        RangeError::Waiting(reason, ranges) => ("pending", *reason, ranges.as_slice()),
        RangeError::Empty => ("empty", "noAudibleSources", &[][..]),
        RangeError::Failed => ("failed", "sourceError", &[][..]),
    };
    let intervals: Vec<_> = windows
        .iter()
        .take(128)
        .map(|r| [r.start as f64 / RATE as f64, r.end as f64 / RATE as f64])
        .collect();
    json!({"state":state,"reason":reason,"pendingRanges":intervals,"truncated":windows.len()>128})
}

pub(super) fn status(q: &Request, e: &Editor, s: &Runtime) -> Result<Value> {
    let stats = s.stats;
    let mut result = json!({"busy":s.is_busy(),"synthesizing":s.is_synthesizing(),"loading":s.is_loading(),
        "projectError":s.project_error().is_some(),"hasAudio":s.has_audio(),
        "jobs":{"queued":stats.queued,"running":stats.running,"ready":stats.ready,"failed":stats.failed}});
    if q.args
        .as_object()
        .is_some_and(|o| o.keys().any(|k| k != "revision"))
    {
        let revision = actions::revision(e);
        let mut info = if e.is_editing() {
            json!({"state":"pending","reason":"editing","pendingRanges":[]})
        } else {
            let clip = Clip::parse(&q.args, &e.project, revision.clone())?;
            match s.audio_range(
                &e.project,
                e.revision,
                clip.track,
                clip.mode == "dry",
                clip.frames.clone(),
            ) {
                Ok(_) => json!({"state":"ready","reason":null,"pendingRanges":[]}),
                Err(err) => range_info(&err, &clip),
            }
        };
        info["revision"] = json!(revision);
        result["range"] = info;
    }
    Ok(result)
}

type Generation = (u64, u64, u64, bool, bool, bool, usize);
struct Audition {
    project: Project,
    id: uuid::Uuid,
    runtime: Option<Box<Runtime>>,
    full_track: bool,
}
struct Ticket {
    call: Call,
    project_id: uuid::Uuid,
    revision: u64,
    start: Instant,
    wait: Duration,
    next_check: Instant,
    generation: Option<Generation>,
    clip: Option<Clip>,
    audition: Option<Box<Audition>>,
    job: Option<Job>,
}

impl Ticket {
    fn reject(self, err: Failure, detail: Value) {
        let q = &self.call.request;
        let mut response = super::error(&q.id, &q.session_id, err);
        response["error"]["waitedMs"] = json!(self.start.elapsed().as_millis());
        response["error"]["effectiveWaitMs"] = json!(self.wait.as_millis());
        if !detail.is_null() {
            response["error"]["range"] = detail;
        }
        let _ = self.call.reply.send(response);
    }

    fn poll(
        &mut self,
        e: &Editor,
        source: &Runtime,
        cache: &VecDeque<Entry>,
        checked: &mut Vec<(Clip, Generation)>,
    ) -> std::result::Result<Option<(Artifact, bool)>, (Failure, Value)> {
        let q = &self.call.request;
        if !q.live() {
            return Err((EXPIRED, Value::Null));
        }
        if e.project_id != self.project_id || e.revision != self.revision {
            return Err((STALE, Value::Null));
        }
        let left = self.wait.saturating_sub(self.start.elapsed());
        if e.is_editing() {
            self.generation = None;
            if left.is_zero() {
                return Err((BUSY, Value::Null));
            }
            source.schedule_range_check(left.min(FALLBACK));
            return Ok(None);
        }
        if let Some(job) = &self.job {
            return match job.rx.try_recv() {
                Ok(Ok(data)) => Ok(Some(data)),
                Err(mpsc::TryRecvError::Empty) => Ok(None),
                Ok(Err(err)) => Err((err, Value::Null)),
                Err(_) => Err((FAILED, Value::Null)),
            };
        }
        if self.clip.is_none() {
            let project = self.audition.as_ref().map_or(&e.project, |a| &a.project);
            let mut clip = Clip::parse(&q.args, project, actions::revision(e))
                .map_err(|err| (err, Value::Null))?;
            clip.preview_id = self.audition.as_ref().map(|a| a.id);
            self.clip = Some(clip);
        }
        let clip = self.clip.as_ref().unwrap();
        let (runtime, project) = if let Some(trial) = &mut self.audition {
            if trial.runtime.is_none() {
                if source.library.is_scanning() || source.library.scanning_dictionaries() {
                    if left.is_zero() {
                        return Err((PENDING, json!({"state":"pending","reason":"library"})));
                    }
                    source.schedule_range_check(left.min(FALLBACK));
                    return Ok(None);
                }
                let seconds =
                    clip.frames.start as f64 / RATE as f64..clip.frames.end as f64 / RATE as f64;
                let (runtime, full) = source
                    .audition_runtime(
                        &mut trial.project,
                        clip.track.ok_or((INVALID, Value::Null))?,
                        clip.mode == "dry",
                        seconds,
                    )
                    .map_err(|err| (NO_AUDIO, range_info(&err, clip)))?;
                trial.full_track = full;
                trial.runtime = Some(runtime);
            }
            let runtime = trial.runtime.as_mut().unwrap();
            if !runtime.compatible_with(source) {
                return Err((STALE, Value::Null));
            }
            runtime.poll_audition(&trial.project, self.revision);
            (&**runtime, &trial.project)
        } else {
            (source, &e.project)
        };
        let generation = runtime.range_generation();
        if self.generation == Some(generation)
            && !left.is_zero()
            && Instant::now() < self.next_check
        {
            return Ok(None);
        }
        // Share a pending probe between identical waits in this event cycle.
        // Each caller retains its own deadline, cancellation and delivery.
        if !left.is_zero() && checked.iter().any(|(c, g)| c == clip && *g == generation) {
            self.generation = Some(generation);
            self.next_check = Instant::now() + left.min(FALLBACK);
            source.schedule_range_check(left.min(FALLBACK));
            return Ok(None);
        }
        let mix = match runtime.audio_range(
            project,
            self.revision,
            clip.track,
            clip.mode == "dry",
            clip.frames.clone(),
        ) {
            Ok(mix) => mix,
            Err(err) => {
                let failure = match err {
                    RangeError::Failed => FAILED,
                    RangeError::Empty => NO_AUDIO,
                    _ if left.is_zero() => PENDING,
                    _ => {
                        checked.push((clip.clone(), generation));
                        self.generation = Some(generation);
                        let after = left.min(FALLBACK);
                        self.next_check = Instant::now() + after;
                        source.schedule_range_check(after);
                        return Ok(None);
                    }
                };
                return Err((failure, range_info(&err, clip)));
            }
        };
        let hit = cache
            .iter()
            .find(|entry| entry.clip == *clip && mix.matches(&entry.stamp))
            .map(|entry| entry.artifact.clone());
        let stamp = mix.stamp();
        let waited = self.start.elapsed();
        let (tx, rx) = mpsc::sync_channel(1);
        let render_clip = clip.clone();
        let stop = q.cancelled.clone();
        std::thread::Builder::new()
            .name("agent-audio".into())
            .spawn(move || {
                let _ = tx.send(render(mix, hit, &render_clip, &stop));
            })
            .map_err(|_| (FAILED, Value::Null))?;
        // The frozen mix now owns the only PCM needed by the encoder.
        if let Some(trial) = &mut self.audition {
            trial.runtime = None;
        }
        self.job = Some(Job { stamp, rx, waited });
        Ok(None)
    }
}

fn wait_budget(q: &Request, preview: bool) -> Duration {
    let requested = q.args["waitMs"]
        .as_u64()
        .unwrap_or(if preview { 30000 } else { 0 });
    let remaining = q
        .deadline_epoch_ms
        .saturating_sub(super::now())
        .saturating_sub(5000);
    Duration::from_millis(requested.min(30000).min(remaining))
}

impl Session {
    pub(super) fn target(&self) -> Option<uuid::Uuid> {
        self.tickets.front().map(|t| t.project_id)
    }
    pub(super) fn forget_project(&mut self, id: uuid::Uuid) {
        let prefix = format!("{id}:");
        self.cache
            .retain(|entry| !entry.clip.revision.starts_with(&prefix));
        if self.target() == Some(id) {
            self.cancel_jobs();
        }
    }
    pub fn reset(&mut self) {
        self.cache.clear();
        self.cancel_jobs();
    }
    fn cancel_jobs(&mut self) {
        for ticket in self.tickets.drain(..) {
            ticket.call.request.cancelled.store(true, Ordering::Release);
            ticket.call.reject(CANCEL);
        }
    }
    pub fn start(&mut self, call: Call, e: &Editor, s: &Runtime, enabled: bool) {
        if !enabled {
            call.reject(DISABLED);
            return;
        }
        self.enqueue(call, e, s, None)
    }
    pub fn audition(
        &mut self,
        call: Call,
        e: &Editor,
        s: &Runtime,
        (project, id): (Project, uuid::Uuid),
    ) {
        let trial = Audition {
            project,
            id,
            runtime: None,
            full_track: false,
        };
        self.enqueue(call, e, s, Some(Box::new(trial)))
    }
    fn enqueue(&mut self, call: Call, e: &Editor, s: &Runtime, audition: Option<Box<Audition>>) {
        let q = &call.request;
        if !q.live() {
            call.reject(EXPIRED);
            return;
        }
        if let Err(err) = capabilities::validate(q) {
            call.reject(err);
            return;
        }
        if q.expected_revision.is_some() || q.target.is_some() || q.expected_effect.is_some() {
            call.reject(INVALID);
            return;
        }
        if q.args["revision"]
            .as_str()
            .is_some_and(|v| v != actions::revision(e))
        {
            call.reject(STALE);
            return;
        }
        if self.tickets.len() >= 4
            || self.target().is_some_and(|id| id != e.project_id)
            || audition.is_some() && self.tickets.iter().any(|t| t.audition.is_some())
        {
            call.reject(Failure(
                "BUSY",
                "Audio jobs are already running. Wait for completion.",
            ));
            return;
        }
        let start = Instant::now();
        let wait = wait_budget(q, audition.is_some());
        self.tickets.push_back(Ticket {
            call,
            project_id: e.project_id,
            revision: e.revision,
            start,
            wait,
            next_check: start,
            generation: None,
            clip: None,
            audition,
            job: None,
        });
        self.poll(e, s);
    }
    pub fn poll(&mut self, e: &Editor, s: &Runtime) {
        if self.target() != Some(e.project_id) {
            return;
        }
        let mut checked = Vec::new();
        for _ in 0..self.tickets.len() {
            let mut ticket = self.tickets.pop_front().unwrap();
            match ticket.poll(e, s, &self.cache, &mut checked) {
                Ok(None) => self.tickets.push_back(ticket),
                Ok(Some((artifact, cached))) => self.deliver(ticket, artifact, cached),
                Err((err, detail)) => {
                    ticket.call.request.cancelled.store(true, Ordering::Release);
                    ticket.reject(err, detail);
                }
            }
        }
    }
    fn deliver(&mut self, ticket: Ticket, artifact: Artifact, cached: bool) {
        let job = ticket.job.unwrap();
        let clip = ticket.clip.unwrap();
        let q = &ticket.call.request;
        let Artifact {
            file,
            digest,
            levels,
            range,
        } = &artifact;
        let delivery = q.args["delivery"].as_str().unwrap_or("file");
        let Some(id) = file
            .file_stem()
            .and_then(|v| v.to_str())
            .and_then(|v| v.strip_prefix("mew-"))
        else {
            ticket.call.reject(STORAGE);
            return;
        };
        let seconds = |frame: usize| frame as f64 / RATE as f64;
        let mut result = json!({"audioId":id,"digest":digest,"cached":cached,"delivery":delivery,"mode":clip.mode,
            "format":"wav","sampleRate":RATE,"channels":2,"bitDepth":16,"frames":clip.frames.len(),"duration":seconds(clip.frames.len()),
            "startSeconds":seconds(clip.frames.start),"endSeconds":seconds(clip.frames.end),"revision":clip.revision});
        result["waitedMs"] = json!(job.waited.as_millis());
        result["effectiveWaitMs"] = json!(ticket.wait.as_millis());
        if let Some(trial) = ticket.audition {
            result["previewId"] = json!(trial.id.to_string());
            result["baseRevision"] = json!(clip.revision);
            result["fullTrackContext"] = json!(trial.full_track);
        }
        result
            .as_object_mut()
            .unwrap()
            .extend(levels.json().as_object().unwrap().clone());
        if let Some(stats) = range {
            let mut value = stats.json();
            value["startSeconds"] = json!(seconds(clip.requested.start));
            value["endSeconds"] = json!(seconds(clip.requested.end));
            result["rangeStats"] = value;
        }
        if let Some(t) = q.args.get("trackIndex") {
            result["trackIndex"] = t.clone()
        }
        if delivery == "file" {
            let Some(path) = file.to_str() else {
                ticket.call.reject(STORAGE);
                return;
            };
            result["path"] = json!(path);
        }
        let response = json!({"protocolVersion":3,"sessionId":q.session_id,"id":q.id,"ok":true,"projectId":ticket.project_id.to_string(),"revision":clip.revision,"result":result});
        // Keep the previous path alive during reads, even if a request is cancelled.
        self.cache
            .retain(|entry| !Arc::ptr_eq(&entry.artifact.file, file));
        self.cache.push_back(Entry {
            clip,
            stamp: job.stamp,
            artifact,
        });
        // Never evict the file we are about to return, even for a single
        // clip larger than the rolling cache budget.
        let mut total = self
            .cache
            .iter()
            .map(|e| u128::from(e.clip.bytes))
            .sum::<u128>();
        while self.cache.len() > 1
            && (total > u128::from(CACHE_BYTES) || self.cache.len() > CACHE_FILES)
        {
            total -= u128::from(self.cache.pop_front().unwrap().clip.bytes);
        }
        let _ = ticket.call.reply.send(response);
    }
}
