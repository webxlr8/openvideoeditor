//! Request templates (D2): JSON with placeholders that map our request fields to a provider's keys. A template can
//! only place values; it cannot run code.
//!
//! - `"{name}"` as a whole string is replaced by the variable's value with its JSON type; when the variable is not
//!   set, the key (or array element) is left out.
//! - `"…{name}…"` inside a longer string is replaced by the value's text; an unset variable leaves the key out.
//! - `{"$var": name, "default": v, "map": {text: v, "*": v}, "clamp": [lo, hi], "scale": n, "round": true,
//!   "format": "{}s"}` applies, in this order: the default when unset, the map (by the value's text, `*` for any other),
//!   the clamp, the scale, rounding to a whole number and the format. Without a value or default, the key is left out.
//! - Anything else is copied as it is.

use serde_json::{Map, Value};

/// Template variables: `prompt`, `negative`, `seed`, `aspect`, `duration`, `resolution`, `audio`, `voice`,
/// `speed`, `stability`, `style`, `instrumental`, `image1`…, `video1`…, `audio1`…, `images`, `videos`, `audios`,
/// `firstFrame`, `lastFrame`, `sourceVideo`, `sourceAudio`, `language`, `setting.<key>`.
pub type Vars = Map<String, Value>;

/// The variable names a template may use (for the format documentation and template checks).
pub const VARIABLES: &[(&str, &str)] = &[
    ("prompt", "the prompt, with reference tags in the provider's format"),
    ("negative", "what to avoid (left out when empty)"),
    ("seed", "the seed, a whole number"),
    ("aspect", "the aspect ratio, such as 16:9"),
    ("duration", "seconds of output, when the request sets it"),
    ("resolution", "the output resolution, such as 1080p"),
    ("audio", "true or false: whether the model makes sound (models with an audio toggle)"),
    ("voice", "the voice id (voice models)"),
    ("speed", "voice speed"),
    ("stability", "voice stability"),
    ("style", "voice style"),
    ("instrumental", "true for music without vocals"),
    ("language", "the target language code (dubbing)"),
    ("image1, image2, …", "image references in order (uploaded URLs)"),
    ("video1, …", "video references in order"),
    ("audio1, …", "audio references in order"),
    ("images, videos, audios", "all references of a kind, as a list"),
    ("firstFrame, lastFrame", "frame images (uploaded URLs)"),
    ("sourceVideo, sourceAudio", "the clip to change (uploaded URL)"),
    ("setting.<key>", "a typed setting of the model"),
];

fn text(v: &Value) -> String {
    match v {
        Value::String(s) => s.clone(),
        other => other.to_string(),
    }
}

/// The variable a whole-string placeholder names (`"{prompt}"` → `prompt`).
fn whole(s: &str) -> Option<&str> {
    let inner = s.strip_prefix('{')?.strip_suffix('}')?;
    (!inner.is_empty() && inner.chars().all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '.')).then_some(inner)
}

fn interpolate(s: &str, vars: &Vars) -> Option<String> {
    let mut out = String::with_capacity(s.len());
    let mut rest = s;
    while let Some(open) = rest.find('{') {
        out.push_str(&rest[..open]);
        let after = &rest[open..];
        let Some(close) = after.find('}') else {
            out.push_str(after);
            return Some(out);
        };
        match whole(&after[..=close]) {
            Some(name) => out.push_str(&text(vars.get(name).filter(|v| !v.is_null())?)),
            None => out.push_str(&after[..=close]),
        }
        rest = &after[close + 1..];
    }
    out.push_str(rest);
    Some(out)
}

fn number(v: &Value) -> Option<f64> {
    v.as_f64().or_else(|| v.as_str().and_then(|s| s.trim().parse().ok()))
}

fn var(spec: &Map<String, Value>, vars: &Vars) -> Option<Value> {
    let name = spec.get("$var")?.as_str()?;
    let mut v = vars.get(name).filter(|v| !v.is_null()).cloned().or_else(|| spec.get("default").cloned())?;
    if let Some(map) = spec.get("map").and_then(Value::as_object) {
        v = map.get(&text(&v)).or_else(|| map.get("*")).cloned()?;
    }
    if let Some([lo, hi]) = spec.get("clamp").and_then(Value::as_array).map(Vec::as_slice)
        && let (Some(x), Some(lo), Some(hi)) = (number(&v), lo.as_f64(), hi.as_f64())
    {
        v = Value::from(x.clamp(lo, hi));
    }
    if let (Some(k), Some(x)) = (spec.get("scale").and_then(Value::as_f64), number(&v)) {
        v = Value::from(x * k);
    }
    if spec.get("round").and_then(Value::as_bool) == Some(true)
        && let Some(x) = number(&v)
    {
        v = Value::from(x.round() as i64);
    }
    if let Some(f) = spec.get("format").and_then(Value::as_str) {
        v = Value::String(f.replace("{}", &text(&v)));
    }
    Some(v)
}

/// Fills a template; `None` when the whole value is left out.
pub fn render(t: &Value, vars: &Vars) -> Option<Value> {
    match t {
        Value::String(s) => match whole(s) {
            Some(name) => vars.get(name).filter(|v| !v.is_null()).cloned(),
            None if s.contains('{') => interpolate(s, vars).map(Value::String),
            None => Some(t.clone()),
        },
        Value::Object(o) if o.contains_key("$var") => var(o, vars),
        Value::Object(o) => {
            Some(Value::Object(o.iter().filter_map(|(k, v)| render(v, vars).map(|v| (k.clone(), v))).collect()))
        }
        Value::Array(a) => Some(Value::Array(a.iter().filter_map(|v| render(v, vars)).collect())),
        other => Some(other.clone()),
    }
}

/// Fills an endpoint path (`v1/text-to-speech/{voice}`); every placeholder must be set, and a value cannot add path
/// segments or a query.
pub fn render_path(path: &str, vars: &Vars) -> Option<String> {
    let mut safe = Vars::new();
    for (k, v) in vars {
        let t = text(v);
        if !t.is_empty() && t.chars().all(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '_' | '.')) {
            safe.insert(k.clone(), Value::String(t));
        }
    }
    interpolate(path, &safe)
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    fn vars(v: Value) -> Vars {
        v.as_object().unwrap().clone()
    }

    #[test]
    fn placeholders_fill_or_drop() {
        let t = json!({
            "prompt": "{prompt}", "seed": "{seed}", "neg": "{negative}", "d": "{duration}s",
            "size": {"$var": "aspect", "map": {"1:1": "square", "*": "wide"}},
            "ms": {"$var": "duration", "default": 30, "clamp": [3, 600], "scale": 1000, "round": true},
            "speed": {"$var": "speed", "clamp": [0.7, 1.2]},
            "list": ["{image1}", "{image2}"], "n": 1, "nested": {"x": "{style}"}
        });
        let out = render(
            &t,
            &vars(
                json!({"prompt": "a fox", "seed": 7, "aspect": "1:1", "duration": 4.0, "speed": 2.0, "image1": "u1"}),
            ),
        )
        .unwrap();
        assert_eq!(
            out,
            json!({"prompt": "a fox", "seed": 7, "d": "4.0s", "size": "square", "ms": 4000, "speed": 1.2, "list": ["u1"], "n": 1, "nested": {}})
        );
        let out = render(&t, &vars(json!({"prompt": "x", "aspect": "4:3"}))).unwrap();
        assert_eq!(out["size"], "wide");
        assert_eq!(out["ms"], 30000);
        assert!(out.get("d").is_none() && out.get("speed").is_none() && out.get("seed").is_none());
    }

    #[test]
    fn paths_cannot_grow_segments() {
        let v = vars(json!({"voice": "abc123", "evil": "../x", "q": "a?b"}));
        assert_eq!(render_path("v1/tts/{voice}", &v).as_deref(), Some("v1/tts/abc123"));
        assert_eq!(render_path("v1/tts/{evil}", &v), None);
        assert_eq!(render_path("v1/tts/{q}", &v), None);
        assert_eq!(render_path("v1/tts/{missing}", &v), None);
    }
}
