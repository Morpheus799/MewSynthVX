use crate::i18n::t;
use reqwest::{StatusCode, blocking::Client};
use semver::Version;
use serde::Deserialize;
use std::{io::Read, time::Duration};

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
        let installed = std::env::current_exe()
            .ok()
            .is_some_and(|exe| exe.with_file_name("MewSynthVX.install.ini").is_file());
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
#[derive(Clone)]
pub struct Update {
    pub asset: &'static str,
    pub version_name: String,
    pub notes: String,
    pub size: u64,
    pub(super) digest: String,
}

// Build a fresh client for each check or retry so changes to the system proxy
// take effect without restarting the editor. Redirects stay on HTTPS.
pub(super) fn client() -> Result<Client, String> {
    Client::builder()
        .https_only(true)
        .redirect(reqwest::redirect::Policy::limited(5))
        .user_agent(concat!("MewSynthVX/", env!("MEWSYNTHVX_VERSION_NAME")))
        .connect_timeout(Duration::from_secs(10))
        .timeout(Duration::from_secs(30))
        .build()
        .map_err(http_error)
}

pub(super) fn http_error(error: reqwest::Error) -> String {
    // GitHub's release asset redirects include temporary access signatures.
    if let Some(status) = error.status() {
        return http_status(status);
    }
    t(if error.is_timeout() {
        "The update request timed out."
    } else if error.is_connect() {
        "Could not connect to the update server. Check your network and proxy settings."
    } else {
        "The update request failed."
    })
    .into()
}

pub(super) fn http_status(status: StatusCode) -> String {
    crate::lformat!("Update server returned HTTP {}.", status.as_u16())
}

pub fn latest(plugin: bool) -> Result<Option<Update>, String> {
    if std::env::consts::ARCH != "x86_64" && !cfg!(target_os = "macos") {
        return Err(t("Unsupported update architecture").into());
    }
    let response = client()?.get(LATEST).send().map_err(http_error)?;
    if response.status() == StatusCode::NOT_FOUND {
        return Ok(None);
    }
    let mut body = Vec::new();
    response
        .error_for_status()
        .map_err(http_error)?
        .take(2_000_001)
        .read_to_end(&mut body)
        .map_err(|_| t("Could not read the release information."))?;
    if body.len() > 2_000_000 {
        return Err(t("Release metadata exceeded size limit").into());
    }
    let release: Release =
        serde_json::from_slice(&body).map_err(|_| t("Could not read the release information."))?;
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
        .ok_or_else(|| crate::lformat!("Missing release asset: {}", name))?;
    let digest = asset
        .digest
        .and_then(|d| d.strip_prefix("sha256:").map(str::to_owned))
        .filter(|d| d.len() == 64 && d.bytes().all(|b| b.is_ascii_hexdigit()))
        .ok_or_else(|| t("Missing SHA-256 digest"))?;
    if !(1..=1_000_000_000).contains(&asset.size) {
        return Err(t("Invalid installer size").into());
    }
    Ok(Some(Update {
        asset: name,
        version_name: version_name.to_owned(),
        notes: release.body.unwrap_or_default(),
        size: asset.size,
        digest: digest.to_ascii_lowercase(),
    }))
}
// GitHub's stable release flag determines eligibility. The complete tag name
// identifies the release. Only the numeric core is used to prevent downgrades.
fn release_name<'a>(tag: &'a str, current: &str) -> Result<Option<&'a str>, String> {
    let name = tag
        .strip_prefix('v')
        .ok_or_else(|| t("Invalid release tag"))?;
    let remote = Version::parse(name).map_err(|_| t("Invalid release tag"))?;
    let current = Version::parse(current).map_err(|_| t("Invalid release tag"))?;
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
}
