use super::*;
use crate::model::{Automation, Parameter};
use std::ops::Range;

const WINDOW: Failure = Failure(
    "INVALID_RANGE",
    "Specify increasing startBar/endBar OR startSeconds/endSeconds, end exclusive",
);

pub(super) struct Window {
    pub ticks: Range<i64>,
    pub seconds: Range<f64>,
}

pub(super) fn window(args: &Value, p: &Project, r: &GroupRef) -> Result<Option<Window>> {
    let axis = &p.time;
    let (ticks, seconds) = match (
        args["startBar"].as_i64(),
        args["endBar"].as_i64(),
        args["startSeconds"].as_f64(),
        args["endSeconds"].as_f64(),
    ) {
        (None, None, None, None) => return Ok(None),
        (Some(a), Some(b), None, None) if a >= 1 && a < b && b <= i32::MAX as i64 => {
            let ticks = axis.bar_position((a - 1) as i32)..axis.bar_position((b - 1) as i32);
            let seconds = axis.seconds_at(ticks.start)..axis.seconds_at(ticks.end);
            (ticks, seconds)
        }
        (None, None, Some(a), Some(b)) if a >= 0. && a < b && b < axis.seconds_at(i64::MAX / 2) => {
            let ceil = |s: f64| {
                let tick = axis.position_at(s);
                if axis.seconds_at(tick) < s {
                    tick.saturating_add(1)
                } else {
                    tick
                }
            };
            (ceil(a)..ceil(b), a..b)
        }
        _ => return Err(WINDOW),
    };
    if seconds.is_empty() {
        return Err(WINDOW);
    }
    let begin = r.blick_absolute_begin;
    let end = r.visible_end();
    let start = ticks.start.clamp(begin, end);
    let stop = ticks.end.clamp(begin, end);
    Ok(Some(Window {
        ticks: start.saturating_sub(r.blick_offset)..stop.saturating_sub(r.blick_offset),
        seconds: seconds.start.max(axis.seconds_at(begin))..seconds.end.min(axis.seconds_at(end)),
    }))
}

pub(super) fn read_curve(q: &Request, p: &Project, t: &Track, s: &Runtime) -> Result<Value> {
    if t.is_instrumental() || t.is_instrument() {
        return Err(Failure("WRONG_TRACK_TYPE", "Vocal track required"));
    }
    let (r, g) = group(p, t, index(q, "groupIndex"))?;
    let key = q.args["key"].as_str().ok_or(INVALID)?;
    let param = super::super::script::api::parameter(key.to_owned()).map_err(|_| {
        Failure(
            "UNKNOWN_PARAMETER",
            "Unknown curve key. Check get_parameters.",
        )
    })?;
    let window = window(&q.args, p, r)?;
    let voices = Voices::new(s);
    let singer = voices.resolve(t, r);
    let supported = singer.map(|singer| match &param {
        Parameter::VocalMode(_) => {
            singer.modes_ready && singer.vocal_modes.iter().any(|n| n == param.label())
        }
        _ => super::super::voices::unsupported(&param, singer.family, voices.settings).is_none(),
    });
    let existing = g.automation(&param);
    if existing.is_none() && matches!(param, Parameter::VocalMode(_)) && supported == Some(false) {
        return Err(Failure(
            "UNKNOWN_PARAMETER",
            "Vocal mode is absent from the group and the current singer catalogue.",
        ));
    }
    let empty = Automation::default();
    let a = existing.unwrap_or(&empty);
    let pts = &a.points;
    let default = param.default_value();
    let sample = |x| a.sample(x, default as f32);
    let mut result = json!({"key":key,"exists":existing.is_some(),"empty":pts.is_empty(),"offset":r.blick_offset,
        "mode":a.mode,"default":default,"range":super::super::voices::curve_range(&param,singer,voices.settings),
        "supported":supported});
    let (lo, hi) = if let Some(window) = window {
        let x = window.ticks;
        result["first"] = json!(x.start);
        result["endExclusive"] = json!(x.end);
        if !x.is_empty() {
            result["boundaryValues"] = json!([sample(x.start), sample(x.end)]);
        }
        (
            pts.partition_point(|v| v.0 < x.start),
            pts.partition_point(|v| v.0 < x.end),
        )
    } else {
        (0, pts.len())
    };
    if q.args["includeNeighbors"] == true {
        result["leadingNeighbors"] = json!(&pts[lo.saturating_sub(2)..lo]);
        result["trailingNeighbors"] = json!(&pts[hi..(hi + 2).min(pts.len())]);
    }
    let total = hi - lo;
    let skip = index(q, "start").min(total);
    let mut n = (total - skip).min(q.args["limit"].as_u64().unwrap_or(512) as usize);
    result["total"] = json!(total);
    result["start"] = json!(skip + 1);
    loop {
        result["points"] = json!(&pts[lo + skip..lo + skip + n]);
        result["returned"] = json!(n);
        result["nextStart"] = json!((skip + n < total).then_some(skip + n + 1));
        // Keep room for the request/session UUIDs and revision envelope.
        if serde_json::to_vec(&result).map_err(|_| INVALID)?.len() <= 252 * 1024 {
            return Ok(result);
        }
        if n <= 1 {
            return Err(Failure(
                "RESPONSE_LIMIT",
                "Curve page exceeds the bridge response limit",
            ));
        }
        n /= 2;
    }
}
