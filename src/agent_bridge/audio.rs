//! Session-scoped audio previews. The file bridge carries metadata only.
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
};
use tempfile::TempPath;

const RATE: usize = 48_000;
const CACHE_BYTES: u64 = 512 * 1024 * 1024;
const CACHE_FILES: usize = 256;
const DISABLED: Failure = Failure(
    "AUDIO_DISABLED",
    "Enable audio clip access in Settings > Experimental > Automation first",
);
const FAILED: Failure = Failure(
    "AUDIO_FAILED",
    "Cannot render the selected sources. Check the singer, instrument, backing audio and effects.",
);
const STORAGE: Failure = Failure("AUDIO_CACHE_ERROR", "Cannot access the private audio cache");
const CANCEL: Failure = Failure("AUDIO_CANCELLED", "Audio request cancelled");

#[derive(PartialEq, Debug)]
struct Clip {
    revision: String,
    track: Option<u64>,
    frames: Range<usize>,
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

struct Entry {
    clip: Clip,
    stamp: MixStamp,
    file: Arc<TempPath>,
    digest: String,
}
struct Job {
    call: Call,
    clip: Clip,
    stamp: MixStamp,
    cancel: Arc<AtomicBool>,
    rx: mpsc::Receiver<Result<(Arc<TempPath>, String, bool)>>,
}
#[derive(Default)]
pub(super) struct Session {
    cache: VecDeque<Entry>,
    running: Option<Job>,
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
    hit: Option<(Arc<TempPath>, String)>,
    frames: u64,
    cancel: &AtomicBool,
) -> Result<(Arc<TempPath>, String, bool)> {
    let dir = directory()?;
    transport::private_dir(&dir).map_err(|_| STORAGE)?;
    if cancel.load(Ordering::Acquire) {
        return Err(CANCEL);
    }
    if let Some((file, digest)) = hit
        && read_checked(&file, frames, &digest, cancel).is_ok()
    {
        return Ok((file, digest, true));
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
    mix.stream(|samples| {
        if cancel.load(Ordering::Acquire) {
            return Err(CANCEL);
        }
        block.clear();
        block.reserve(samples.len() * 2);
        for &sample in samples {
            if !sample.is_finite() {
                return Err(FAILED);
            }
            block.extend_from_slice(&pcm16(sample));
        }
        file.write_all(&block).map_err(|_| STORAGE)?;
        hash.update(&block);
        Ok(())
    })?;
    if file.as_file().metadata().map_err(|_| STORAGE)?.len() != wave_size(frames).ok_or(STORAGE)? {
        return Err(STORAGE);
    }
    Ok((
        Arc::new(file.into_temp_path()),
        hash.finalize().to_hex().to_string(),
        false,
    ))
}

fn prepare(q: &Request, e: &Editor, s: &Runtime, enabled: bool) -> Result<(Clip, RangeMix)> {
    if !q.live() {
        return Err(EXPIRED);
    }
    if !enabled {
        return Err(DISABLED);
    }
    capabilities::validate(q)?;
    if q.expected_revision.is_some() || q.target.is_some() || q.expected_effect.is_some() {
        return Err(INVALID);
    }
    if e.is_editing() {
        return Err(BUSY);
    }
    let clip = Clip::parse(&q.args, &e.project, actions::revision(e))?;
    let mix = s
        .audio_range(
            &e.project,
            e.revision,
            clip.track,
            clip.mode == "dry",
            clip.frames.clone(),
        )
        .map_err(|err| match err {
            RangeError::Pending => Failure(
                "AUDIO_PENDING",
                "Requested audio is not ready. Check synthesis status before retrying.",
            ),
            RangeError::Failed => FAILED,
            RangeError::Empty => Failure(
                "NO_AUDIO",
                "No audible sources in this range. Check timing, mute and solo.",
            ),
        })?;
    Ok((clip, mix))
}

impl Session {
    pub(super) fn running(&self) -> bool {
        self.running.is_some()
    }
    pub(super) fn forget_project(&mut self, id: uuid::Uuid) {
        let prefix = format!("{id}:");
        self.cache
            .retain(|entry| !entry.clip.revision.starts_with(&prefix));
        if self
            .running
            .as_ref()
            .is_some_and(|job| job.clip.revision.starts_with(&prefix))
        {
            self.cancel_job();
        }
    }
    pub fn reset(&mut self) {
        self.cache.clear();
        self.cancel_job();
    }
    fn cancel_job(&mut self) {
        if let Some(job) = self.running.take() {
            job.cancel.store(true, Ordering::Release);
            job.call.reject(CANCEL);
        }
    }
    pub fn start(&mut self, call: Call, e: &Editor, s: &Runtime, enabled: bool) {
        let (clip, mix) = match prepare(&call.request, e, s, enabled) {
            Ok(v) => v,
            Err(err) => {
                call.reject(err);
                return;
            }
        };
        let hit = self
            .cache
            .iter()
            .find(|entry| entry.clip == clip && mix.matches(&entry.stamp))
            .map(|entry| (Arc::clone(&entry.file), entry.digest.clone()));
        let frames = clip.frames.len() as u64;
        let stamp = mix.stamp();
        let cancel = call.request.cancelled.clone();
        let stop = cancel.clone();
        let (tx, rx) = mpsc::sync_channel(1);
        if std::thread::Builder::new()
            .name("agent-audio".into())
            .spawn(move || {
                let _ = tx.send(render(mix, hit, frames, &stop));
            })
            .is_err()
        {
            call.reject(FAILED);
            return;
        }
        self.running = Some(Job {
            call,
            clip,
            stamp,
            cancel,
            rx,
        });
    }
    pub fn poll(&mut self, e: &Editor) -> bool {
        let Some(job) = self.running.take() else {
            return false;
        };
        let q = &job.call.request;
        let err = if !q.live() {
            Some(EXPIRED)
        } else if job.clip.revision != actions::revision(e) {
            Some(STALE)
        } else if e.is_editing() {
            Some(BUSY)
        } else {
            None
        };
        if let Some(err) = err {
            job.cancel.store(true, Ordering::Release);
            job.call.reject(err);
            return true;
        }
        let (file, digest, cached) = match job.rx.try_recv() {
            Err(mpsc::TryRecvError::Empty) => {
                self.running = Some(job);
                return true;
            }
            Err(_) => {
                job.call.reject(FAILED);
                return true;
            }
            Ok(Err(err)) => {
                job.call.reject(err);
                return true;
            }
            Ok(Ok(data)) => data,
        };
        let clip = job.clip;
        let delivery = q.args["delivery"].as_str().unwrap_or("file");
        let Some(id) = file
            .file_stem()
            .and_then(|v| v.to_str())
            .and_then(|v| v.strip_prefix("mew-"))
        else {
            job.call.reject(STORAGE);
            return true;
        };
        let seconds = |frame: usize| frame as f64 / RATE as f64;
        let mut result = json!({"audioId":id,"digest":digest,"cached":cached,"delivery":delivery,"mode":clip.mode,
            "format":"wav","sampleRate":RATE,"channels":2,"bitDepth":16,"frames":clip.frames.len(),"duration":seconds(clip.frames.len()),
            "startSeconds":seconds(clip.frames.start),"endSeconds":seconds(clip.frames.end),"revision":clip.revision});
        if let Some(t) = q.args.get("trackIndex") {
            result["trackIndex"] = t.clone()
        }
        if delivery == "file" {
            let Some(path) = file.to_str() else {
                job.call.reject(STORAGE);
                return true;
            };
            result["path"] = json!(path);
        }
        let response = json!({"protocolVersion":3,"sessionId":q.session_id,"id":q.id,"ok":true,"projectId":e.project_id.to_string(),"revision":clip.revision,"result":result});
        // Keep the previous path alive during reads, even if a request is cancelled.
        self.cache.retain(|entry| !Arc::ptr_eq(&entry.file, &file));
        self.cache.push_back(Entry {
            clip,
            stamp: job.stamp,
            file,
            digest,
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
        let _ = job.call.reply.send(response);
        true
    }
}
