use mewsynthvx::{
    agent_bridge::client::{CODE_LIMIT, Client},
    midi,
};
use serde_json::{Value, json};
use std::{
    fs::File,
    io::{self, Read},
    path::Path,
    process::ExitCode,
};

#[path = "agent_mcp.rs"]
mod mcp;
const HELP: &str = "MewSynthVX.Cli [--json] [--project ID] COMMAND
  --version                                  Public version name
  mcp                                        Start the local stdio MCP server
  project list                               List tabs and IDs. Use --project ID for one project.
  ping | capabilities | project status | editor status | editor selection
  voice list | voice parameters | synthesis status
  query ACTION [JSON_OBJECT]                 Read any advertised query
  docs script-api                            Offline JavaScript reference
  script run (--code JS | --file FILE | --stdin) [--dry-run] [--revision REV]
  script run --preview-token TOKEN --revision REV
  midi import --file FILE [--with-time] [--dry-run] [--revision REV]
Use --dry-run to preview. Applying a script follows the editor permission.
Track and group indices start at 1. Writes are never retried automatically.";
type Result<T> = std::result::Result<T, String>;

fn source(reader: impl Read) -> Result<String> {
    let mut text = String::new();
    reader
        .take(CODE_LIMIT as u64 + 1)
        .read_to_string(&mut text)
        .map_err(|_| "Cannot read UTF-8 script")?;
    if text.len() > CODE_LIMIT {
        return Err("Script exceeds 256 KiB".into());
    }
    Ok(text.trim_start_matches('\u{feff}').to_owned())
}

fn midi_script(path: &Path, with_time: bool) -> Result<String> {
    let file = midi::load(path)?;
    let mut js = String::new();
    if with_time {
        for mark in &file.time.tempo {
            js.push_str(&format!("mew.tempo({},{});\n", mark.position, mark.bpm));
        }
        for mark in &file.time.meter {
            js.push_str(&format!(
                "mew.meter({},{},{});\n",
                mark.index, mark.numerator, mark.denominator
            ));
        }
    }
    for (i, t) in file
        .tracks
        .iter()
        .enumerate()
        .filter(|(_, t)| !t.notes.is_empty())
    {
        let name = if t.name.trim().is_empty() {
            format!("MIDI {}", i + 1)
        } else {
            t.name.clone()
        };
        // JSON string literals only. MIDI text cannot become executable code.
        js.push_str(&format!(
            "{{const g=mew.group(mew.addTrack({}));\n",
            json!(name)
        ));
        js.push_str("for(const [onset,duration,pitch,lyrics] of [\n");
        for n in &t.notes {
            let line = json!([
                n.onset,
                n.duration,
                n.pitch,
                n.lyrics.as_deref().unwrap_or("la")
            ]);
            js.push_str(&format!("{line},\n"));
            if js.len() > CODE_LIMIT {
                return Err("MIDI is too large for one script. Import it in the editor.".into());
            }
        }
        js.push_str("])g.addNote({onset,duration,pitch,lyrics});}\n");
    }
    for warning in file.warnings.iter().take(8) {
        js.push_str(&format!("print({});\n", json!(warning)))
    }
    Ok(js)
}

fn edit(args: &[&str], midi: bool, project: Option<&str>) -> Result<Value> {
    let (mut dry, mut with_time, mut rev, mut input) = (false, false, None, None);
    let mut args = args.iter().copied();
    while let Some(flag) = args.next() {
        match flag {
            "--preview-token" if !midi && input.is_none() => {
                input = Some((flag, args.next().ok_or("Missing token")?))
            }
            "--dry-run" if !dry => dry = true,
            "--with-time" if midi && !with_time => with_time = true,
            "--revision" if rev.is_none() => rev = Some(args.next().ok_or("Missing revision")?),
            "--file" | "--code" if input.is_none() && (!midi || flag == "--file") => {
                input = Some((flag, args.next().ok_or("Missing input")?))
            }
            "--stdin" if !midi && input.is_none() => input = Some((flag, "")),
            _ => return Err("Invalid or duplicate argument. See --help.".into()),
        }
    }
    if rev.is_some() && dry {
        return Err("--revision is for applying a previewed script".into());
    }
    let code = match input {
        Some(("--preview-token", token)) => {
            if dry {
                return Err("Use a token only to apply a preview".into());
            }
            let rev = rev.ok_or("Missing --revision for preview token")?;
            return Client::connect()?
                .for_project(project)?
                .run_preview(token, rev);
        }
        Some(("--file", file)) if midi => midi_script(Path::new(file), with_time)?,
        Some(("--file", file)) => source(File::open(file).map_err(|e| e.to_string())?)?,
        Some(("--stdin", _)) => source(io::stdin().lock())?,
        Some(("--code", s)) => s.to_owned(),
        _ => return Err("Missing input. See --help.".into()),
    };
    Client::connect()?.for_project(project)?.run(code, dry, rev)
}
fn run(args: &[&str]) -> Result<Value> {
    let (project, args) = match args {
        ["--project", id, rest @ ..] => (Some(*id), rest),
        _ => (None, args),
    };
    let (name, args) = match args {
        [] | ["--help"] | ["-h"] => return Ok(json!(HELP)),
        ["--version"] => return Ok(json!(mewsynthvx::VERSION_NAME)),
        ["docs", "script-api"] => return Ok(json!(include_str!("../docs/agent-script-api.md"))),
        ["capabilities"] => {
            return Ok(json!({"ok":true,"result":Client::connect()?.capabilities()}));
        }
        ["script", "run", rest @ ..] => return edit(rest, false, project),
        ["midi", "import", rest @ ..] => return edit(rest, true, project),
        ["ping"] => ("ping", json!({})),
        ["project", "list"] => ("list_projects", json!({})),
        ["project", "status"] => ("get_project", json!({})),
        ["editor", "status" | "selection"] => ("get_editor_context", json!({})),
        ["voice", "list"] => ("list_voices", json!({"limit":128})),
        ["voice", "parameters"] => ("get_parameters", json!({})),
        ["synthesis", "status"] => ("get_synthesis_status", json!({})),
        ["query", name] => (*name, json!({})),
        ["query", name, raw] => (
            *name,
            serde_json::from_str(raw).map_err(|e| format!("Invalid JSON: {e}"))?,
        ),
        _ => return Err("Unknown command. See --help.".into()),
    };
    if matches!(name, "render_audio_range" | "preview_render_audio_range")
        && args["delivery"] == "audio"
    {
        return Err("Use delivery=file in the CLI. Inline audio requires MCP.".into());
    }
    Client::connect()?.for_project(project)?.query(name, args)
}
fn main() -> ExitCode {
    let args = std::env::args().skip(1).collect::<Vec<_>>();
    let args = args.iter().map(String::as_str).collect::<Vec<_>>();
    if args == ["mcp"] {
        return match mcp::serve() {
            Ok(()) => ExitCode::SUCCESS,
            Err(e) => {
                eprintln!("MCP stdio error: {e}");
                ExitCode::FAILURE
            }
        };
    }
    let compact = args.first() == Some(&"--json");
    let result = run(&args[usize::from(compact)..])
        .unwrap_or_else(|e| json!({"ok":false,"error":{"code":"CLI_ERROR","message":e}}));
    if compact {
        println!("{result}")
    } else if let Some(s) = result.as_str() {
        println!("{s}")
    } else {
        println!("{result:#}")
    }
    if result["ok"] == false {
        ExitCode::FAILURE
    } else {
        ExitCode::SUCCESS
    }
}
