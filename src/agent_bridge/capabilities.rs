use super::{Failure, INVALID, Request, Result};
use serde_json::{Map, Value, json};

struct Action {
    kind: &'static str,
    name: &'static str,
    description: &'static str,
    required: &'static [&'static str],
    optional: &'static [&'static str],
    context_for: &'static [&'static str],
}
const TRACK: &[&str] = &["trackIndex"];
const GROUP: &[&str] = &["trackIndex", "groupIndex"];
const NOTE: &[&str] = &["trackIndex", "groupIndex", "noteIndex"];
const PAGE: &[&str] = &["start", "limit"];
const fn action(
    kind: &'static str,
    name: &'static str,
    description: &'static str,
    required: &'static [&'static str],
    optional: &'static [&'static str],
    context_for: &'static [&'static str],
) -> Action {
    Action {
        kind,
        name,
        description,
        required,
        optional,
        context_for,
    }
}
const ACTIONS: &[Action] = &[
    action(
        "query",
        "get_audio_tempo",
        "Read saved audio tempo and page through beat positions in source seconds.",
        TRACK,
        PAGE,
        &[],
    ),
    action(
        "query",
        "get_instrument_articulations",
        "Page through articulations declared by the selected instrument.",
        TRACK,
        PAGE,
        &[],
    ),
    action(
        "query",
        "get_group",
        "Inspect a group reference and its sharing status.",
        GROUP,
        &[],
        &["unlink_group"],
    ),
    action(
        "command",
        "unlink_group",
        "Make one shared group reference independent.",
        GROUP,
        &[],
        &[],
    ),
    action(
        "query",
        "render_audio_range",
        "Get a temporary 48 kHz stereo PCM16 WAV with explicit audio permission. Choose startBar/endBar (1-based, end exclusive) OR startSeconds/endSeconds (absolute). mode=mix omits trackIndex. vocal, dry (vocal without effects), instrument require trackIndex. Honors mute/solo. paddingMs applies to both ends. Default delivery=file, use audio for MCP audio content. No duration cap. Prefer file for long recordings. Pass revision to guard against edits. waitMs (0..30000) waits for synthesis. Levels cover the WAV and rangeStats excludes padding.",
        &["mode"],
        &[
            "trackIndex",
            "startBar",
            "endBar",
            "startSeconds",
            "endSeconds",
            "paddingMs",
            "waitMs",
            "format",
            "delivery",
            "revision",
        ],
        &[],
    ),
    action(
        "query",
        "preview_render_audio_range",
        "Audition a disposable candidate without applying it. Supply either previewToken or code, one vocal track, mode dry or vocal and a time window. Requires audio permission. Default waitMs 30000.",
        &["mode", "trackIndex"],
        &[
            "code",
            "previewToken",
            "startBar",
            "endBar",
            "startSeconds",
            "endSeconds",
            "paddingMs",
            "format",
            "delivery",
            "revision",
            "waitMs",
        ],
        &[],
    ),
    action(
        "query",
        "list_projects",
        "List open projects in tab order, including the active project, unsaved states and per-open IDs.",
        &[],
        &[],
        &[],
    ),
    action(
        "query",
        "select_project",
        "Bind this MCP connection to a projectId from list_projects. Does not activate any GUI tab.",
        &["projectId"],
        &[],
        &[],
    ),
    action("query", "ping", "Check the running editor.", &[], &[], &[]),
    action(
        "query",
        "get_project",
        "Read the current project summary.",
        &[],
        &[],
        &["run_script"],
    ),
    action(
        "query",
        "get_editor_context",
        "Current track, group, selected notes and playhead.",
        &[],
        &[],
        &[],
    ),
    action(
        "query",
        "list_voices",
        "Loadable singers, families, default and supported languages, declared and loaded vocal modes.",
        &[],
        PAGE,
        &[],
    ),
    action(
        "query",
        "get_parameters",
        "Curve ranges and families. Pass trackIndex and optionally groupIndex (default 1) for resolved support, restrictions and vocal mode offsets.",
        &[],
        GROUP,
        &[],
    ),
    action(
        "query",
        "get_voice_controls",
        "Read stored and effective static voice parameters and vocal modes, including track inheritance. Check these before drawing curves.",
        GROUP,
        &[],
        &[],
    ),
    action(
        "query",
        "get_synthesis_status",
        "Global synthesis jobs: omit range fields. For range readiness supply mode, trackIndex (except mix) and either startBar/endBar or startSeconds/endSeconds. Optional revision guards both queries.",
        &[],
        &[
            "mode",
            "trackIndex",
            "startBar",
            "endBar",
            "startSeconds",
            "endSeconds",
            "paddingMs",
            "revision",
        ],
        &[],
    ),
    action(
        "query",
        "get_curve",
        "Read local automation points in a 1-based half-open bar window or absolute seconds. Pagination excludes neighbors. Use revision for subsequent pages.",
        &["trackIndex", "groupIndex", "key"],
        &[
            "start",
            "limit",
            "includeNeighbors",
            "startBar",
            "endBar",
            "startSeconds",
            "endSeconds",
            "revision",
        ],
        &[],
    ),
    action(
        "query",
        "get_rendered_vocal_pitch",
        "Current vocal pitch frames in MIDI semitones and absolute seconds. Filter before paging using half-open bars or seconds.",
        GROUP,
        &[
            "start",
            "limit",
            "startBar",
            "endBar",
            "startSeconds",
            "endSeconds",
            "revision",
            "generation",
        ],
        &[],
    ),
    action(
        "query",
        "get_rendered_phonemes",
        "Current phonemes and timing in absolute seconds. Filter by noteId and/or half-open bars or seconds.",
        GROUP,
        &[
            "start",
            "limit",
            "startBar",
            "endBar",
            "startSeconds",
            "endSeconds",
            "revision",
            "generation",
            "noteId",
        ],
        &[],
    ),
    action(
        "query",
        "preview_script",
        "Preview edits on a disposable copy. Reuse the returned previewToken for audition or a single apply.",
        &["code"],
        &[],
        &[],
    ),
    action(
        "command",
        "run_script",
        "Apply one previewToken or code in one undo step. Tokens are consumed on admission, even if approval is denied.",
        &[],
        &["code", "previewToken"],
        &[],
    ),
    action(
        "query",
        "list_tracks",
        "Page through project tracks.",
        &[],
        PAGE,
        &[],
    ),
    action(
        "query",
        "get_track",
        "Inspect one track.",
        TRACK,
        &[],
        &["rename_track"],
    ),
    action(
        "query",
        "list_groups",
        "Page through group references, including the main group at index 1.",
        TRACK,
        PAGE,
        &[],
    ),
    action(
        "query",
        "get_group_notes",
        "Page through notes in one group reference.",
        GROUP,
        PAGE,
        &[],
    ),
    action(
        "query",
        "get_note",
        "Inspect one note.",
        NOTE,
        &[],
        &["set_note"],
    ),
    action(
        "query",
        "get_track_mixer",
        "Inspect the track mixer.",
        TRACK,
        &[],
        &["set_track_mixer"],
    ),
    action(
        "query",
        "get_instrument",
        "Inspect an instrument track and its ambient seed.",
        TRACK,
        &[],
        &["set_instrument_seed"],
    ),
    action(
        "query",
        "get_rendered_instrument_pitch",
        "Read published instrument pitch frames in Hz at 200 Hz.",
        GROUP,
        &["start", "limit", "memberIndex", "voiceIndex"],
        &[],
    ),
    action(
        "command",
        "rename_track",
        "Rename one track.",
        &["trackIndex", "name"],
        &[],
        &[],
    ),
    action(
        "command",
        "set_note",
        "Set pitch or lyrics on a uniquely referenced note.",
        NOTE,
        &["pitch", "lyrics"],
        &[],
    ),
    action(
        "command",
        "set_track_mixer",
        "Set one or more mixer controls.",
        TRACK,
        &["gainDecibel", "pan", "mute", "solo"],
        &[],
    ),
    action(
        "command",
        "set_instrument_seed",
        "Set the instrument track's ambient seed.",
        &["trackIndex", "ambientSeed"],
        &[],
        &[],
    ),
];

pub(super) const CODE_LIMIT: usize = 256 * 1024;
enum Field {
    Choice(&'static [&'static str]),
    Code,
    Seconds,
    Integer(i64, i64),
    Number(f64, f64),
    Text(usize, usize),
    Bool,
}
fn field(action: &str, name: &str) -> Field {
    match name {
        "limit" if action == "get_curve" => Field::Integer(1, 4096),
        "includeNeighbors" => Field::Bool,
        "key" => Field::Text(1, 138),
        "noteId" => Field::Text(1, 20),
        "generation" => Field::Text(1, 64),
        "previewToken" => Field::Text(36, 36),
        "waitMs" => Field::Integer(0, 30000),
        "mode" if action == "preview_render_audio_range" => Field::Choice(&["dry", "vocal"]),
        "mode" => Field::Choice(&["vocal", "dry", "mix", "instrument"]),
        "delivery" => Field::Choice(&["file", "audio"]),
        "format" => Field::Choice(&["wav"]),
        "projectId" => Field::Text(36, 36),
        "revision" => Field::Text(1, 128),
        "paddingMs" => Field::Integer(0, 5000),
        "startSeconds" | "endSeconds" => Field::Seconds,
        "code" => Field::Code,
        "gainDecibel" => Field::Number(-48., 12.),
        "pan" => Field::Number(-1., 1.),
        "pitch" => Field::Integer(0, 127),
        "ambientSeed" => Field::Integer(0, u32::MAX.into()),
        "limit" => Field::Integer(1, 128),
        "lyrics" => Field::Text(0, 256),
        "name" => Field::Text(1, 128),
        "mute" | "solo" => Field::Bool,
        _ => Field::Integer(1, i32::MAX.into()),
    }
}
impl Field {
    fn schema(&self) -> Value {
        match self {
            Self::Seconds => json!({"type":"number","minimum":0}),
            Self::Choice(values) => json!({"type":"string","enum":values}),
            Self::Code => {
                json!({"type":"string","minLength":1,"maxLength":CODE_LIMIT,"maxBytes":CODE_LIMIT})
            }
            Self::Integer(lo, hi) => json!({"type":"integer","minimum":lo,"maximum":hi}),
            Self::Number(lo, hi) => json!({"type":"number","minimum":lo,"maximum":hi}),
            Self::Text(lo, hi) => json!({"type":"string","minLength":lo,"maxLength":hi}),
            Self::Bool => json!({"type":"boolean"}),
        }
    }
    fn accepts(&self, v: &Value) -> bool {
        match *self {
            Self::Seconds => v.as_f64().is_some_and(|v| v.is_finite() && v >= 0.),
            Self::Choice(values) => v.as_str().is_some_and(|s| values.contains(&s)),
            Self::Code => v.as_str().is_some_and(|s| {
                !s.trim().is_empty() && s.len() <= CODE_LIMIT && !s.contains('\0')
            }),
            Self::Integer(lo, hi) => v.as_i64().is_some_and(|n| (lo..=hi).contains(&n)),
            Self::Number(lo, hi) => v.as_f64().is_some_and(|n| (lo..=hi).contains(&n)),
            Self::Text(lo, hi) => v.as_str().is_some_and(|s| {
                (lo..=hi).contains(&s.chars().count()) && !s.chars().any(char::is_control)
            }),
            Self::Bool => v.is_boolean(),
        }
    }
}
impl Action {
    fn minimum(&self) -> usize {
        self.required.len() + usize::from(matches!(self.name, "set_note" | "set_track_mixer"))
    }
}
pub fn manifest() -> Value {
    Value::Array(ACTIONS.iter().map(|a|{
        let props:Map<_,_>=a.required.iter().chain(a.optional).map(|&k|(k.into(),field(a.name,k).schema())).collect();
        let mut item=json!({"kind":a.kind,"action":a.name,"description":a.description,"writes":a.kind=="command","contextFor":a.context_for,
            "schema":{"type":"object","properties":props,"required":a.required,"additionalProperties":false,"minProperties":a.minimum()}});
        if a.optional.contains(&"previewToken") { item["schema"]["oneOf"]=json!([{"required":["code"]},{"required":["previewToken"]}]); }
        item
    }).collect())
}
pub fn validate(q: &Request) -> Result<()> {
    let a = ACTIONS
        .iter()
        .find(|a| a.kind == q.kind && a.name == q.action)
        .ok_or(Failure("UNSUPPORTED_ACTION", "Unknown bridge action"))?;
    let args = q.args.as_object().ok_or(INVALID)?;
    if (a.optional.contains(&"previewToken")
        && args.contains_key("code") == args.contains_key("previewToken"))
        || args.len() < a.minimum()
        || a.required.iter().any(|&k| !args.contains_key(k))
        || args.iter().any(|(k, v)| {
            !(a.required.contains(&k.as_str()) || a.optional.contains(&k.as_str()))
                || !field(a.name, k).accepts(v)
        })
    {
        return Err(INVALID);
    }
    Ok(())
}
