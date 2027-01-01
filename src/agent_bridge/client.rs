//! Local CLI transport. Keep credentials inside this module and strip the
//! session identifier before returning any response to the caller.
mod arguments;
use super::{
    capabilities, now,
    transport::{REQUEST_LIMIT, plain, publish_bytes},
};
pub use arguments::argument_error;
use serde_json::{Value, json};
use std::{
    fs::{self, File},
    io::{Read, Write},
    path::{Path, PathBuf},
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
    thread,
    time::{Duration, Instant},
};
use uuid::Uuid;

pub const CODE_LIMIT: usize = capabilities::CODE_LIMIT;
type Result<T> = std::result::Result<T, String>;
pub struct Client {
    root: PathBuf,
    descriptor: Value,
    project: Option<String>,
    cancelled: Arc<AtomicBool>,
}

fn read(path: &Path) -> Result<Value> {
    let mut bytes = Vec::new();
    plain(path, false)
        .and_then(|_| File::open(path))
        .and_then(|f| f.take(256 * 1024 + 1).read_to_end(&mut bytes))
        .map_err(|_| "Cannot read local bridge file")?;
    if bytes.len() > 256 * 1024 {
        return Err("Bridge file too large".into());
    }
    serde_json::from_slice(&bytes).map_err(|_| "Invalid local bridge file".into())
}

impl Client {
    pub fn connect() -> Result<Self> {
        let root = crate::platform::settings_directory()?.join("agent-bridge");
        let descriptor=read(&root.join("host.json")).map_err(|_|"Open MewSynthVX and enable Settings > Experimental > Automation > Local Agent Bridge")?;
        if descriptor["product"] != "MewSynthVX"
            || descriptor["protocolVersion"] != 3
            || ["sessionId", "token"].iter().any(|k| {
                descriptor[k]
                    .as_str()
                    .is_none_or(|s| Uuid::parse_str(s).is_err())
            })
        {
            return Err("Incompatible MewSynthVX bridge".into());
        }
        for path in [&root, &root.join("requests"), &root.join("responses")] {
            plain(path, true).map_err(|_| "Invalid bridge directory")?;
        }
        Ok(Self {
            root,
            descriptor,
            project: None,
            cancelled: Default::default(),
        })
    }
    pub fn for_project(mut self, id: Option<&str>) -> Result<Self> {
        if let Some(id) = id {
            let uuid = Uuid::parse_str(id).map_err(|_| "Invalid projectId. Use list_projects.")?;
            if !self
                .capabilities()
                .as_array()
                .is_some_and(|a| a.iter().any(|v| v["action"] == "list_projects"))
            {
                return Err("This editor does not support project targeting".into());
            }
            self.project = Some(uuid.to_string());
        }
        Ok(self)
    }
    pub fn with_cancel(mut self, flag: Arc<AtomicBool>) -> Self {
        self.cancelled = flag;
        self
    }
    /// For stdio discovery even when the editor is closed.
    pub fn supported_actions() -> Value {
        capabilities::manifest()
    }
    pub fn command(
        &self,
        action: &str,
        args: Value,
        revision: &str,
        target: &str,
    ) -> Result<Value> {
        self.send(
            action,
            args,
            Some(&json!({"revision":revision,"target":target})),
        )
    }
    pub fn capabilities(&self) -> &Value {
        &self.descriptor["capabilities"]
    }
    pub fn query(&self, action: &str, args: Value) -> Result<Value> {
        self.send(action, args, None)
    }
    /// Read only a private cache entry from the still-authorized session.
    pub fn audio_reader(&self, response: &Value) -> Result<std::io::Take<File>> {
        let live = read(&self.root.join("host.json"))?;
        if live["sessionId"] != self.descriptor["sessionId"]
            || live["audioEnabled"] != true
            || response["ok"] != true
            || response["result"]["delivery"] != "audio"
            || self.cancelled.load(Ordering::Acquire)
        {
            return Err("Audio access expired".into());
        }
        super::audio::read_inline(&response["result"], &self.cancelled).map_err(|f| f.1.to_owned())
    }
    pub fn run(&self, code: String, dry: bool, revision: Option<&str>) -> Result<Value> {
        if code.trim().is_empty() || code.len() > CODE_LIMIT || code.contains('\0') {
            return Err("Expected 1..262144 bytes of UTF-8 script".into());
        }
        let args = json!({"code":code});
        if dry {
            return self.query("preview_script", args);
        }
        self.apply_script(args, revision)
    }
    pub fn run_preview(&self, token: &str, revision: &str) -> Result<Value> {
        self.apply_script(json!({"previewToken":token}), Some(revision))
    }
    fn apply_script(&self, args: Value, revision: Option<&str>) -> Result<Value> {
        let context = self.query("get_project", json!({}))?;
        if context["ok"] != true {
            return Ok(context);
        }
        if revision.is_some_and(|r| context["revision"] != r) {
            return Err("STALE_REVISION: preview the current project again".into());
        }
        self.send("run_script", args, Some(&context))
    }
    fn send(&self, action: &str, args: Value, context: Option<&Value>) -> Result<Value> {
        if self.cancelled.load(Ordering::Acquire) {
            return Err("Cancelled".into());
        }
        let kind = if context.is_some() {
            "command"
        } else {
            "query"
        };
        let manifest = self.capabilities();
        let Some(entry) = manifest.as_array().and_then(|items| {
            items
                .iter()
                .find(|x| x["action"] == action && x["kind"] == kind)
        }) else {
            return Err("Action unavailable. Check capabilities and editor version.".into());
        };
        if let Some(err) = argument_error(action, &entry["schema"], &args) {
            return Ok(err);
        }
        let id = Uuid::new_v4().to_string();
        let started = now();
        let result = self.exchange(&id, action, kind, args, context);
        let status = match &result {
            Ok(value) if value["ok"] == true => "OK",
            Ok(value) => value["error"]["code"]
                .as_str()
                .unwrap_or("INVALID_RESPONSE"),
            Err(_) if self.cancelled.load(Ordering::Acquire) => "CANCELLED",
            Err(_) => "CLIENT_ERROR",
        };
        // Never include request arguments, project paths, credentials or result data.
        let _ = record(&self.root, &id, action, started, status);
        result
    }

    fn exchange(
        &self,
        id: &str,
        action: &str,
        kind: &str,
        args: Value,
        context: Option<&Value>,
    ) -> Result<Value> {
        let session = &self.descriptor["sessionId"];
        let deadline = now() + 55_000;
        let mut q = json!({"protocolVersion":3,"sessionId":session,"token":self.descriptor["token"],
            "id":id,"deadlineEpochMs":deadline,"kind":kind,"action":action,"args":args});
        if !matches!(action, "ping" | "list_projects" | "select_project") {
            if let Some(project) = self
                .project
                .as_deref()
                .or_else(|| context.and_then(|c| c["result"]["projectId"].as_str()))
            {
                q["projectId"] = json!(project);
            }
        }
        if let Some(c) = context {
            q["expectedRevision"] = c["revision"].clone();
            q["target"] = c["target"].clone();
            q["expectedEffect"] = json!("allowAlreadySatisfied");
        }
        let bytes = serde_json::to_vec(&q).map_err(|_| "Invalid bridge request")?;
        if bytes.len() as u64 > REQUEST_LIMIT {
            return Err("Request too large. Split it into smaller edits.".into());
        }
        let req = self.root.join(format!("requests/{id}.json"));
        let res = self.root.join(format!("responses/{id}.json"));
        publish_bytes(&req, &bytes).map_err(|_| "Cannot submit bridge request")?;
        let start = Instant::now();
        loop {
            if res.exists() {
                let mut response = read(&res)?;
                let _ = fs::remove_file(&res);
                if response["sessionId"] != *session
                    || response["id"] != id
                    || response["protocolVersion"] != 3
                {
                    return Err("Invalid bridge response".into());
                }
                response.as_object_mut().unwrap().remove("sessionId");
                return Ok(response);
            }
            if self.cancelled.load(Ordering::Acquire) {
                // Withdraw an unread request, or invalidate a running / pending edit.
                if fs::remove_file(&req).is_err() {
                    let _ = publish_bytes(&res.with_extension("cancel"), b"");
                }
                return Err("Cancelled. Check the project before retrying.".into());
            }
            let descriptor = self.root.join("host.json");
            let failure = if !descriptor.exists() {
                Some((
                    "BRIDGE_CLOSED",
                    "The editor bridge closed. Check the project before retrying.",
                ))
            } else if read(&descriptor).is_ok_and(|d| d["sessionId"] != *session) {
                Some((
                    "SESSION_CHANGED",
                    "Bridge session changed. Recheck permissions and the project before retrying.",
                ))
            } else if now() >= deadline || start.elapsed() >= Duration::from_secs(56) {
                Some((
                    "BRIDGE_TIMEOUT",
                    "No editor response within 55 seconds. Check the project before retrying.",
                ))
            } else {
                None
            };
            if let Some((code, message)) = failure {
                if fs::remove_file(&req).is_err() {
                    let _ = publish_bytes(&res.with_extension("cancel"), b"");
                }
                return Ok(json!({"ok":false,"error":{"code":code,"message":message}}));
            }
            thread::sleep(Duration::from_millis(70));
        }
    }
}

// One bounded, best-effort log shared by the CLI and MCP, in the private bridge directory.
fn record(root: &Path, id: &str, action: &str, started: u64, status: &str) -> std::io::Result<()> {
    let path = root.join("requests.jsonl");
    let mut options = fs::OpenOptions::new();
    options.read(true).write(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        options.mode(0o600);
    }
    let mut file = match options.create_new(true).open(&path) {
        Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => {
            plain(&path, false)?;
            options.create_new(false).open(&path)?
        }
        other => other?,
    };
    if file.try_lock().is_err() {
        return Ok(());
    }
    if file.metadata()?.len() >= 2 * 1024 * 1024 {
        file.set_len(0)?;
    }
    use std::io::{Seek, SeekFrom};
    file.seek(SeekFrom::End(0))?;
    let entry = json!({"startedEpochMs":started,"durationMs":now().saturating_sub(started),
        "id":id,"action":action,"status":status});
    writeln!(file, "{entry}")
}
