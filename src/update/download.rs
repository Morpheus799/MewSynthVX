//! A release digest identifies the bytes, even when a tag is re-published.
//! A partial file is never handed to the installer or shown as a finished ZIP.
use super::release::{self, Update};
use crate::{
    agent_bridge::transport::{plain, private_dir},
    i18n::t,
};
use anyhow::{Result, bail, ensure};
use reqwest::{
    StatusCode,
    blocking::Client,
    header::{CONTENT_RANGE, RANGE},
};
use sha2::{Digest, Sha256};
use std::{
    fs::{self, File, OpenOptions},
    io::{self, Read, Seek, SeekFrom, Write},
    path::{Path, PathBuf},
    sync::atomic::{AtomicBool, AtomicU64, Ordering::Relaxed},
};
use tempfile::TempDir;

#[derive(Default)]
pub(super) struct Progress {
    pub bytes: AtomicU64,
    pub pause: AtomicBool,
    pub verifying: AtomicBool,
}

impl Progress {
    fn checkpoint(&self) -> Result<()> {
        ensure!(!self.pause.load(Relaxed), "{}", t("Download paused."));
        Ok(())
    }
}

pub(super) enum Package {
    Installer(TempDir),
    Manual(PathBuf),
}

fn root() -> Result<PathBuf> {
    let settings = crate::platform::settings_directory().map_err(anyhow::Error::msg)?;
    ensure!(
        settings.is_absolute(),
        "{}",
        t("Invalid update cache directory")
    );
    Ok(settings.join("updates"))
}

impl Update {
    pub(super) fn cached_bytes(&self) -> u64 {
        let Ok(root) = root() else { return 0 };
        let dir = root.join(&self.digest);
        plain(&dir.join(self.asset), false)
            .or_else(|_| plain(&dir.join("download.part"), false))
            .map_or(0, |m| m.len().min(self.size))
    }

    pub(super) fn download(&self, progress: &Progress, manual: bool) -> Result<Package> {
        let root = root()?;
        fs::create_dir_all(root.parent().unwrap())?;
        private_dir(&root)?;
        self.download_in(&root, progress, manual, |offset| {
            fetch(
                &release::client().map_err(anyhow::Error::msg)?,
                &self.asset_url(),
                offset,
            )
        })
    }

    fn download_in(
        &self,
        root: &Path,
        progress: &Progress,
        manual: bool,
        mut request: impl FnMut(u64) -> Result<reqwest::blocking::Response>,
    ) -> Result<Package> {
        let dir = root.join(&self.digest);
        private_dir(&dir)?;
        let path = dir.join(self.asset);
        let partial = dir.join("download.part");
        let lock = open_cache(&dir.join("download.lock"))?;
        lock.try_lock().map_err(|error| match error {
            fs::TryLockError::WouldBlock => {
                io::Error::other(t("Another window is downloading this update."))
            }
            fs::TryLockError::Error(e) => e,
        })?;
        progress.checkpoint()?;
        let complete = path.try_exists()?;
        if !complete {
            let mut file = open_cache(&partial)?;
            let mut offset = file.metadata()?.len();
            if offset > self.size {
                file.set_len(0)?;
                offset = 0;
            }
            progress.bytes.store(offset, Relaxed);
            while offset < self.size {
                progress.checkpoint()?;
                let mut response = request(offset)?;
                if offset > 0 && response.status() == StatusCode::RANGE_NOT_SATISFIABLE {
                    // Retain the previous prefix until a valid replacement is available.
                    response = request(0)?;
                    offset = 0;
                }
                let (start, end) = interval(&response, offset, self.size)?;
                progress.checkpoint()?;
                if start == 0 {
                    file.set_len(0)?;
                }
                file.seek(SeekFrom::Start(start))?;
                progress.bytes.store(start, Relaxed);
                offset = start;
                let mut buffer = [0u8; 65536];
                while offset < end {
                    progress.checkpoint()?;
                    let limit = (end - offset).min(buffer.len() as u64) as usize;
                    let n = response
                        .read(&mut buffer[..limit])
                        .map_err(|_| anyhow::anyhow!("{}", t("The download was interrupted.")))?;
                    progress.checkpoint()?;
                    ensure!(n > 0, "{}", t("The download was interrupted."));
                    file.write_all(&buffer[..n])?;
                    offset += n as u64;
                    progress.bytes.store(offset, Relaxed);
                }
            }
            file.sync_all()?;
        }

        progress.checkpoint()?;
        progress.verifying.store(true, Relaxed);
        let source = if complete { &path } else { &partial };
        plain(source, false)?;
        let stage = self.verify(source, progress, manual)?;
        if !complete {
            fs::rename(&partial, &path)?;
        }
        progress.bytes.store(self.size, Relaxed);
        progress.checkpoint()?;
        Ok(match stage {
            Some(dir) => Package::Installer(dir),
            None => Package::Manual(path),
        })
    }

    fn verify(&self, source: &Path, progress: &Progress, manual: bool) -> Result<Option<TempDir>> {
        // Only the disposable, verified copy goes to the existing restart script.
        // Cancelling a save prompt or UAC must not discard the reusable cache.
        let stage = if manual {
            None
        } else {
            ensure!(
                self.asset == release::FILE,
                "{}",
                t("Expected an installer")
            );
            Some(
                tempfile::Builder::new()
                    .prefix("mewsynthvx-update-")
                    .tempdir()?,
            )
        };
        let mut input = File::open(source)?;
        let mut output = stage
            .as_ref()
            .map(|d| File::create_new(d.path().join(self.asset)))
            .transpose()?;
        let mut hash = Sha256::new();
        let mut buffer = [0u8; 65536];
        let mut count = 0;
        while count < self.size {
            progress.checkpoint()?;
            let n = input.read(&mut buffer)?;
            if n == 0 {
                break;
            }
            hash.update(&buffer[..n]);
            if let Some(file) = &mut output {
                file.write_all(&buffer[..n])?;
            }
            count += n as u64;
        }
        let length = input.metadata()?.len();
        drop(input);
        let digest: String = hash.finalize().iter().map(|b| format!("{b:02x}")).collect();
        if count != self.size || length != self.size || digest != self.digest {
            fs::remove_file(source)?;
            progress.bytes.store(0, Relaxed);
            bail!(
                "{}",
                t("Update verification failed. Please download again.")
            );
        }
        if let Some(file) = output {
            file.sync_all()?;
        }
        Ok(stage)
    }
}

fn open_cache(path: &Path) -> io::Result<File> {
    let mut options = OpenOptions::new();
    options.read(true).write(true);
    match options.create_new(true).open(path) {
        Err(e) if e.kind() == io::ErrorKind::AlreadyExists => {
            plain(path, false)?;
            options.create_new(false).open(path)
        }
        result => result,
    }
}

fn fetch(client: &Client, url: &str, offset: u64) -> Result<reqwest::blocking::Response> {
    let mut request = client.get(url);
    if offset > 0 {
        request = request.header(RANGE, format!("bytes={offset}-"));
    }
    request
        .send()
        .map_err(|e| anyhow::Error::msg(release::http_error(e)))
}

// Return a half-open interval. A server that ignores Range returns a fresh
// 200 response, which must replace the prefix rather than be appended to it.
fn interval(response: &reqwest::blocking::Response, offset: u64, size: u64) -> Result<(u64, u64)> {
    let range = match response.status() {
        StatusCode::OK => (0, size),
        StatusCode::PARTIAL_CONTENT => {
            let header = response
                .headers()
                .get(CONTENT_RANGE)
                .and_then(|s| s.to_str().ok())
                .and_then(|s| s.strip_prefix("bytes "))
                .and_then(|s| s.split_once('/'))
                .and_then(|(span, total)| Some((span.split_once('-')?, total)))
                .ok_or_else(|| anyhow::anyhow!("{}", t("Invalid Content-Range")))?;
            let ((start, last), total) = header;
            let parse = |part: &str| {
                part.parse::<u64>()
                    .map_err(|_| anyhow::anyhow!("{}", t("Invalid Content-Range")))
            };
            let start = parse(start)?;
            let last = parse(last)?;
            ensure!(
                start == offset && last >= start && last < size && parse(total)? == size,
                "{}",
                t("Invalid Content-Range")
            );
            (start, last + 1)
        }
        status => bail!("{}", release::http_status(status)),
    };
    ensure!(
        response
            .content_length()
            .is_none_or(|n| n == range.1 - range.0),
        "{}",
        t("Unexpected update size")
    );
    Ok(range)
}
