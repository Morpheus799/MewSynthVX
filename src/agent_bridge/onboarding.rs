//! Generate public discovery information only. Never load the credential file here.
use super::{Permission, Status};
use crate::i18n::t;
use serde_json::json;
use std::path::Path;

#[derive(Clone, Copy, Default, PartialEq, Eq)]
pub(crate) enum Format {
    #[default]
    Guide,
    Mcp,
    Json,
}

impl Format {
    pub(crate) fn label(self) -> &'static str {
        match self {
            Self::Guide => "Connection guide",
            Self::Mcp => "MCP configuration",
            Self::Json => "Bridge JSON",
        }
    }
}

pub(crate) fn configuration(
    format: Format,
    status: Status,
    permission: Permission,
) -> Result<String, String> {
    let path = crate::platform::settings_directory()?
        .join("agent-bridge")
        .join("host.json");
    let cli = std::env::current_exe().ok().and_then(|exe| {
        let dir = exe.parent()?;
        ["MewSynthVX.Cli", "mewsynthvx-cli"]
            .into_iter()
            .map(|name| dir.join(format!("{name}{}", std::env::consts::EXE_SUFFIX)))
            .find(|path| path.is_file())
    });
    build(format, status, permission, &path, cli.as_deref())
}

fn build(
    format: Format,
    status: Status,
    permission: Permission,
    path: &Path,
    cli: Option<&Path>,
) -> Result<String, String> {
    let ready = status == Status::Ready;
    let unavailable = matches!(status, Status::Occupied | Status::Failed);
    // An occupied directory describes a different editor, never send clients to it.
    let path = if unavailable {
        None
    } else {
        Some(path.to_str().ok_or_else(|| t("The bridge path is not valid UTF-8"))?)
    };
    let cli = cli.and_then(Path::to_str).filter(|_| !unavailable);
    if format == Format::Mcp {
        if unavailable {
            return Err(
                t("Copy the configuration again when this window owns the bridge.").to_owned(),
            );
        }
        let command =
            cli.ok_or_else(|| t("MewSynthVX CLI was not found beside the editor.").to_owned())?;
        return serde_json::to_string_pretty(
            &json!({"mcpServers":{"mewsynthvx":{"command":command,"args":["mcp"]}}}),
        )
        .map_err(|e| e.to_string());
    }
    if format == Format::Json {
        return serde_json::to_string_pretty(&json!({
            "product": "MewSynthVX",
            "transport": "local-files",
            "protocolVersion": 3,
            "hostFile": path,
            "cliPath": cli,
            "enabledAtCopy": status != Status::Off,
            "statusAtCopy": status,
            "permissionAtCopy": ready.then_some(permission),
        }))
        .map_err(|e| e.to_string());
    }

    let mut lines =
        vec![t("Use the local MewSynthVX bridge to assist with my open project.").to_owned()];
    let settings = [
        "Settings",
        "Experimental",
        "Automation",
        "Enable Local Agent Bridge",
    ]
    .map(t)
    .join(" → ");
    if !ready {
        lines.push(format!("{} · {settings}", t(status.label())));
        lines.push(
            t("Wait for me to enable the bridge in the intended window and confirm it is ready.")
                .to_owned(),
        );
    } else {
        lines.push(format!(
            "{} · {}",
            t("Project edit permission"),
            t(permission.label())
        ));
    }
    if let Some(cli) = cli {
        lines.push(format!("MewSynthVX CLI = {}", json!(cli)));
        lines.push(
            t("Close Settings before editing. Always use the live permissions and capabilities.")
                .to_owned(),
        );
        lines.push(t("Use project list to identify the project. Pass --project ID before each command when multiple projects are open.").to_owned());
        lines.push(t("Run --help, ping, project status and docs script-api first. Preview scripts with --dry-run. Apply only authorized edits with --revision from the preview. Wait for approval in the editor. Do not retry rejected edits or play, save or export.").to_owned());
    } else if let Some(path) = path {
        lines.push(format!("MewSynthVX · v3 · host.json = {}", json!(path)));
        lines.push(
            t("Close Settings before editing. Always use the live permissions and capabilities.")
                .to_owned(),
        );
        lines.push(t("Keep session credentials in the local client. Never print, upload or remember them.").to_owned());
        lines.push(t("Start with ping and get_project. Only edit the targets I specify. Do not play, save or export without separate authorization.").to_owned());
        lines.push(String::new());
        // Wire field names and request mechanics stay identical across locales.
        lines.push(t("Local file protocol (no CLI required): read host.json locally for sessionId, token and capabilities. Resolve paths relative to its parent. Use a fresh lowercase hyphenated UUID per request. Write UTF-8 JSON to a temporary file in requests/, then rename it to requests/<id>.json.").into());
        lines.push(t("Query list_projects, then include the projectId from the intended tab at the top level of each project request. Do not infer the target from focus.").into());
        lines.push(t("Fields: protocolVersion=3, id, sessionId, token, deadlineEpochMs (Unix ms + 55000), kind (query or command), action, args. Indices start at 1. Queries omit all write-only fields. For commands first query the exact target via contextFor, then add expectedRevision from revision, target from the response and expectedEffect=mustChange or allowAlreadySatisfied.").into());
        lines.push(t("Wait for responses/<id>.json until the deadline. Match id and sessionId. For approval, wait for the user in the editor. Never retry a rejected edit. On timeout, busy or conflict, stop and check current state. Report errors and actual readback without exposing credentials.").into());
    } else {
        lines.push(t("Copy the configuration again when this window owns the bridge.").to_owned());
    }
    Ok(lines.join("\n"))
}
