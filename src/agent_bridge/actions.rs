mod insights;
mod curves;
pub(super) mod vocals;

use super::{EXPIRED, Failure, INVALID, MISSING, Permission, Request, Result, capabilities};
use super::voices::Voices;
use crate::{
    editor::Editor,
    model::{Group, GroupRef, Note, Project, QUARTER, Track},
    synthesis::runtime::Runtime,
};
use serde_json::{Value, json};

pub(super) fn revision(e: &Editor) -> String {
    format!("{}:{}", e.project_id, e.revision)
}
fn bounded(s: &str) -> String {
    s.chars().take(256).collect()
}
fn index(q: &Request, k: &str) -> usize {
    q.args[k].as_u64().unwrap_or(1) as usize - 1
}
fn page(q: &Request, total: usize) -> std::ops::Range<usize> {
    let first = index(q, "start").min(total);
    first..(first + q.args["limit"].as_u64().unwrap_or(32) as usize).min(total)
}
fn reference(t: &Track, i: usize) -> Result<&GroupRef> {
    if i == 0 {
        Ok(&t.main_ref)
    } else {
        t.groups.get(i - 1).ok_or(MISSING)
    }
}
fn group<'a>(p: &'a Project, t: &'a Track, i: usize) -> Result<(&'a GroupRef, &'a Group)> {
    let r = reference(t, i)?;
    Ok((r, p.group(&r.group_id).ok_or(MISSING)?))
}
fn track_row(t: &Track, i: usize) -> Value {
    json!({"trackIndex":i+1,"name":bounded(&t.name),"kind":if t.is_instrument(){"instrument"}else if t.is_instrumental(){"audio"}else{"voice"},
        "groupCount":t.groups.len()+1})
}
fn note_row(n: &Note, r: &GroupRef, i: usize) -> Value {
    json!({"id":n.id.to_string(),"noteIndex":i+1,"pitch":n.pitch,"lyrics":bounded(&n.lyrics),"phonemes":bounded(&n.phonemes),
        "onset":n.onset.to_string(),"duration":n.duration.to_string(),"absoluteOnset":n.onset.checked_add(r.blick_offset).map(|v|v.to_string())})
}
fn mixer(t: &Track) -> Value {
    json!({"gainDecibel":t.mixer.get("gainDecibel").and_then(Value::as_f64).unwrap_or(0.),
        "pan":t.mixer.get("pan").and_then(Value::as_f64).unwrap_or(0.),
        "mute":t.mixer.get("mute").and_then(Value::as_bool).unwrap_or(false),
        "solo":t.mixer.get("solo").and_then(Value::as_bool).unwrap_or(false)})
}
fn instrument(t: &Track) -> Result<Value> {
    let v = t
        .instrument
        .as_ref()
        .ok_or(Failure("WRONG_TRACK_TYPE", "Instrument track required"))?;
    Ok(
        json!({"ambientSeed":v.ambient_seed,"selection":v.selection.as_ref().map(|s|json!({
        "databaseId":bounded(&s.database_id),"revision":s.revision.to_string()}))}),
    )
}
pub(super) fn target(q: &Request, e: &Editor) -> Result<Option<String>> {
    let scope = match q.action.as_str() {
        "get_project" | "run_script" => return Ok(Some(format!("{}:project", e.project_id))),
        "get_group" | "unlink_group" => "group",
        "get_track" | "rename_track" => "track",
        "get_track_mixer" | "set_track_mixer" => "mixer",
        "get_instrument" | "set_instrument_seed" => "instrument",
        "get_note" | "set_note" => "note",
        _ => return Ok(None),
    };
    let t = e
        .project
        .tracks
        .get(index(q, "trackIndex"))
        .ok_or(MISSING)?;
    let mut target = format!("{}:{scope}:{}", e.project_id, t.id);
    if scope == "group" {
        let r = reference(t, index(q, "groupIndex"))?;
        target.push_str(&format!(":{}", r.id));
    }
    if scope == "note" {
        let (r, g) = group(&e.project, t, index(q, "groupIndex"))?;
        let n = g.notes.get(index(q, "noteIndex")).ok_or(MISSING)?;
        target.push_str(&format!(":{}:{}", r.id, n.id));
    }
    Ok(Some(target))
}
fn read(q: &Request, e: &Editor, s: &Runtime) -> Result<Value> {
    let p = &e.project;
    if q.args["revision"].as_str().is_some_and(|rev|rev!=revision(e)) {
        return Err(super::STALE);
    }
    if matches!(q.action.as_str(),"get_curve"|"get_rendered_phonemes"|"get_rendered_vocal_pitch") && e.is_editing() {
        return Err(super::BUSY);
    }
    match q.action.as_str() {
        "get_editor_context" => return Ok(vocals::context(e)),
        "list_voices" => {
            let voices = Voices::new(s).entries;
            return Ok(json!({"total":voices.len(),"voices":&voices[page(q,voices.len())]}));
        }
        "get_parameters" if q.args.get("trackIndex").is_none() => {
            if q.args.get("groupIndex").is_some() {return Err(INVALID);}
            return Ok(super::voices::parameters(None, s.library.settings.experiments));
        }
        "get_synthesis_status" => {
            return Ok(
                json!({"busy":s.is_busy(),"synthesizing":s.is_synthesizing(),"loading":s.is_loading(),"projectError":s.project_error().is_some(),"hasAudio":s.has_audio()}),
            );
        }
        "ping" => {
            return Ok(
                json!({"host":"MewSynthVX","protocolVersion":3,"activeProjectId":e.project_id.to_string()}),
            );
        }
        "get_project" => {
            return Ok(
                json!({"projectId":e.project_id.to_string(),"trackCount":p.tracks.len(),"quarter":QUARTER,"tempoCount":p.time.tempo.len(),
            "meterCount":p.time.meter.len(),"dirty":e.dirty(),"canUndo":e.can_undo(),"canRedo":e.can_redo()}),
            );
        }
        "list_tracks" => {
            return Ok(
                json!({"total":p.tracks.len(),"tracks":page(q,p.tracks.len()).map(|i|track_row(&p.tracks[i],i)).collect::<Vec<_>>()}),
            );
        }
        _ => (),
    }
    let ti = index(q, "trackIndex");
    let t = p.tracks.get(ti).ok_or(MISSING)?;
    Ok(match q.action.as_str() {
        "get_curve" => curves::read_curve(q,p,t,s)?,
        "get_parameters" | "get_voice_controls" => {
            if t.is_instrument() || t.is_instrumental() {
                return Err(Failure("WRONG_TRACK_TYPE", "Vocal track required"));
            }
            let r = reference(t, index(q, "groupIndex"))?;
            let voices = Voices::new(s);
            if q.action=="get_voice_controls" {
                return Ok(json!({"voice":voices.resolve(t,r),
                    "voiceParameters":voices.panel_parameters(t,r),"vocalModes":voices.panel_modes(t,r)}));
            }
            let voice = voices.resolve(t, r).ok_or(Failure("VOICE_UNAVAILABLE", "Select an installed singer first"))?;
            super::voices::parameters(Some(voice), voices.settings)
        }
        "get_group" | "unlink_group" => {
            let i = index(q, "groupIndex");
            let (r, g) = group(p, t, i)?;
            let shared = e.is_group_linked(r.id);
            json!({"trackIndex":ti+1,"groupIndex":i+1,"name":bounded(&g.name),"noteCount":g.notes.len(),
                "offset":r.blick_offset.to_string(),"begin":r.blick_absolute_begin.to_string(),"end":r.blick_absolute_end.to_string(),
                "shared":shared,"canUnlink":i!=0 && shared && e.is_editable_group(r.id)})
        }
        "get_audio_tempo" => insights::audio_tempo(q, t)?,
        "get_instrument_articulations" => insights::articulations(q, t, s)?,
        "get_track" | "rename_track" => track_row(t, ti),
        "get_track_mixer" | "set_track_mixer" => mixer(t),
        "get_instrument" | "set_instrument_seed" => instrument(t)?,
        "list_groups" => {
            let total = t.groups.len() + 1;
            let mut rows = Vec::new();
            for i in page(q, total) {
                let (r, g) = group(p, t, i)?;
                rows.push(json!({"groupIndex":i+1,"name":bounded(&g.name),"noteCount":g.notes.len(),
                    "offset":r.blick_offset.to_string(),"begin":r.blick_absolute_begin.to_string(),"end":r.blick_absolute_end.to_string()}));
            }
            json!({"total":total,"groups":rows})
        }
        "get_group_notes" | "get_note" | "set_note" => {
            let (r, g) = group(p, t, index(q, "groupIndex"))?;
            if q.action == "get_group_notes" {
                json!({"total":g.notes.len(),"notes":page(q,g.notes.len()).map(|i|note_row(&g.notes[i],r,i)).collect::<Vec<_>>()})
            } else {
                let i = index(q, "noteIndex");
                note_row(g.notes.get(i).ok_or(MISSING)?, r, i)
            }
        }
        "get_rendered_vocal_pitch" | "get_rendered_phonemes" => vocals::rendered(q, p, t, s)?,
        "get_rendered_instrument_pitch" => {
            if !t.is_instrument() {
                return Err(Failure("WRONG_TRACK_TYPE", "Instrument track required"));
            }
            let r = reference(t, index(q, "groupIndex"))?;
            let output = s.instruments.outputs.get(&r.id).filter(|o| o.track == t.id);
            let busy = s.instruments.reference_busy(r.id);
            let Some(o) = output else {
                return Ok(json!({"available":false,"busy":busy,"total":0,"valuesHz":[]}));
            };
            rendered_instrument_pitch(q, r, o, busy)?
        }
        _ => return Err(INVALID),
    })
}
#[derive(Debug, PartialEq)]
pub(crate) struct Change {
    pub label: &'static str,
    pub before: String,
    pub after: String,
}

#[derive(Debug, PartialEq)]
pub(crate) struct Preview {
    pub title: &'static str,
    pub track: String,
    pub location: Option<String>,
    pub changes: Vec<Change>,
}

impl Preview {
    pub(super) fn change(
        &mut self,
        label: &'static str,
        before: impl ToString,
        after: impl ToString,
    ) {
        self.changes.push(Change {
            label,
            before: before.to_string(),
            after: after.to_string(),
        });
    }
}

pub(super) enum Outcome {
    Answer(Value, Option<String>),
    Ask(Preview),
}

pub(super) fn dispatch(
    q: &Request,
    e: &mut Editor,
    s: &Runtime,
    busy: bool,
    permission: Permission,
    approved: Option<&Preview>,
) -> Result<Outcome> {
    if !q.live() {
        return Err(EXPIRED);
    }
    if q.kind == "query" {
        capabilities::validate(q)?;
        let target = target(q, e)?;
        if q.expected_revision.is_some() || q.target.is_some() || q.expected_effect.is_some() {
            return Err(INVALID);
        }
        if e.is_editing() && target.is_some() {
            return Err(Failure("BUSY", "An edit is in progress"));
        }
        let mut value = read(q, e, s)?;
        if q.action == "ping" {
            value["permission"] = json!(permission);
            value["product"] = json!("MewSynthVX");
            value["appVersion"] = json!(crate::VERSION_NAME);
            value["versionNumber"] = json!(crate::VERSION_NUMBER);
        }
        return Ok(Outcome::Answer(value, target));
    }
    let revision = e.revision;
    if let Some(preview) = edit(q, e, busy, permission, approved)? {
        return Ok(Outcome::Ask(preview));
    }
    Ok(Outcome::Answer(
        json!({"changed": e.revision != revision, "readback": read(q, e, s)?}),
        q.target.clone(),
    ))
}

// An approval is valid only for the original, immutable request and the same changes.
// Rebuild the preview on approval, even if the revision happens to be unchanged.
fn edit(
    q: &Request,
    e: &mut Editor,
    busy: bool,
    permission: Permission,
    approved: Option<&Preview>,
) -> Result<Option<Preview>> {
    validate_write(q, e, busy, permission, approved.is_some())?;
    edit_validated(q, e, permission, approved)
}

pub(super) fn validate_write(
    q: &Request,
    e: &Editor,
    busy: bool,
    permission: Permission,
    approved: bool,
) -> Result<()> {
    capabilities::validate(q)?;
    if q.kind != "command" {
        return Err(INVALID);
    }
    if permission == Permission::Read {
        return Err(Failure("READ_ONLY", "The editor permits queries only"));
    }
    if approved && permission != Permission::Ask {
        return Err(super::CANCELLED);
    }
    if busy || e.is_editing() {
        return Err(super::BUSY);
    }
    if q.expected_revision.as_deref() != Some(revision(e).as_str()) {
        return Err(super::STALE);
    }
    let target = target(q, e)?;
    if target.is_none() || q.target != target {
        return Err(Failure(
            "TARGET_MISMATCH",
            "Query the intended target again",
        ));
    }
    if !matches!(
        q.expected_effect.as_deref(),
        Some("mustChange" | "allowAlreadySatisfied")
    ) {
        return Err(INVALID);
    }
    Ok(())
}

fn edit_validated(
    q: &Request,
    e: &mut Editor,
    permission: Permission,
    approved: Option<&Preview>,
) -> Result<Option<Preview>> {
    let ti = index(q, "trackIndex");
    let t = &e.project.tracks[ti];
    let mut preview = Preview {
        title: "",
        track: crate::lformat!("Track {} · {}", ti + 1, bounded(&t.name)),
        location: None,
        changes: Vec::new(),
    };
    let mut native_note = None;
    match q.action.as_str() {
        "unlink_group" => {
            preview.title = "Unlink this group?";
            let i = index(q, "groupIndex");
            if i == 0 {
                return Err(Failure(
                    "INVALID_TARGET",
                    "The main group cannot be unlinked",
                ));
            }
            let (r, g) = group(&e.project, t, i)?;
            if !e.is_editable_group(r.id) {
                return Err(Failure("INVALID_TARGET", "The group cannot be edited"));
            }
            preview.location = Some(crate::lformat!("Group {} · {}", i + 1, bounded(&g.name)));
            let count = e
                .project
                .tracks
                .iter()
                .flat_map(Track::references)
                .filter(|other| other.group_id == r.group_id)
                .count();
            if count > 1 {
                preview.change(
                    "Group references",
                    crate::lformat!("Shared by {} references", count),
                    crate::i18n::t("Independent copy"),
                );
            }
        }
        "rename_track" => {
            preview.title = "Rename this track?";
            let name = q.args["name"].as_str().ok_or(INVALID)?;
            if name != t.name {
                preview.change("Track name", &t.name, name);
            }
        }
        "set_instrument_seed" => {
            preview.title = "Change the instrument seed?";
            let seed = t
                .instrument
                .as_ref()
                .ok_or(Failure("WRONG_TRACK_TYPE", "Instrument track required"))?
                .ambient_seed;
            let value = q.args["ambientSeed"].as_u64().ok_or(INVALID)? as u32;
            if seed != value {
                preview.change("Ambient seed", seed, value);
            }
        }
        "set_track_mixer" => {
            preview.title = "Change the track mixer?";
            let current = mixer(t);
            for (key, label) in [
                ("gainDecibel", "Gain (dB)"),
                ("pan", "Pan"),
                ("mute", "Mute"),
                ("solo", "Solo"),
            ] {
                if let Some(next) = q.args.get(key) {
                    let old = &current[key];
                    if next.as_f64() != old.as_f64() || next.as_bool() != old.as_bool() {
                        let display = |v: &Value| match v.as_bool() {
                            Some(true) => crate::i18n::t("On").to_owned(),
                            Some(false) => crate::i18n::t("Off").to_owned(),
                            None => v.to_string(),
                        };
                        preview.change(label, display(old), display(next));
                    }
                }
            }
        }
        "set_note" => {
            preview.title = "Edit this note?";
            let gi = index(q, "groupIndex");
            let (r, g) = group(&e.project, t, gi)?;
            if e.is_group_linked(r.id) {
                return Err(Failure(
                    "SHARED_GROUP",
                    "This group has multiple references",
                ));
            }
            let ni = index(q, "noteIndex");
            let n = g.notes.get(ni).ok_or(MISSING)?;
            native_note = Some((g.uuid.clone(), ni));
            let onset = n.onset.checked_add(r.blick_offset).ok_or(INVALID)?;
            let (bar, start) = e.project.time.bar_at(onset);
            let unit = QUARTER * 4 / i64::from(e.project.time.meter_at(bar).denominator);
            let beat = (onset - start) as f64 / unit as f64 + 1.0;
            preview.location = Some(crate::lformat!(
                "Group {} · Note {} · Bar {} · Beat {}",
                gi + 1,
                ni + 1,
                i64::from(bar) + 1,
                format!("{beat:.2}")
            ));
            if let Some(pitch) = q.args["pitch"]
                .as_i64()
                .filter(|v| *v != i64::from(n.pitch))
            {
                preview.change("Pitch (MIDI)", n.pitch, pitch);
            }
            if let Some(lyric) = q.args["lyrics"].as_str().filter(|s| *s != n.lyrics) {
                preview.change("Lyrics", &n.lyrics, lyric);
                if !n.phonemes.is_empty() || n.attributes.contains_key("phonemes") {
                    let old = if n.phonemes.is_empty() {
                        crate::i18n::t("Custom").to_owned()
                    } else {
                        n.phonemes.clone()
                    };
                    preview.change(
                        "Manual phonemes",
                        old,
                        crate::i18n::t("Automatic pronunciation"),
                    );
                }
            }
        }
        _ => return Err(INVALID),
    }
    if !q.live() {
        return Err(EXPIRED);
    }
    if approved.is_some_and(|previous| *previous != preview) {
        return Err(super::STALE);
    }
    if preview.changes.is_empty() {
        if q.expected_effect.as_deref() == Some("mustChange") {
            return Err(Failure("NO_CHANGE", "The requested values are already set"));
        }
        return Ok(None);
    }
    if permission == Permission::Ask && approved.is_none() {
        return Ok(Some(preview));
    }
    match q.action.as_str() {
        "unlink_group" => {
            let r = reference(t, index(q, "groupIndex"))?;
            e.unlink_groups(&[r.id]);
        }
        "rename_track" => e.rename_tracks(&[t.id].into(), q.args["name"].as_str().ok_or(INVALID)?),
        "set_instrument_seed" => {
            e.begin("Agent bridge");
            e.project.tracks[ti]
                .instrument
                .as_mut()
                .unwrap()
                .ambient_seed = q.args["ambientSeed"].as_u64().unwrap() as u32;
            e.finish();
        }
        "set_track_mixer" => {
            e.begin("Adjust Mix");
            let mixer = &mut e.project.tracks[ti].mixer;
            for k in ["gainDecibel", "pan", "mute", "solo"] {
                if let Some(v) = q.args.get(k) {
                    mixer.insert(k.into(), v.clone());
                }
            }
            e.finish();
        }
        "set_note" => {
            let (id, i) = native_note.unwrap();
            e.begin("Agent bridge");
            let n = &mut e.project.group_mut(&id).unwrap().notes[i];
            if let Some(v) = q.args["pitch"].as_i64() {
                n.pitch = v as i32;
            }
            if let Some(v) = q.args["lyrics"].as_str().filter(|v| *v != n.lyrics) {
                n.lyrics = v.into();
                n.phonemes.clear();
                n.attributes.remove("phonemes");
            }
            e.finish();
        }
        _ => unreachable!(),
    }
    Ok(None)
}

fn rendered_instrument_pitch(
    q: &Request,
    r: &GroupRef,
    o: &crate::synthesis::instruments::Output,
    busy: bool,
) -> Result<Value> {
    let players = crate::synthesis::instruments::players(r)
        .unwrap_or(1)
        .max(1);
    let voice_count = o.member_pitch.len() / players;
    let voice = index(q, "voiceIndex");
    let member = index(q, "memberIndex");
    let values: Vec<f32> =
        if q.args.get("voiceIndex").is_some() || q.args.get("memberIndex").is_some() {
            if voice_count == 0 {
                return Ok(json!({"available":false,"busy":busy,"total":0,"valuesHz":[]}));
            }
            if voice >= voice_count || member >= players {
                return Err(MISSING);
            }
            o.member_pitch
                .get(voice * players + member)
                .ok_or(MISSING)?
                .iter()
                .map(|&midi| crate::synthesis::instruments::pitch::hz(midi))
                .collect()
        } else {
            o.pitch.clone()
        };
    let note_count = o
        .pitch_notes
        .get(voice * players + member)
        .map_or(0, Vec::len);
    let range = page(q, values.len());
    Ok(json!({
        "available": !values.is_empty(),
        "busy": busy,
        "total": values.len(),
        "memberCount": players,
        "voiceCount": voice_count,
        "noteCount": note_count,
        "start": range.start + 1,
        "originSeconds": o.origin,
        "frameSeconds": 0.005,
        "valuesHz": &values[range]
    }))
}
