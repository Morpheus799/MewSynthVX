use semver::Version;
use serde::Deserialize;
use sha2::{Digest, Sha256};
use std::{
    fs,
    io::Read,
    path::{Path, PathBuf},
    process::Command,
};
use tempfile::TempDir;

pub const REPO: &str = concat!(env!("CARGO_PKG_REPOSITORY"), "/releases");
const LATEST: &str = "https://api.github.com/repos/Morpheus799/MewSynthVX/releases/latest";
#[cfg(windows)]
pub const FILE: &str = "MewSynthVX-windows-x86_64.exe";
#[cfg(target_os = "linux")]
pub const FILE: &str = "MewSynthVX-linux-x86_64.run";
#[cfg(all(target_os = "macos", target_arch = "aarch64"))]
pub const FILE: &str = "MewSynthVX-macos-arm64.pkg";
#[cfg(all(target_os = "macos", target_arch = "x86_64"))]
pub const FILE: &str = "MewSynthVX-macos-x86_64.pkg";

pub const PORTABLE: &str = "MewSynthVX-windows-x86_64-portable.zip";

fn package(plugin: bool) -> &'static str {
    if cfg!(windows) && !plugin {
        let installed = std::env::current_exe().ok().is_some_and(|exe| {
            exe.with_file_name("MewSynthVX.install.ini").is_file()
        });
        if !installed {
            return PORTABLE;
        }
    }
    FILE
}

#[derive(Deserialize)]
struct Release {
    tag_name: String,
    body: Option<String>,
    draft: bool,
    prerelease: bool,
    assets: Vec<Asset>,
}
#[derive(Deserialize)]
struct Asset {
    name: String,
    size: u64,
    digest: Option<String>,
}
pub struct Update {
    pub asset: &'static str,
    pub version_name: String,
    pub notes: String,
    size: u64,
    digest: String,
}

fn fetch(url: &str, path: &Path, limit: u64, timeout: u32) -> Result<bool, String> {
    #[cfg(windows)]
    let curl = PathBuf::from(std::env::var_os("SystemRoot").ok_or("Missing SystemRoot")?)
        .join("System32/curl.exe");
    #[cfg(unix)]
    let curl = PathBuf::from("/usr/bin/curl");
    let mut command = Command::new(curl);
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        command.creation_flags(0x08000000);
    }
    let output = command
        .args([
            "-q",
            "--silent",
            "--show-error",
            "--fail",
            "--location",
            "--proto",
            "=https",
            "--proto-redir",
            "=https",
            "--max-redirs",
            "5",
            "--connect-timeout",
            "10",
            "--max-time",
            &timeout.to_string(),
            "--max-filesize",
            &limit.to_string(),
            "--user-agent",
            concat!("MewSynthVX/", env!("MEWSYNTHVX_VERSION_NAME")),
            "--write-out",
            "%{http_code}",
            "--output",
        ])
        .arg(path)
        .arg(url)
        .output()
        .map_err(|e| format!("curl: {e}"))?;
    // GitHub returns 404 until the fork publishes its first stable release.
    if url == LATEST && output.status.code() == Some(22) && output.stdout.as_slice() == b"404" {
        return Ok(false);
    }
    if !output.status.success() {
        return Err(String::from_utf8_lossy(&output.stderr).trim().to_owned());
    }
    if fs::metadata(path).map_err(|e| e.to_string())?.len() > limit {
        return Err("Download exceeded size limit".into());
    }
    Ok(true)
}
pub fn latest(plugin: bool) -> Result<Option<Update>, String> {
    if std::env::consts::ARCH != "x86_64" && !cfg!(target_os = "macos") {
        return Err("Unsupported update architecture".into());
    }
    let dir = tempfile::tempdir().map_err(|e| e.to_string())?;
    let path = dir.path().join("latest.json");
    if !fetch(LATEST, &path, 2_000_000, 30)? {
        return Ok(None);
    }
    let release: Release = serde_json::from_slice(&fs::read(path).map_err(|e| e.to_string())?)
        .map_err(|e| e.to_string())?;
    if release.draft || release.prerelease {
        return Ok(None);
    }
    let Some(version_name) = release_name(&release.tag_name, crate::VERSION_NUMBER)? else {
        return Ok(None);
    };
    let name = package(plugin);
    let asset = release
        .assets
        .into_iter()
        .find(|a| a.name == name)
        .ok_or_else(|| format!("Missing release asset: {name}"))?;
    let digest = asset
        .digest
        .and_then(|d| d.strip_prefix("sha256:").map(str::to_owned))
        .filter(|d| d.len() == 64 && d.bytes().all(|b| b.is_ascii_hexdigit()))
        .ok_or("Missing SHA-256 digest")?;
    if !(1..=1_000_000_000).contains(&asset.size) {
        return Err("Invalid installer size".into());
    }
    Ok(Some(Update {
        asset: name,
        version_name: version_name.to_owned(),
        notes: release.body.unwrap_or_default(),
        size: asset.size,
        digest,
    }))
}
// GitHub's stable release flag determines eligibility. The complete tag name
// identifies the release. Only the numeric core is used to prevent downgrades.
fn release_name<'a>(tag: &'a str, current: &str) -> Result<Option<&'a str>, String> {
    let name = tag.strip_prefix('v').ok_or("Invalid release tag")?;
    let remote = Version::parse(name).map_err(|e| e.to_string())?;
    let current = Version::parse(current).map_err(|e| e.to_string())?;
    let number = Version::new(remote.major, remote.minor, remote.patch);
    Ok((number >= current).then_some(name))
}

impl Update {
    pub fn is_current(&self) -> bool {
        self.version_name == crate::VERSION_NAME
    }
    pub fn asset_url(&self) -> String {
        format!("{REPO}/download/v{}/{}", self.version_name, self.asset)
    }

    pub fn download(self) -> Result<TempDir, String> {
        if self.asset != FILE {
            return Err("Portable packages must be extracted manually".into());
        }
        let dir = tempfile::Builder::new()
            .prefix("mewsynthvx-update-")
            .tempdir()
            .map_err(|e| e.to_string())?;
        let path = dir.path().join(FILE);
        fetch(
            &self.asset_url(),
            &path,
            self.size,
            1800,
        )?;
        let mut file = fs::File::open(path).map_err(|e| e.to_string())?;
        let mut hash = Sha256::new();
        let mut size = 0u64;
        let mut buffer = [0u8; 65536];
        loop {
            let count = file.read(&mut buffer).map_err(|e| e.to_string())?;
            if count == 0 {
                break;
            }
            size += count as u64;
            hash.update(&buffer[..count]);
        }
        let digest: String = hash
            .finalize()
            .iter()
            .map(|byte| format!("{byte:02x}"))
            .collect();
        if size != self.size || digest != self.digest {
            return Err("Installer SHA-256 verification failed".into());
        }
        Ok(dir)
    }
}
