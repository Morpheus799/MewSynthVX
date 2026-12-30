use super::*;
use crate::{model::Parameter, synthesis::plan::OwnerId};

pub(in crate::agent_bridge) fn parameters() -> Value {
    json!(Parameter::ALL.map(|p| {
        let (min, max) = p.range();
        json!({"key":p.key(),"min":min,"max":max,"default":p.default_value()})
    }))
}

pub(in crate::agent_bridge) fn voices(s: &Runtime) -> Vec<Value> {
    s.library
        .catalog()
        .into_iter()
        .flat_map(|c| &c.entries)
        .filter(|v| v.availability.is_loadable() && v.family.is_some())
        .map(|v| {
            json!({"databaseId":v.database_id,"revision":v.revision.to_string(),
            "name":v.display_name,"languages":v.languages,
            "vocalModes":v.configuration.as_ref().map(|c|c.vocal_mode_names()).unwrap_or_default()})
        })
        .collect()
}

pub(in crate::agent_bridge) fn context(e: &Editor) -> Value {
    let t = e.current_track();
    let selected = e
        .selected
        .iter()
        .take(4096)
        .map(u64::to_string)
        .collect::<Vec<_>>();
    json!({"trackIndex":e.project.tracks.iter().position(|t|t.id==e.track).map(|i|i+1),
        "groupIndex":t.references().position(|r|Some(r.id)==e.reference).map(|i|i+1),
        "selectedTracks":e.project.tracks.iter().enumerate().filter(|(_,t)|e.selected_tracks.contains(&t.id)).map(|(i,_)|i+1).collect::<Vec<_>>(),
        "selectedNoteIds":selected,"selectedNoteCount":e.selected.len(),
        "playhead":e.transport.position,"playing":e.transport.playing,"quarter":QUARTER})
}

pub(super) fn rendered(q: &Request, p: &Project, t: &Track, s: &Runtime) -> Result<Value> {
    if t.is_instrument() || t.is_instrumental() {
        return Err(Failure("WRONG_TRACK_TYPE", "Vocal track required"));
    }
    let (r, g) = group(p, t, index(q, "groupIndex"))?;
    let owner = OwnerId::new(r.id);
    let mut rows = Vec::new();
    let mut total = 0;
    let wanted = page(q, usize::MAX);
    let key = if q.action == "get_rendered_phonemes" {
        for snapshot in s
            .phonemes(owner)
            .filter(|x| x.input.matches_project(p, t, r, g))
        {
            for phone in snapshot.phones.0.iter() {
                if wanted.contains(&total) {
                    rows.push(json!({"noteId":phone.source.map(|x|x.note_id.to_string()),"phoneIndex":phone.source.map(|x|x.phone_index+1),
                        "symbol":bounded(&phone.token),"language":bounded(&phone.language),
                        "start":phone.start_seconds,"end":phone.end_seconds,"strength":phone.strength,
                        "predictedStart":phone.predicted_start_seconds,"predictedEnd":phone.predicted_end_seconds,
                        "fallback":phone.dictionary_fallback,"error":phone.error.is_some()}));
                }
                total += 1;
            }
        }
        "phonemes"
    } else {
        for piece in s
            .visuals(owner)
            .flat_map(|v| v.pieces())
            .filter(|x| x.snapshot.input.matches_project(p, t, r, g))
        {
            let pitch = &piece.snapshot.data.pitch;
            if pitch.frame_seconds <= 0.0 {
                continue;
            }
            let frame = |position| {
                (((p.time.seconds_at(position) - pitch.start_seconds) / pitch.frame_seconds).ceil()
                    as usize)
                    .min(pitch.values.len())
            };
            let start = frame(piece.range.start);
            let count = frame(piece.range.end).saturating_sub(start);
            for offset in
                wanted.start.saturating_sub(total)..wanted.end.saturating_sub(total).min(count)
            {
                let i = start + offset;
                let value = pitch.values[i];
                rows.push(json!({"seconds":pitch.start_seconds+i as f64*pitch.frame_seconds,"midi":value.is_finite().then_some(value)}));
            }
            total += count;
        }
        "frames"
    };
    Ok(json!({"available":total>0,"busy":s.is_busy(),"total":total,(key):rows}))
}
