use super::{Preview, Project, ScriptResult, Value, api::State, json};
use crate::{
    i18n::t,
    model::{Note, Track},
};
use std::collections::HashMap;

// Translate the approval dialog only. The bridge summary keeps its API keys,
// and model-defined names, lyrics and other project text stay verbatim.
fn field_label(key: &str) -> String {
    if let Some(name) = key.strip_prefix("vocalModeParams.") {
        return format!("{} · {name}", t("Vocal Mode"));
    }
    let label = match key {
        "gainDecibel" => "Gain (dB)",
        "pan" => "Pan",
        "solo" => "Solo",
        "mute" => "Mute",
        "vocalModeInherited" => "Inherit track vocal modes",
        _ => {
            if let Some(spec) = crate::synthesis::parameters::VOICE_CONTROLS.iter().find(|s| s.key == key) {
                spec.label
            } else if let Some(parameter) = crate::model::Parameter::ALL.iter().find(|p| p.key() == key) {
                return format!("{} ({key})", t(parameter.label()));
            } else {
                return key.to_owned();
            }
        }
    };
    format!("{} ({key})", t(label))
}

fn panel_changes(previous: Option<&Value>, current: Option<&Value>) -> Vec<(String, Value, Value)> {
    let mut changes = Vec::new();
    let mut compare = |key: String, a: Option<&Value>, b: Option<&Value>| {
        if a != b {
            changes.push((
                key,
                a.cloned().unwrap_or_default(),
                b.cloned().unwrap_or_default(),
            ));
        }
    };
    for key in crate::synthesis::parameters::VOICE_CONTROLS
        .iter()
        .map(|s| s.key)
        .chain(["vocalModeInherited"])
    {
        compare(
            key.into(),
            previous.and_then(|v| v.get(key)),
            current.and_then(|v| v.get(key)),
        );
    }
    let a = previous
        .and_then(|v| v.get("vocalModeParams"))
        .and_then(Value::as_object);
    let b = current
        .and_then(|v| v.get("vocalModeParams"))
        .and_then(Value::as_object);
    let names = a
        .into_iter()
        .chain(b)
        .flat_map(|m| m.keys())
        .collect::<std::collections::BTreeSet<_>>();
    for name in names {
        compare(
            format!("vocalModeParams.{name}"),
            a.and_then(|m| m.get(name)),
            b.and_then(|m| m.get(name)),
        );
    }
    changes
}

fn label(n: &Note) -> String {
    format!(
        "{} + {} · {} · {} · {} · {}",
        n.onset,
        n.duration,
        n.pitch,
        match n.musical_type.as_str() {
            "singing" => t("Sing"),
            "rap" => t("Rap"),
            other => other,
        },
        n.lyrics.chars().take(24).collect::<String>(),
        n.phonemes.chars().take(24).collect::<String>()
    )
}
fn singer(t: &Track) -> String {
    let d = &t.main_ref.database;
    format!(
        "{} {}",
        d["name"].as_str().unwrap_or(""),
        d["version"].as_str().unwrap_or("")
    )
}
pub(super) fn describe(before: &Project, state: &State) -> ScriptResult<(Value, Preview)> {
    let after = &state.project;
    let mut preview = Preview {
        title: "Apply agent script?",
        track: t("Current project").into(),
        location: None,
        changes: vec![],
    };
    let mut regions = super::super::activity::Regions::default();
    let mut tracks = Vec::new();
    let mut groups = Vec::new();
    let mut added = 0;
    let mut removed = 0;
    let mut modified = 0;
    let mut curves = 0;
    if before.time != after.time {
        let axis = |p: &Project| {
            format!(
                "{} BPM · {}/{} · {} + {}",
                p.time.tempo[0].bpm,
                p.time.meter[0].numerator,
                p.time.meter[0].denominator,
                p.time.tempo.len(),
                p.time.meter.len()
            )
        };
        for mark in &after.time.tempo {
            if before
                .time
                .tempo
                .binary_search_by_key(&mark.position, |m| m.position)
                .ok()
                .is_none_or(|i| before.time.tempo[i] != *mark)
            {
                regions.mark(0, mark.position, mark.position)
            }
        }
        for mark in &after.time.meter {
            if before
                .time
                .meter
                .binary_search_by_key(&mark.index, |m| m.index)
                .ok()
                .is_none_or(|i| before.time.meter[i] != *mark)
            {
                let at = after.time.bar_position(mark.index);
                regions.mark(0, at, at)
            }
        }
        preview.change("Tempo and meter", axis(before), axis(after));
    }
    for (i, track) in after.tracks.iter().enumerate() {
        let old = before.tracks.get(i);
        let renamed = old.is_none_or(|x| x.name != track.name);
        let mix = old.is_some_and(|x| x.mixer != track.mixer)
            || old.is_none() && track.mixer != Track::new(0).mixer;
        let voice = old.map_or_else(
            || track.main_ref.database.get("id").is_some(),
            |x| {
                x.references()
                    .zip(track.references())
                    .any(|(a, b)| a.database != b.database)
            },
        );
        if renamed || mix || voice {
            let ix = i + 1;
            regions.tracks.push(ix);
            if renamed {
                preview.change(
                    "Track name",
                    format!("#{ix} {}", old.map_or("", |x| x.name.as_str())),
                    &track.name,
                )
            }
            if mix {
                for key in ["gainDecibel", "pan", "solo", "mute"] {
                    let prev = old.and_then(|x| x.mixer.get(key));
                    if prev != track.mixer.get(key) {
                        preview.change(
                            "Track mixer",
                            format!("#{ix} {} {}", field_label(key), prev.unwrap_or(&Value::Null)),
                            &track.mixer[key],
                        );
                    }
                }
            }
            if voice {
                preview.change(
                    "Singer for all groups",
                    format!("#{ix} {}", old.map(singer).unwrap_or_default()),
                    singer(track),
                )
            }
            tracks.push(json!({"trackIndex":ix,"name":track.name,"new":old.is_none(),"mixerChanged":mix,"voiceChanged":voice}));
        }
    }
    for &(ti, gi) in &state.touched {
        let track = &after.tracks[ti - 1];
        let r = track.references().nth(gi - 1).ok_or("Missing reference")?;
        let next = after.group(&r.group_id).ok_or("Missing group")?;
        let prev = before.group(&r.group_id);
        let old_reference = before
            .tracks
            .get(ti - 1)
            .and_then(|t| t.references().nth(gi - 1));
        let panel = panel_changes(
            old_reference.and_then(|old| old.extra.get("voice")),
            r.extra.get("voice"),
        );
        if prev == Some(next) && panel.is_empty() {
            continue;
        }
        if !panel.is_empty() {
            if !regions.tracks.contains(&ti) {
                regions.tracks.push(ti);
            }
            for note in &next.notes {
                regions.note(ti, r, note);
            }
            for (key, old, new) in &panel {
                preview.change(
                    if key.starts_with("vocalMode") {
                        "Vocal Mode"
                    } else {
                        "Parameters"
                    },
                    format!("#{ti} · G{gi} {} = {old}", field_label(key)),
                    new,
                );
            }
        }
        let mut prior: HashMap<_, _> = prev
            .into_iter()
            .flat_map(|g| &g.notes)
            .map(|n| (n.id, n))
            .collect();
        let mut plus = 0;
        let mut edits = 0;
        let mut sample = None;
        for n in &next.notes {
            match prior.remove(&n.id) {
                None => {
                    regions.note(ti, r, n);
                    plus += 1;
                    sample.get_or_insert((String::new(), label(n)));
                }
                Some(old) if old != n => {
                    regions.note(ti, r, old);
                    regions.note(ti, r, n);
                    edits += 1;
                    sample.get_or_insert_with(|| {
                        let mut pair = (label(old), label(n));
                        if let Some(k) = n
                            .attributes
                            .keys()
                            .chain(old.attributes.keys())
                            .find(|k| n.attributes.get(*k) != old.attributes.get(*k))
                        {
                            let field = |note: &Note| {
                                format!(
                                    " · {k} = {}",
                                    note.attributes
                                        .get(k)
                                        .unwrap_or(&Value::Null)
                                        .to_string()
                                        .chars()
                                        .take(90)
                                        .collect::<String>()
                                )
                            };
                            pair.0.push_str(&field(old));
                            pair.1.push_str(&field(n));
                        }
                        pair
                    });
                }
                _ => {}
            }
        }
        for n in prior.values() {
            regions.note(ti, r, n)
        }
        let minus = prior.len();
        if let Some(old) = prior.values().next() {
            sample = Some((label(old), String::new()))
        }
        let key = format!("#{ti} · G{gi}");
        if let Some((old, new)) = sample {
            preview.change(
                "Notes (+ / − / edited)",
                &key,
                format!("+{plus} / −{minus} / {edits}"),
            );
            preview.change("Note sample", old, new);
        }
        added += plus;
        removed += minus;
        modified += edits;
        let mut keys = Vec::new();
        for (map, previous, prefix) in [
            (&next.parameters, prev.map(|g| &g.parameters), ""),
            (
                &next.vocal_modes,
                prev.map(|g| &g.vocal_modes),
                "vocalMode_",
            ),
        ] {
            for (name, a) in map {
                let old = previous.and_then(|v| v.get(name));
                if old == Some(a) || prev.is_none() && a.points.is_empty() {
                    continue;
                }
                let points = old.map_or(0, |x| x.points.len());
                curves += 1;
                let prior = old.map(|c| c.points.as_slice()).unwrap_or_default();
                if old.is_some_and(|old| old.mode != a.mode)
                    && let (Some(first), Some(last)) = (a.points.first(), a.points.last())
                {
                    regions.local(ti, r, first.0, last.0)
                }
                regions.curve(ti, r, prior, &a.points);
                // A cubic point also affects the slope of its adjacent segments.
                let neighbors = if a.mode == "cubic" || old.is_some_and(|c| c.mode == "cubic") {
                    2
                } else {
                    1
                };
                let shared = prior
                    .iter()
                    .zip(&a.points)
                    .take_while(|(x, y)| x == y)
                    .count();
                let suffix = prior[shared..]
                    .iter()
                    .rev()
                    .zip(a.points[shared..].iter().rev())
                    .take_while(|(x, y)| x == y)
                    .count();
                for pts in [prior, a.points.as_slice()] {
                    if !pts.is_empty() {
                        let l = shared.saturating_sub(neighbors);
                        let h = (pts.len() - suffix + neighbors).min(pts.len());
                        if l < h {
                            regions.local(ti, r, pts[l].0, pts[h - 1].0);
                        }
                    }
                }
                let change = shared;
                let point = |points: &[(i64, f64)]| {
                    points
                        .get(change)
                        .map(|(x, y)| format!(" · {x} = {y}"))
                        .unwrap_or_default()
                };
                let interpolation = match a.mode.as_str() {
                    "linear" => t("Linear interpolation"),
                    "cosine" => t("Cosine interpolation"),
                    "cubic" => t("Cubic spline interpolation"),
                    other => other,
                };
                let parameter = if prefix.is_empty() {
                    field_label(name)
                } else {
                    format!("{} · {name}", t("Vocal Mode"))
                };
                preview.change(
                    "Curve points",
                    format!("{key} {parameter} · {points}{}", point(prior)),
                    format!("{} · {}{}", a.points.len(), interpolation, point(&a.points)),
                );
                keys.push(
                    json!({"key":format!("{prefix}{name}"),"before":points,"after":a.points.len()}),
                );
            }
        }
        groups.push(json!({"trackIndex":ti,"groupIndex":gi,"added":plus,"removed":minus,"modified":edits,"curves":keys,
            "voiceControls":panel.iter().map(|(key,_,_)|key).collect::<Vec<_>>()}));
    }
    let summary = json!({"ranges":regions.spans,"tracks":tracks,"groups":groups,"timeChanged":before.time!=after.time,
        "notesAdded":added,"notesRemoved":removed,"notesModified":modified,"curvesChanged":curves});
    if preview.changes.len() > 512 || summary.to_string().len() > 96 * 1024 {
        return Err(
            "Too many changes for one review. Split this script into smaller edits.".into(),
        );
    }
    state.progress.update(|v| *v = regions);
    Ok((json!({"summary":summary}), preview))
}
