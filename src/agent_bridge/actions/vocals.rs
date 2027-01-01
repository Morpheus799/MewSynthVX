use super::*;
use crate::synthesis::plan::OwnerId;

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
    let window = curves::window(&q.args, p, r)?.map(|w| w.seconds);
    let generation = s.publication_generation();
    if q.args["generation"]
        .as_str()
        .is_some_and(|v| v != generation)
    {
        return Err(Failure(
            "STALE_GENERATION",
            "Rendered data changed. Restart pagination.",
        ));
    }
    let note = q.args["noteId"]
        .as_str()
        .map(str::parse::<u64>)
        .transpose()
        .map_err(|_| INVALID)?;
    let mut published = false;
    let mut rows = Vec::new();
    let mut total = 0;
    let wanted = page(q, usize::MAX);
    let key = if q.action == "get_rendered_phonemes" {
        for snapshot in s
            .phonemes(owner)
            .filter(|x| x.input.matches_project(p, t, r, g))
        {
            published = true;
            for phone in snapshot.phones.0.iter() {
                if note.is_some_and(|id| phone.source.is_none_or(|v| v.note_id != id))
                    || window.as_ref().is_some_and(|w| {
                        w.is_empty() || phone.end_seconds <= w.start || phone.start_seconds >= w.end
                    })
                {
                    continue;
                }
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
            published = true;
            let frame = |seconds: f64| {
                (((seconds - pitch.start_seconds) / pitch.frame_seconds).ceil() as usize)
                    .min(pitch.values.len())
            };
            let mut a = p.time.seconds_at(piece.range.start);
            let mut b = p.time.seconds_at(piece.range.end);
            if let Some(w) = &window {
                a = a.max(w.start);
                b = b.min(w.end);
            }
            let start = frame(a);
            let count = frame(b).saturating_sub(start);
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
    Ok(
        json!({"available":total>0,"published":published,"generation":generation,"busy":s.is_busy(),
        "total":total,"returned":rows.len(),"nextStart":(wanted.end<total).then_some(wanted.end+1),(key):rows}),
    )
}
