//! Per-profile standalone instance. File associations work even when the
//! optional agent bridge is disabled. Only absolute file paths can be forwarded.
use super::App;
use crate::agent_bridge::transport::{plain, private_dir, publish};
use std::{
    collections::VecDeque,
    fs::{self, File, OpenOptions},
    io::{self, Read},
    path::{Path, PathBuf},
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
        mpsc,
    },
    thread,
    time::{Duration, SystemTime},
};
use uuid::Uuid;

pub struct Owner {
    lock: File,
    root: PathBuf,
}
pub(super) struct Primary {
    _lock: File,
    rx: mpsc::Receiver<Vec<PathBuf>>,
    stop: Arc<AtomicBool>,
    thread: Option<thread::JoinHandle<()>>,
}

pub fn claim(paths: &[PathBuf]) -> io::Result<Option<Owner>> {
    let root = crate::platform::settings_directory().map_err(io::Error::other)?;
    if !root.is_absolute() {
        return Err(io::Error::other(crate::i18n::t("Expected absolute settings directory")));
    }
    fs::create_dir_all(&root)?;
    claim_in(root.join("standalone"), paths)
}

fn claim_in(root: PathBuf, paths: &[PathBuf]) -> io::Result<Option<Owner>> {
    private_dir(&root)?;
    let key = root.join("window.lock");
    if key.try_exists()? {
        plain(&key, false)?;
    }
    let lock = OpenOptions::new()
        .create(true)
        .truncate(false)
        .read(true)
        .write(true)
        .open(key)?;
    match lock.try_lock() {
        Ok(()) => Ok(Some(Owner { lock, root })),
        Err(fs::TryLockError::WouldBlock) => {
            let files = paths
                .iter()
                .map(std::path::absolute)
                .collect::<io::Result<Vec<_>>>()?;
            let message = serde_json::to_value(files)?;
            publish(&root.join(format!("{}.open", Uuid::new_v4())), &message)?;
            Ok(None)
        }
        Err(fs::TryLockError::Error(e)) => Err(e),
    }
}

fn take(path: &Path) -> Option<Vec<PathBuf>> {
    let metadata = plain(path, false).ok()?;
    if metadata.len() > 256 * 1024
        || SystemTime::now()
            .duration_since(metadata.modified().ok()?)
            .unwrap_or_default()
            > Duration::from_secs(120)
    {
        return None;
    }
    let mut bytes = Vec::new();
    File::open(path)
        .ok()?
        .take(256 * 1024 + 1)
        .read_to_end(&mut bytes)
        .ok()?;
    let paths: Vec<PathBuf> = serde_json::from_slice(&bytes).ok()?;
    paths.iter().all(|p| p.is_absolute()).then_some(paths)
}

impl App {
    pub fn attach_instance(
        &mut self,
        owner: Owner,
        extra: impl IntoIterator<Item = PathBuf>,
    ) -> io::Result<()> {
        let (tx, rx) = mpsc::channel();
        let stop = Arc::new(AtomicBool::new(false));
        let cancelled = stop.clone();
        let ctx = self.context.clone();
        let worker = thread::Builder::new()
            .name("project-open-inbox".into())
            .spawn(move || {
                while !cancelled.load(Ordering::Acquire) {
                    if let Ok(entries) = fs::read_dir(&owner.root) {
                        for path in entries.flatten().map(|e| e.path()).filter(|p| {
                            p.extension().is_some_and(|e| e == "open")
                                && p.file_stem()
                                    .and_then(|s| s.to_str())
                                    .is_some_and(|s| Uuid::parse_str(s).is_ok())
                        }) {
                            let message = take(&path);
                            if fs::remove_file(path).is_ok()
                                && let Some(paths) = message
                            {
                                if tx.send(paths).is_err() {
                                    return;
                                }
                                ctx.request_repaint();
                            }
                        }
                    }
                    thread::park_timeout(Duration::from_millis(200));
                }
            })?;
        self.tabs.instance = Some(Primary {
            _lock: owner.lock,
            rx,
            stop,
            thread: Some(worker),
        });
        self.tabs.incoming.extend(extra);
        Ok(())
    }
}
impl Primary {
    pub(super) fn poll(&mut self, queue: &mut VecDeque<PathBuf>) -> bool {
        let mut focus = false;
        for paths in self.rx.try_iter() {
            queue.extend(paths);
            focus = true;
        }
        focus
    }
}
impl Drop for Primary {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Release);
        if let Some(thread) = self.thread.take() {
            thread.thread().unpark();
            let _ = thread.join();
        }
    }
}
