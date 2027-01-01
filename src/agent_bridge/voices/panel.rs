use super::*;
use crate::{model::project_vocal_modes, synthesis::parameters::VOICE_CONTROLS};

fn property<'a>(r: &'a GroupRef, key: &str) -> Option<&'a Value> {
    r.extra
        .get("voice")?
        .get(key)
        .filter(|v| !v.is_null() && v.as_str() != Some("default"))
}

impl Voices {
    pub(in crate::agent_bridge) fn panel_parameters(&self, track: &Track, r: &GroupRef) -> Value {
        let main = &track.main_ref;
        let singer = self.resolve(track, r);
        let mut stored = json!({});
        let mut effective = json!({});
        let mut source = json!({});
        for spec in VOICE_CONTROLS {
            let key = spec.key;
            let local = property(r, key).and_then(Value::as_f64);
            let base = property(main, key).and_then(Value::as_f64);
            if let Some(value) = local {
                stored[key] = json!(value);
            }
            let supported = singer.is_none_or(|s| s.panel_limit(spec, self.settings).is_some());
            source[key] = json!(if !supported {
                "unsupported"
            } else if local.is_some() && r.id != track.main_ref.id {
                "group"
            } else if base.is_some() {
                "track"
            } else {
                "default"
            });
            effective[key] = if supported {
                json!(local.or(base).unwrap_or(0.0))
            } else {
                Value::Null
            };
        }
        json!({"stored":stored,"effective":effective,"source":source})
    }

    pub(in crate::agent_bridge) fn panel_modes(&self, track: &Track, r: &GroupRef) -> Value {
        let singer = self.resolve(track, r);
        let inherited = r.id != track.main_ref.id
            && property(r, "vocalModeInherited")
                .and_then(Value::as_bool)
                .unwrap_or_else(|| singer.is_some_and(|s| s.family == VoiceFamily::Sv1));
        let target = if inherited { &track.main_ref } else { r };
        let modes = |reference: &GroupRef, low, high| {
            property(reference, "vocalModeParams")
                .map(|v| project_vocal_modes(v, low, high))
                .unwrap_or_default()
        };
        let (low, high) = self.settings.style_range();
        let mut effective = modes(target, low, high);
        if let Some(singer) = singer {
            effective.retain(|key, _| singer.vocal_modes.contains(key));
        }
        json!({"stored":modes(r,-300.,300.),"effective":effective,"inherited":inherited,
            "source":if inherited || r.id==track.main_ref.id {"track"} else {"group"}})
    }
}
