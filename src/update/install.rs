use crate::i18n::t;
use std::{
    path::Path,
    process::{Command, Stdio},
};
use tempfile::TempDir;
pub fn start(dir: TempDir, project: Option<&Path>) -> Result<(), String> {
    let exe = std::env::current_exe().map_err(|e| e.to_string())?;
    #[cfg(windows)]
    let mut command = {
        use std::os::windows::process::CommandExt;
        let path = std::path::PathBuf::from(
            std::env::var_os("SystemRoot").ok_or_else(|| t("Missing SystemRoot"))?,
        )
        .join("System32/WindowsPowerShell/v1.0/powershell.exe");
        let mut shell = Command::new(path);
        shell.env("MEWSYNTHVX_UPDATE_EXIT_CODE", t("Installer exit code"));
        shell.creation_flags(0x08000000).args([
            "-NoProfile",
            "-NonInteractive",
            "-Command",
            include_str!("windows.ps1"),
        ]);
        shell
    };
    #[cfg(unix)]
    let mut command = {
        let mut shell = Command::new("/bin/bash");
        shell.env(
            "MEWSYNTHVX_UPDATE_HINT",
            t("Try installing from GitHub Releases."),
        );
        shell.args(["-c", include_str!("unix.sh")]);
        shell
    };
    command
        .env("MEWSYNTHVX_UPDATE_FAILURE", t("MewSynthVX update failed"))
        .env("MEWSYNTHVX_UPDATE_PID", std::process::id().to_string())
        .env("MEWSYNTHVX_UPDATE_OLD", exe)
        .env(
            "MEWSYNTHVX_UPDATE_PROJECT",
            project.unwrap_or(Path::new("")),
        )
        .env("MEWSYNTHVX_UPDATE_DIR", dir.path())
        .env(
            "MEWSYNTHVX_UPDATE_SETUP",
            dir.path().join(super::release::FILE),
        )
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .map_err(|e| e.to_string())?;
    let _ = dir.keep();
    Ok(())
}
