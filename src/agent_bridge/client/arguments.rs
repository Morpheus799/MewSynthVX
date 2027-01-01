use serde_json::{Value, json};

fn accepts(schema: &Value, value: &Value) -> bool {
    match schema["type"].as_str() {
        Some("boolean") => value.is_boolean(),
        Some("integer" | "number") => value.as_f64().is_some_and(|n| {
            (schema["type"] != "integer" || value.is_i64() || value.is_u64())
                && schema["minimum"].as_f64().is_none_or(|min| n >= min)
                && schema["maximum"].as_f64().is_none_or(|max| n <= max)
        }),
        Some("string") => value.as_str().is_some_and(|s| {
            let len = s.chars().count() as u64;
            schema["minLength"].as_u64().is_none_or(|min| len >= min)
                && schema["maxLength"].as_u64().is_none_or(|max| len <= max)
                && schema["enum"]
                    .as_array()
                    .is_none_or(|choices| choices.contains(value))
        }),
        _ => true,
    }
}

/// Never include supplied values (which may contain script source) in diagnostics.
pub fn argument_error(action: &str, schema: &Value, args: &Value) -> Option<Value> {
    let fields = args.as_object()?;
    let mut missing: Vec<_> = schema["required"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(Value::as_str)
        .filter(|&k| !fields.contains_key(k))
        .collect();
    let mut unknown = Vec::new();
    let mut invalid = Vec::new();
    let mut issues = Vec::new();
    for (key, value) in fields {
        let rule = &schema["properties"][key];
        if rule.is_null() {
            unknown.push(key.chars().take(128).collect::<String>());
        } else if !accepts(rule, value)
            || (key == "code"
                && value.as_str().is_some_and(|v| {
                    v.trim().is_empty() || v.len() > super::CODE_LIMIT || v.contains('\0')
                }))
        {
            invalid.push(key.as_str());
            issues.push(format!("{key} expected {rule}"));
        }
    }
    if schema.get("oneOf").is_some()
        && fields.contains_key("code") == fields.contains_key("previewToken")
    {
        issues.push("provide exactly one of code or previewToken".into());
    }
    const BARS: [&str; 2] = ["startBar", "endBar"];
    const SECONDS: [&str; 2] = ["startSeconds", "endSeconds"];
    let bars = BARS.iter().any(|&k| fields.contains_key(k));
    let secs = SECONDS.iter().any(|&k| fields.contains_key(k));
    // A revision and an MCP project binding alone still request global status.
    let scoped_status = action == "get_synthesis_status"
        && (bars
            || secs
            || ["mode", "trackIndex", "paddingMs"]
                .iter()
                .any(|&k| fields.contains_key(k)));
    let audio =
        scoped_status || matches!(action, "render_audio_range" | "preview_render_audio_range");
    if scoped_status && !fields.contains_key("mode") {
        missing.push("mode");
    }
    if audio {
        match fields.get("mode").and_then(Value::as_str) {
            Some("mix") if fields.contains_key("trackIndex") => {
                if !invalid.contains(&"trackIndex") {
                    invalid.push("trackIndex");
                }
                issues.push("omit trackIndex for mix".into());
            }
            Some("vocal" | "dry" | "instrument")
                if !fields.contains_key("trackIndex") && !missing.contains(&"trackIndex") =>
            {
                missing.push("trackIndex")
            }
            _ => {}
        }
    }
    match (bars, secs) {
        (true, true) => issues.push("use only one time coordinate pair".into()),
        (true, false) | (false, true) => {
            let pair = if bars { BARS } else { SECONDS };
            missing.extend(pair.into_iter().filter(|&key| !fields.contains_key(key)));
            if let (Some(start), Some(end)) = (args[pair[0]].as_f64(), args[pair[1]].as_f64())
                && start >= end
            {
                if !invalid.contains(&pair[1]) {
                    invalid.push(pair[1]);
                }
                issues.push(format!("{} must exceed {}", pair[1], pair[0]));
            }
        }
        _ => {}
    }
    if !missing.is_empty() {
        issues.push(format!("missing {}", missing.join(", ")));
    }
    if !unknown.is_empty() {
        issues.push(format!("unknown {}", unknown.join(", ")));
    }
    let needs_window = audio && !bars && !secs;
    if needs_window {
        issues.push("provide startBar/endBar or startSeconds/endSeconds".into());
        // Offer one valid completion in missingKeys, without requiring both pairs.
        missing.extend(BARS);
    }
    if issues.is_empty() {
        return None;
    }
    let mut error = json!({"code":"CLIENT_ERROR","message":format!("Invalid arguments for {action}: {}",issues.join(". ")),
        "missingKeys":missing,"unknownKeys":unknown,"invalidKeys":invalid});
    if needs_window {
        error["missingWindowOptions"] = json!([BARS, SECONDS]);
    }
    Some(json!({"ok":false,"error":error}))
}
