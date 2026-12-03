//! A request as a provider call (D2): the mode its inputs need, the template variables, the endpoint and the body.

use serde_json::{Map, Value};

use crate::catalog::template::{self, Vars};
use crate::catalog::{Kind, Mode, ModeKind, Model};
use crate::job::Request;
use crate::providers::{GenError, Result};

/// The inputs of a request, ready to send: uploaded URLs (or `data:` URIs for a legacy first-frame image).
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Inputs {
    pub images: Vec<String>,
    pub videos: Vec<String>,
    pub audios: Vec<String>,
    pub first: Option<String>,
    pub last: Option<String>,
    pub source_video: Option<String>,
    pub source_audio: Option<String>,
}

impl Inputs {
    /// The legacy `image` of a request as a `data:` URI: the first frame of a video, the reference of an image.
    pub fn legacy(kind: Kind, req: &Request) -> Result<Inputs> {
        let mut i = Inputs::default();
        if let Some(path) = &req.image {
            let uri = crate::providers::data_uri(path)?;
            if kind == Kind::Video {
                i.first = Some(uri);
            } else {
                i.images.push(uri);
            }
        }
        Ok(i)
    }

    fn has_refs(&self) -> bool {
        !(self.images.is_empty() && self.videos.is_empty() && self.audios.is_empty())
    }
}

/// The mode the inputs need: a source clip, else first + last frames, else a first frame, else references, else text.
pub fn wanted_mode(i: &Inputs) -> ModeKind {
    if i.source_video.is_some() {
        ModeKind::SourceVideo
    } else if i.source_audio.is_some() {
        ModeKind::SourceAudio
    } else if i.first.is_some() && i.last.is_some() {
        ModeKind::FirstLast
    } else if i.first.is_some() {
        ModeKind::FirstFrame
    } else if i.has_refs() {
        ModeKind::References
    } else {
        ModeKind::Text
    }
}

/// The model's mode for these inputs, or a refusal that names what the model takes.
pub fn select<'m>(model: &'m Model, i: &Inputs) -> Result<&'m Mode> {
    let want = wanted_mode(i);
    model.mode(want).ok_or_else(|| {
        let has: Vec<&str> = model.modes.iter().map(|m| m.mode.as_str()).collect();
        GenError::new(
            "model.mode",
            format!("{} has no {} mode (it takes: {})", model.label, want.as_str(), has.join(", ")),
        )
    })
}

/// Rewrites our reference tags (`@Image1`, `@Video2`, `@Audio1`) into the provider's format (`ref_tag` with `{n}`
/// and, when present, `{kind}` / `{Kind}`).
pub fn provider_prompt(model: &Model, prompt: &str) -> String {
    let Some(fmt) = model.caps.ref_tag.as_deref() else { return prompt.to_string() };
    let mut out = String::with_capacity(prompt.len());
    let mut rest = prompt;
    while let Some(at) = rest.find('@') {
        out.push_str(&rest[..at]);
        let after = &rest[at + 1..];
        let tag = crate::refs::TAG_KINDS.iter().find_map(|(word, kind)| {
            let digits: String = after.strip_prefix(word)?.chars().take_while(char::is_ascii_digit).collect();
            (!digits.is_empty()).then(|| (word.len() + digits.len(), *kind, digits))
        });
        match tag {
            Some((len, kind, n)) => {
                out.push_str(&fmt.replace("{n}", &n).replace("{kind}", kind).replace("{Kind}", &capitalized(kind)));
                rest = &after[len..];
            }
            None => {
                out.push('@');
                rest = after;
            }
        }
    }
    out.push_str(rest);
    out
}

fn capitalized(s: &str) -> String {
    let mut c = s.chars();
    c.next().map(|f| f.to_uppercase().chain(c).collect()).unwrap_or_default()
}

/// The template variables of a request.
pub fn vars(model: &Model, req: &Request, aspect: &str, i: &Inputs) -> Vars {
    let mut v = Map::new();
    let mut put = |k: &str, x: Value| {
        if !x.is_null() {
            v.insert(k.to_string(), x);
        }
    };
    put("prompt", provider_prompt(model, &req.prompt).into());
    if let Some(n) = req.negative.as_deref().filter(|n| !n.is_empty()) {
        put("negative", n.into());
    }
    put("seed", req.seed.map(Value::from).unwrap_or(Value::Null));
    put("aspect", aspect.into());
    put("duration", req.duration.map(Value::from).unwrap_or(Value::Null));
    put("resolution", req.resolution.clone().map(Value::from).unwrap_or(Value::Null));
    put("audio", req.audio.map(Value::from).unwrap_or(Value::Null));
    put("speed", req.speed.map(Value::from).unwrap_or(Value::Null));
    put("stability", req.stability.map(Value::from).unwrap_or(Value::Null));
    put("style", req.style.map(Value::from).unwrap_or(Value::Null));
    put("instrumental", req.instrumental.into());
    put("language", req.language.clone().map(Value::from).unwrap_or(Value::Null));
    put("voice", req.voice.clone().map(Value::from).unwrap_or(Value::Null));
    for (word, list) in [("image", &i.images), ("video", &i.videos), ("audio", &i.audios)] {
        for (n, url) in list.iter().enumerate() {
            put(&format!("{word}{}", n + 1), url.clone().into());
        }
        if !list.is_empty() {
            put(&format!("{word}s"), list.clone().into());
        }
    }
    put("firstFrame", i.first.clone().map(Value::from).unwrap_or(Value::Null));
    put("lastFrame", i.last.clone().map(Value::from).unwrap_or(Value::Null));
    put("sourceVideo", i.source_video.clone().map(Value::from).unwrap_or(Value::Null));
    put("sourceAudio", i.source_audio.clone().map(Value::from).unwrap_or(Value::Null));
    for (k, x) in &req.settings {
        if model.settings.iter().any(|s| &s.key == k) {
            put(&format!("setting.{k}"), x.clone());
        }
    }
    for s in &model.settings {
        if !req.settings.contains_key(&s.key) && !s.default.is_null() {
            put(&format!("setting.{}", s.key), s.default.clone());
        }
    }
    v
}

/// A filled call: the mode, the endpoint path (placeholders filled) and the body.
#[derive(Debug, Clone, PartialEq)]
pub struct Call {
    pub mode: ModeKind,
    pub endpoint: String,
    pub body: Value,
    pub output: Option<String>,
}

/// Turns a request into its call. `extra` adds variables the adapter knows (the resolved voice id).
pub fn call(model: &Model, req: &Request, aspect: &str, i: &Inputs, extra: &Vars) -> Result<Call> {
    let mode = select(model, i)?;
    let mut v = vars(model, req, aspect, i);
    v.extend(extra.clone());
    let endpoint = template::render_path(&mode.endpoint, &v).ok_or_else(|| {
        GenError::new(
            "model.invalid",
            format!("{}: the endpoint {} has an unset placeholder", model.label, mode.endpoint),
        )
    })?;
    let body = template::render(&mode.body, &v).unwrap_or(Value::Object(Map::new()));
    Ok(Call { mode: mode.mode, endpoint, body, output: mode.output.clone() })
}
