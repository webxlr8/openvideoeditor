//! AI actions on clips and AI transitions (D6, D7).
//!
//! - Visual results (upscale, reframe, lip sync, prompt edit, rerun, draft to enhance) land as a take: a pending
//!   placeholder on the lane directly above the source clip, over the same span. "Replace when done" instead swaps the
//!   clip's media when the job finishes and keeps its speed, transform, effects and volume.
//! - Audio results (video to sound effects, video to music, dubbing, voice cleanup, voice changer) land on an audio
//!   lane at the same span.
//! - A transition fills a gap of at most 15 s (or bridges a cut) with a clip made from the frame before and the frame
//!   after, fitted to the gap by speed or by trim. If the gap was filled while the job ran, the result lands as a take
//!   on the lane above.
//!
//! Each placement or replacement is one revision. Takes are found through lineage (`data.generated.sourceItemId`);
//! the document schema does not change.

use ove_core::model::{Document, Item};
use ove_core::ops::Op;
use ove_core::time::{Micros, micros_to_json};
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value, json};

use crate::catalog::{Kind, ModeKind, Model};
use crate::job::Request;
use crate::place::Plan;
use crate::prep::{PrepSource, PrepSpec};
use crate::refs::{Ref, Role};

/// An action on a clip, recorded on its job so the result is placed as asked.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct ActionRequest {
    /// The action: `upscale`, `reframe`, `lipsync`, `edit`, `rerun`, `enhance`, `v2sfx`, `v2music`, `dub`,
    /// `cleanup`, `voicechange`, `voiceclone` or `transition`.
    pub kind: String,
    /// The clip it changes (transitions: none).
    pub item_id: String,
    /// Swap the clip's media when done instead of placing a take.
    pub replace: bool,
    /// Send only the clip's visible range (on by default).
    pub range_only: bool,
    /// Use this span of the timeline (seconds) as the source instead of the clip alone.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub span: Option<[f64; 2]>,
    /// Transition: the track and the time of the gap or cut.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub track_id: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub at: Option<f64>,
    /// Transition: `speed` or `trim` (default).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub fit: Option<String>,
    /// Transition: the gap the result fills (seconds), set when planned.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub gap: Option<[f64; 2]>,
    /// Voice clone: the person confirmed they have the right to clone this voice.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub consent: bool,
    /// Transition at a cut: the clips before and after, whose handles it took (given back if the job fails).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub cut: Option<[String; 2]>,
}

impl Default for ActionRequest {
    fn default() -> Self {
        ActionRequest {
            kind: String::new(),
            item_id: String::new(),
            replace: false,
            range_only: true,
            span: None,
            track_id: None,
            at: None,
            fit: None,
            gap: None,
            consent: false,
            cut: None,
        }
    }
}

/// Where an action's result goes.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Lands {
    /// A take above the clip, or the clip's media replaced.
    Visual,
    /// An audio lane at the clip's span.
    Audio,
    /// A provider voice, no media.
    Voice,
}

/// One action of the table.
#[derive(Debug, Clone, Copy)]
pub struct ActionDef {
    pub kind: &'static str,
    pub label: &'static str,
    /// The catalog tag of the models that do it (`None`: rerun and enhance use the clip's own model).
    pub tag: Option<&'static str>,
    /// Clip types it works on.
    pub accepts: &'static [&'static str],
    pub lands: Lands,
    /// It sends the clip's sound (else its picture).
    pub source_audio: bool,
}

/// The action table (D6).
pub const ACTIONS: &[ActionDef] = &[
    ActionDef {
        kind: "upscale",
        label: "Upscale",
        tag: Some("upscale"),
        accepts: &["video"],
        lands: Lands::Visual,
        source_audio: false,
    },
    ActionDef {
        kind: "reframe",
        label: "Reframe / extend",
        tag: Some("reframe"),
        accepts: &["video"],
        lands: Lands::Visual,
        source_audio: false,
    },
    ActionDef {
        kind: "lipsync",
        label: "Lip sync",
        tag: Some("lipsync"),
        accepts: &["video"],
        lands: Lands::Visual,
        source_audio: false,
    },
    ActionDef {
        kind: "edit",
        label: "Edit with a prompt",
        tag: Some("edit"),
        accepts: &["video"],
        lands: Lands::Visual,
        source_audio: false,
    },
    ActionDef {
        kind: "rerun",
        label: "Rerun",
        tag: None,
        accepts: &["video", "image", "audio"],
        lands: Lands::Visual,
        source_audio: false,
    },
    ActionDef {
        kind: "enhance",
        label: "Enhance draft",
        tag: None,
        accepts: &["video", "image"],
        lands: Lands::Visual,
        source_audio: false,
    },
    ActionDef {
        kind: "v2sfx",
        label: "Sound effects for this clip",
        tag: Some("v2sfx"),
        accepts: &["video"],
        lands: Lands::Audio,
        source_audio: false,
    },
    ActionDef {
        kind: "v2music",
        label: "Music for this clip",
        tag: Some("v2music"),
        accepts: &["video"],
        lands: Lands::Audio,
        source_audio: false,
    },
    ActionDef {
        kind: "dub",
        label: "Dub",
        tag: Some("dub"),
        accepts: &["video", "audio"],
        lands: Lands::Audio,
        source_audio: true,
    },
    ActionDef {
        kind: "cleanup",
        label: "Clean up voice",
        tag: Some("cleanup"),
        accepts: &["video", "audio"],
        lands: Lands::Audio,
        source_audio: true,
    },
    ActionDef {
        kind: "voicechange",
        label: "Change voice",
        tag: Some("voicechange"),
        accepts: &["video", "audio"],
        lands: Lands::Audio,
        source_audio: true,
    },
    ActionDef {
        kind: "voiceclone",
        label: "Clone this voice",
        tag: Some("voiceclone"),
        accepts: &["video", "audio"],
        lands: Lands::Voice,
        source_audio: true,
    },
];

/// The longest gap a transition fills.
pub const MAX_GAP_S: f64 = 15.0;
/// At a cut, the transition takes this much from each side.
pub const CUT_HANDLE_S: f64 = 0.5;

pub fn def(kind: &str) -> Option<&'static ActionDef> {
    ACTIONS.iter().find(|d| d.kind == kind)
}

/// Whether an action can run on a clip, and why not.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Availability {
    pub kind: String,
    pub label: String,
    pub available: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub reason: Option<String>,
    /// Catalog models that do it.
    pub models: Vec<String>,
}

fn needs(accepts: &[&str]) -> String {
    match accepts {
        ["video"] => "needs a video clip".into(),
        ["video", "audio"] => "needs a clip with sound".into(),
        _ => "needs a video, image or audio clip".into(),
    }
}

/// The lineage of the clip's media (`data.generated`), when it was generated.
pub fn lineage<'d>(doc: &'d Document, item: &Item) -> Option<&'d Map<String, Value>> {
    let m = doc.project.media.get(item.media_id()?)?;
    m.data()?.get("generated")?.as_object()
}

fn models_for(tag: &str) -> Vec<Model> {
    crate::catalog::models().into_iter().filter(|m| m.has_action(tag)).collect()
}

/// Why `d` cannot run on `item`, or `None`.
fn refusal(doc: &Document, item: &Item, d: &ActionDef) -> Option<String> {
    if !d.accepts.contains(&item.kind.as_str()) {
        return Some(needs(d.accepts));
    }
    if item.is_pending() {
        return Some("the clip is still being generated".into());
    }
    if d.source_audio && item.kind == "video" {
        let has_audio = doc
            .project
            .media
            .get(item.media_id().unwrap_or_default())
            .and_then(|m| m.data().and_then(|d| d.get("hasAudio")).and_then(Value::as_bool))
            .unwrap_or(true);
        if !has_audio {
            return Some("the clip has no sound".into());
        }
    }
    match d.kind {
        "rerun" if lineage(doc, item).is_none() => Some("the clip was not generated".into()),
        "enhance" => match lineage(doc, item) {
            None => Some("the clip was not generated".into()),
            Some(g) if g.get("draft").and_then(Value::as_bool) != Some(true) => Some("the clip is not a draft".into()),
            Some(_) => None,
        },
        _ => match d.tag {
            Some(tag) if models_for(tag).is_empty() => Some(format!("no model in the catalog does {}", d.label)),
            _ => None,
        },
    }
}

/// The actions for a clip, each available or with the reason it is not.
pub fn available(doc: &Document, item_id: &str) -> Result<Vec<Availability>, String> {
    let item = doc.item(item_id).ok_or_else(|| format!("there is no item {item_id}"))?;
    Ok(ACTIONS
        .iter()
        .map(|d| {
            let reason = refusal(doc, item, d);
            Availability {
                kind: d.kind.into(),
                label: d.label.into(),
                available: reason.is_none(),
                reason,
                models: d.tag.map(|t| models_for(t).into_iter().map(|m| m.id).collect()).unwrap_or_default(),
            }
        })
        .collect())
}

fn us(s: f64) -> Micros {
    (s * 1_000_000.0).round() as Micros
}

fn secs(us: Micros) -> f64 {
    us as f64 / 1e6
}

fn num(item: &Item, key: &str, default: f64) -> f64 {
    item.get(key).and_then(|v| v.as_f64()).unwrap_or(default)
}

/// The clip's visible range in its media's seconds: from its trim, for its length at its speed.
pub fn visible_range(item: &Item) -> [f64; 2] {
    let speed = num(item, "playbackSpeed", 1.0).max(0.01);
    let start = secs(item.time_field("trimStart"));
    [start, start + secs(item.end - item.start) * speed]
}

/// The id of a new track that does not exist yet.
fn new_track_id(doc: &Document, base: &str) -> String {
    let mut id = base.to_string();
    let mut n = 2;
    while doc.track(&id).is_some() {
        id = format!("{base}_{n}");
        n += 1;
    }
    id
}

fn free(doc: &Document, track: &str, start: Micros, end: Micros) -> bool {
    doc.items_on_track(track).iter().all(|i| i.end <= start || i.start >= end)
}

/// The lane directly above `track` (same timeline, a video track) when it is free over the span; else a new lane
/// placed directly above. Returns the track id and the ops that add it.
pub fn lane_above(doc: &Document, track: &str, start: Micros, end: Micros, take_of: &str) -> (String, Vec<Op>) {
    let tracks = &doc.project.tracks;
    let Some(at) = tracks.iter().position(|t| t.id == track) else {
        let id = new_track_id(doc, "t_takes");
        return (
            id.clone(),
            vec![Op::AddTrack { track: json!({"id": id, "name": "AI takes", "order": 0, "type": "video"}) }],
        );
    };
    let timeline = tracks[at].timeline_id().to_string();
    if let Some(above) = tracks[..at].iter().rev().find(|t| t.timeline_id() == timeline)
        && above.kind == "video"
        && free(doc, &above.id, start, end)
    {
        return (above.id.clone(), vec![]);
    }
    let id = new_track_id(doc, &format!("t_takes_{take_of}"));
    let mut t = json!({"id": id, "name": "AI takes", "order": at, "type": "video"});
    if timeline != ove_core::schema::MAIN_TIMELINE {
        t["timelineId"] = timeline.into();
    }
    (id, vec![Op::AddTrack { track: t }])
}

/// An audio lane free over the span (the first one), else a new audio lane at the bottom.
fn audio_lane(doc: &Document, start: Micros, end: Micros) -> (String, Vec<Op>) {
    if let Some(t) = doc.project.tracks.iter().find(|t| {
        t.kind == "audio" && t.timeline_id() == ove_core::schema::MAIN_TIMELINE && free(doc, &t.id, start, end)
    }) {
        return (t.id.clone(), vec![]);
    }
    let id = new_track_id(doc, "t_ai_audio");
    let order = doc.project.tracks.len();
    (id.clone(), vec![Op::AddTrack { track: json!({"id": id, "name": "AI audio", "order": order, "type": "audio"}) }])
}

/// The model for an action: the one asked for (it must carry the tag), else the first catalog model with the tag.
fn pick(tag: &str, asked: Option<&str>) -> Result<Model, String> {
    let all = models_for(tag);
    match asked {
        Some(id) => all.into_iter().find(|m| m.id == id).ok_or_else(|| {
            format!("{id} does not do {tag} (`ove generate models` lists the models and their actions)")
        }),
        None => all.into_iter().next().ok_or_else(|| format!("no model in the catalog does {tag}")),
    }
}

fn source_limits(model: &Model, audio: bool) -> (u32, String) {
    let lim = if audio { model.caps.source_audio.as_ref() } else { model.caps.source_video.as_ref() };
    let enc = lim.map(|l| l.encoding.clone()).filter(|e| !e.is_empty());
    (lim.map_or(0, |l| l.max_short_side), enc.unwrap_or_else(|| if audio { "aac".into() } else { "h264".into() }))
}

/// The source reference of an action: the clip's visible range (or its whole media, or a timeline span), prepared to
/// what the model takes.
fn source_ref(item: &Item, a: &ActionRequest, model: &Model, audio: bool) -> Result<Ref, String> {
    let media = item.media_id().ok_or("the clip has no media")?.to_string();
    let (max_short_side, encoding) = source_limits(model, audio);
    let source = match a.span {
        Some([s, e]) if e > s && s >= 0.0 => PrepSource::Span { start: s, end: e },
        Some(_) => return Err("the span is empty".into()),
        None if a.range_only => PrepSource::Media { media: media.clone(), range: Some(visible_range(item)) },
        None => PrepSource::Media { media: media.clone(), range: None },
    };
    let range = match &source {
        PrepSource::Media { range, .. } => *range,
        _ => None,
    };
    Ok(Ref {
        role: Some(Role::Source),
        media: Some(media),
        range,
        audio,
        prep: Some(PrepSpec { source, max_short_side, encoding }),
        ..Default::default()
    })
}

/// A request rebuilt from a clip's lineage (rerun, enhance).
fn from_lineage(g: &Map<String, Value>, req: &Request) -> Request {
    let s = |k: &str| g.get(k).and_then(Value::as_str).map(str::to_string);
    let refs = g.get("refs").and_then(|r| serde_json::from_value::<Vec<Ref>>(r.clone()).ok()).unwrap_or_default();
    Request {
        prompt: s("prompt").unwrap_or_default(),
        model: s("model"),
        seed: g.get("seed").and_then(Value::as_u64),
        duration: g.get("duration").and_then(Value::as_f64),
        aspect: s("aspect"),
        resolution: s("resolution"),
        settings: g.get("settings").and_then(Value::as_object).cloned().unwrap_or_default(),
        refs,
        draft: g.get("draft").and_then(Value::as_bool).unwrap_or(false),
        language: s("language"),
        action: req.action.clone(),
        ..Default::default()
    }
}

/// Plans an action on a clip (or a transition): the model, the request as it will run (the source prepared, our
/// prompt where the person gave none), the estimate and the placement ops (one revision).
pub fn plan(doc: &Document, _kind: Kind, req: &Request, item_id: &str) -> Result<Plan, String> {
    let a = req.action.as_ref().ok_or("not an action")?;
    if a.kind == "transition" {
        return plan_transition(doc, req, a, item_id);
    }
    let d = def(&a.kind).ok_or_else(|| {
        format!(
            "unknown action {} (actions: {}, transition)",
            a.kind,
            ACTIONS.iter().map(|d| d.kind).collect::<Vec<_>>().join(", ")
        )
    })?;
    let item = doc.item(&a.item_id).ok_or_else(|| format!("there is no item {}", a.item_id))?;
    if let Some(why) = refusal(doc, item, d) {
        return Err(format!("{} is not available on {}: {why}", d.label, a.item_id));
    }
    if d.lands == Lands::Voice {
        return Err("a voice clone makes a provider voice, not media; use the voice clone action".into());
    }
    let mut run = match d.kind {
        "rerun" | "enhance" => {
            let g = lineage(doc, item).ok_or("the clip was not generated")?;
            let mut r = from_lineage(g, req);
            if d.kind == "enhance" {
                let m = crate::catalog::current()
                    .model(r.model.as_deref().unwrap_or_default())
                    .cloned()
                    .ok_or("the draft's model is no longer in the catalog")?;
                let rule = m.caps.draft.clone().ok_or("the draft's model has no enhance rule")?;
                if let Some(upscaler) = rule.enhance.strip_prefix("upscale:") {
                    let mut up = req.clone();
                    if let Some(x) = up.action.as_mut() {
                        x.kind = "upscale".into();
                    }
                    up.model = Some(upscaler.to_string());
                    return plan(doc, Kind::Video, &up, item_id);
                }
                // `rerun`: the same seed, the full resolution.
                r.draft = false;
                r.resolution = m.caps.resolutions.last().cloned().or(r.resolution);
            }
            // The source clip of an action is prepared again from its media and range.
            if let Some(m) = crate::catalog::current().model(r.model.as_deref().unwrap_or_default()).cloned() {
                for x in r.refs.iter_mut().filter(|x| x.role() == Role::Source && x.prep.is_none()) {
                    let (max_short_side, encoding) = source_limits(&m, x.audio);
                    let media = x.media.clone().unwrap_or_default();
                    x.prep = Some(PrepSpec {
                        source: PrepSource::Media { media, range: x.range },
                        max_short_side,
                        encoding,
                    });
                }
            }
            r
        }
        _ => {
            let tag = d.tag.unwrap_or_default();
            let model = pick(tag, req.model.as_deref())?;
            let mut r = req.clone();
            r.model = Some(model.id.clone());
            let audio = d.source_audio;
            let mut refs = vec![source_ref(item, a, &model, audio)?];
            refs.extend(req.refs.iter().cloned());
            r.refs = refs;
            if r.prompt.trim().is_empty() {
                r.prompt = crate::catalog::current().prompt(d.kind);
            }
            if d.kind == "reframe" && r.aspect.is_none() {
                r.aspect = Some(doc.project.aspect_ratio.clone());
            }
            if d.lands == Lands::Audio && r.duration.is_none() {
                let len = secs(item.end - item.start);
                r.duration = Some(if model.max_seconds > 0.0 { len.min(model.max_seconds) } else { len });
            }
            if d.kind == "lipsync" && !r.refs.iter().any(|x| x.role() == Role::Audio) {
                return Err("lip sync needs the new speech: pass an audio reference (--audio <media>)".into());
            }
            if d.kind == "dub" && r.language.is_none() {
                return Err("dubbing needs the target language (--language, such as es or de)".into());
            }
            r
        }
    };
    let model = crate::catalog::find(run.model.as_deref(), model_kind(run.model.as_deref())?)?;
    crate::refs::validate(
        &model,
        &run.prompt,
        &run.refs.iter().filter(|r| r.role() != Role::Source).cloned().collect::<Vec<_>>(),
    )
    .map_err(|e| e.message)?;
    crate::refs::attach_media(doc, &mut run.refs).map_err(|e| e.message)?;
    let wanted = match d.lands {
        Lands::Audio if d.source_audio => ModeKind::SourceAudio,
        _ if run.refs.iter().any(|r| r.role() == Role::Source) => {
            if d.source_audio {
                ModeKind::SourceAudio
            } else {
                ModeKind::SourceVideo
            }
        }
        _ => crate::build::wanted_mode(&crate::build::Inputs {
            images: run.refs.iter().filter(|r| r.role() == Role::Image).map(|_| String::new()).collect(),
            first: run.refs.iter().any(|r| r.role() == Role::First).then(String::new),
            last: run.refs.iter().any(|r| r.role() == Role::Last).then(String::new),
            ..Default::default()
        }),
    };
    if !model.supports(wanted) {
        return Err(format!("{} has no {} mode", model.label, wanted.as_str()));
    }
    let (start, end) = (item.start, item.end);
    let seconds = secs(end - start);
    let units = crate::spend::Units {
        seconds,
        chars: run.prompt.chars().count(),
        count: 1,
        resolution: run.resolution.clone(),
        audio_off: run.audio == Some(false),
        draft: run.draft,
    };
    let estimate_usd = crate::spend::estimate(&model.price, &units);
    let label = format!("{} of {}", d.label, if item.name().is_empty() { &item.id } else { item.name() });
    let (track_id, item_out, ops) = if a.replace && d.lands == Lands::Visual {
        (item.track_id.clone(), item.id.clone(), vec![])
    } else {
        let (track, mut ops) = match d.lands {
            Lands::Audio => audio_lane(doc, start, end),
            _ => lane_above(doc, &item.track_id, start, end, &item.id),
        };
        ops.push(Op::AddItem {
            item: json!({
                "id": item_id, "trackId": track, "type": model.kind.item_type(),
                "startTime": micros_to_json(start), "endTime": micros_to_json(end),
                "name": label, "pending": true,
                "pendingDescription": format!("{label} with {}", model.label),
            }),
        });
        (track, item_id.to_string(), ops)
    };
    let aspect = run.aspect.clone().unwrap_or_else(|| doc.project.aspect_ratio.clone());
    Ok(Plan {
        kind: model.kind,
        model,
        aspect,
        seconds,
        estimate_usd,
        track_id,
        start: secs(start),
        item_id: item_out,
        ops,
        request: run,
    })
}

/// The kind of a catalog model (actions do not know it in advance).
fn model_kind(id: Option<&str>) -> Result<Kind, String> {
    let id = id.ok_or("no model")?;
    crate::catalog::current().model(id).map(|m| m.kind).ok_or_else(|| format!("unknown model {id}"))
}

/// The gap (or cut) on `track` at `at`: the end of the item before and the start of the item after.
fn gap_at(doc: &Document, track: &str, at: Micros) -> Result<(Micros, Micros, Option<String>, Option<String>), String> {
    let items = doc.items_on_track(track);
    if items.iter().any(|i| i.start < at && i.end > at) {
        return Err(format!("{:.2} s on {track} is inside a clip, not a gap or a cut", secs(at)));
    }
    let before = items.iter().filter(|i| i.end <= at).max_by_key(|i| i.end);
    let after = items.iter().filter(|i| i.start >= at).min_by_key(|i| i.start);
    let (Some(b), Some(n)) = (before, after) else {
        return Err("a transition needs a clip before and a clip after".into());
    };
    Ok((b.end, n.start, Some(b.id.clone()), Some(n.id.clone())))
}

fn plan_transition(doc: &Document, req: &Request, a: &ActionRequest, item_id: &str) -> Result<Plan, String> {
    let track = a.track_id.as_deref().ok_or("a transition needs --track")?;
    let t = doc
        .project
        .tracks
        .iter()
        .find(|t| t.id == track || t.name.eq_ignore_ascii_case(track))
        .ok_or_else(|| format!("there is no track {track}"))?;
    if t.kind != "video" {
        return Err(format!("track {} holds {} clips; transitions go on a video track", t.name, t.kind));
    }
    let at = us(a.at.ok_or("a transition needs --at <seconds>")?);
    let (mut gs, mut ge, before, after) = gap_at(doc, &t.id, at)?;
    let mut ops = Vec::new();
    let mut cut = None;
    if ge - gs > us(MAX_GAP_S) {
        return Err(format!("the gap is {:.1} s; a transition fills at most {MAX_GAP_S:.0} s", secs(ge - gs)));
    }
    if ge == gs {
        // A cut: take the handle frames from each side.
        let h = us(CUT_HANDLE_S);
        let (b, n) = (
            doc.item(before.as_deref().unwrap_or_default()).ok_or("no clip before")?,
            doc.item(after.as_deref().unwrap_or_default()).ok_or("no clip after")?,
        );
        if b.end - b.start <= h || n.end - n.start <= h {
            return Err("the clips at the cut are too short for a transition".into());
        }
        let mut set_b = Map::new();
        set_b.insert("endTime".into(), micros_to_json(b.end - h));
        ops.push(Op::UpdateItem { id: b.id.clone(), set: set_b });
        let speed = num(n, "playbackSpeed", 1.0);
        let mut set_n = Map::new();
        set_n.insert("startTime".into(), micros_to_json(n.start + h));
        set_n.insert("trimStart".into(), micros_to_json(n.time_field("trimStart") + (h as f64 * speed) as Micros));
        ops.push(Op::UpdateItem { id: n.id.clone(), set: set_n });
        cut = Some([b.id.clone(), n.id.clone()]);
        gs -= h;
        ge += h;
    }
    let gap = secs(ge - gs);
    let model = pick("transition", req.model.as_deref())?;
    if !model.supports(ModeKind::FirstLast) {
        return Err(format!("{} has no first and last frame mode", model.label));
    }
    let fit = a.fit.clone().unwrap_or_else(|| "trim".into());
    if fit != "trim" && fit != "speed" {
        return Err("fit is speed or trim".into());
    }
    // Trim: the smallest duration that covers the gap; speed (or when none covers it): the nearest.
    let covering = model
        .durations
        .iter()
        .copied()
        .filter(|d| *d + 1e-9 >= gap)
        .fold(None, |m: Option<f64>, d| Some(m.map_or(d, |x| x.min(d))));
    let nearest = model
        .durations
        .iter()
        .copied()
        .min_by(|x, y| (x - gap).abs().total_cmp(&(y - gap).abs()))
        .unwrap_or(gap.ceil());
    let (duration, fit) = match (fit.as_str(), covering) {
        ("trim", Some(d)) => (d, "trim"),
        _ => (nearest, "speed"),
    };
    let frame = 1.0 / 30.0;
    let frames = |at: f64| PrepSpec { source: PrepSource::Frame { at }, max_short_side: 1080, encoding: "png".into() };
    let mut run = req.clone();
    run.model = Some(model.id.clone());
    run.duration = Some(duration);
    if run.prompt.trim().is_empty() {
        run.prompt = crate::catalog::current().prompt("transition");
    }
    run.refs = vec![
        Ref { role: Some(Role::First), prep: Some(frames((secs(gs) - frame).max(0.0))), ..Default::default() },
        Ref { role: Some(Role::Last), prep: Some(frames(secs(ge))), ..Default::default() },
    ];
    if let Some(x) = run.action.as_mut() {
        x.track_id = Some(t.id.clone());
        x.gap = Some([secs(gs), secs(ge)]);
        x.cut = cut.clone();
        x.fit = Some(fit.into());
    }
    ops.push(Op::AddItem {
        item: json!({
            "id": item_id, "trackId": t.id, "type": "video",
            "startTime": micros_to_json(gs), "endTime": micros_to_json(ge),
            "name": "AI transition", "pending": true,
            "pendingDescription": format!("Transition with {}", model.label),
        }),
    });
    let estimate_usd =
        crate::spend::estimate(&model.price, &crate::spend::Units { seconds: duration, ..Default::default() });
    let aspect = model.aspects.first().cloned().unwrap_or_else(|| doc.project.aspect_ratio.clone());
    let aspect =
        if model.aspects.contains(&doc.project.aspect_ratio) { doc.project.aspect_ratio.clone() } else { aspect };
    run.aspect = Some(aspect.clone());
    Ok(Plan {
        kind: Kind::Video,
        model,
        aspect,
        seconds: duration,
        estimate_usd,
        track_id: t.id.clone(),
        start: secs(gs),
        item_id: item_id.into(),
        ops,
        request: run,
    })
}

/// The finish of an action job (one revision with the media registration): a replace swaps the clip's media; a
/// transition is fitted to its gap (by trim or by speed) and lands on the lane above when the gap was filled
/// meanwhile; other results fill their placeholder over the same span.
pub fn finish_ops(doc: &Document, job: &crate::job::Job, media_id: &str, duration: Option<Micros>) -> Vec<Op> {
    let Some(a) = &job.request.action else { return vec![] };
    let Some(item) = job.item_id.as_deref().and_then(|id| doc.item(id)) else { return vec![] };
    let mut ops = Vec::new();
    let mut set = Map::new();
    set.insert("mediaItemId".into(), media_id.into());
    if a.replace && !item.is_pending() {
        // The clip keeps its span, speed, transform, effects and volume. Its new media is the visible range only
        // (range_only), so the trim starts at the media's start.
        if a.range_only && a.span.is_none() {
            set.insert("trimStart".into(), json!(0));
            set.insert("trimEnd".into(), json!(0));
        }
        ops.push(Op::UpdateItem { id: item.id.clone(), set });
        return ops;
    }
    set.insert("pending".into(), false.into());
    if a.kind == "transition" {
        let span = item.end - item.start;
        // Filled meanwhile: another clip now overlaps the gap on its track.
        let taken = doc
            .items_on_track(&item.track_id)
            .iter()
            .any(|o| o.id != item.id && o.start < item.end && o.end > item.start);
        if taken {
            let (lane, add) = lane_above(doc, &item.track_id, item.start, item.end, &item.id);
            ops.extend(add);
            set.insert("trackId".into(), lane.into());
        }
        match (a.fit.as_deref(), duration) {
            (Some("speed"), Some(d)) if span > 0 => {
                set.insert("playbackSpeed".into(), json!(((d as f64 / span as f64) * 1e6).round() / 1e6));
            }
            _ => {
                set.insert("playbackSpeed".into(), json!(1));
                set.insert("trimStart".into(), json!(0));
            }
        }
    }
    ops.push(Op::UpdateItem { id: item.id.clone(), set });
    ops.push(Op::UnsetItemFields { id: item.id.clone(), fields: vec!["pendingDescription".into()] });
    ops
}

/// What undoes a failed transition at a cut besides removing its placeholder: the handles go back to the clips on
/// either side, so the cut is as it was.
pub fn failed_ops(doc: &Document, job: &crate::job::Job) -> Vec<Op> {
    let Some(a) = job.request.action.as_ref().filter(|a| a.kind == "transition") else { return vec![] };
    let (Some([b, n]), Some([gs, ge])) = (&a.cut, a.gap) else { return vec![] };
    let (Some(b), Some(n)) = (doc.item(b), doc.item(n)) else { return vec![] };
    let mid = us((gs + ge) / 2.0);
    let (gs, ge) = (us(gs), us(ge));
    // Only when the clips still end and start where the transition left them.
    if b.end != gs || n.start != ge {
        return vec![];
    }
    let speed = num(n, "playbackSpeed", 1.0);
    let mut set_b = Map::new();
    set_b.insert("endTime".into(), micros_to_json(mid));
    let mut set_n = Map::new();
    set_n.insert("startTime".into(), micros_to_json(mid));
    set_n.insert("trimStart".into(), micros_to_json(n.time_field("trimStart") - ((ge - mid) as f64 * speed) as Micros));
    vec![Op::UpdateItem { id: b.id.clone(), set: set_b }, Op::UpdateItem { id: n.id.clone(), set: set_n }]
}

/// Clones the voice of a clip with the person's ElevenLabs key (D6): refused without consent before anything is
/// prepared or uploaded; the clip's visible sound is prepared as WAV and sent as the sample. The clone is recorded in
/// the project's ledger (a job with no media, its consent and the new voice id): under `job_id` when it answers a
/// clone that waited for the person's confirmation, else as a new record.
#[allow(clippy::too_many_arguments, reason = "each input is distinct; a struct would only rename them")]
pub fn voice_clone(
    bundle: &std::path::Path,
    doc: &Document,
    a: &ActionRequest,
    name: &str,
    key: &str,
    prep: &dyn crate::prep::Preparer,
    actor: Option<ove_core::revision::Actor>,
    job_id: Option<&str>,
    now_ms: i64,
) -> Result<crate::providers::elevenlabs::Voice, crate::GenError> {
    check_consent(a)?;
    let item = doc
        .item(&a.item_id)
        .ok_or_else(|| crate::GenError::new("item.notFound", format!("there is no item {}", a.item_id)))?;
    let d = def("voiceclone").ok_or_else(|| crate::GenError::new("internal", "no voice clone action"))?;
    if let Some(why) = refusal(doc, item, d) {
        return Err(crate::GenError::new("action.unavailable", format!("Clone this voice: {why}")));
    }
    let model = pick("voiceclone", None).map_err(|e| crate::GenError::new("model.unknown", e))?;
    let r = source_ref(item, a, &model, true).map_err(|e| crate::GenError::new("argument.invalid", e))?;
    // The record of a clone that waited for the person's confirmation is replaced by its outcome.
    let id = job_id.map_or_else(|| crate::job::new_id(now_ms), str::to_string);
    let work = crate::prep::work_dir(bundle, &id);
    std::fs::create_dir_all(&work).map_err(|e| crate::GenError::new("file.unwritable", e.to_string()))?;
    let spec = r.prep.clone().ok_or_else(|| crate::GenError::new("internal", "no sample"))?;
    let spec = PrepSpec { encoding: "wav".into(), ..spec };
    let sample = work.join("sample.wav");
    let res = prep.prepare(bundle, &spec, &sample).and_then(|()| {
        let bytes = std::fs::read(&sample).map_err(|e| crate::GenError::new("file.unreadable", e.to_string()))?;
        crate::providers::elevenlabs::clone_voice(
            key,
            name,
            "Cloned in OpenVideoEditor with the speaker's consent",
            &[crate::providers::elevenlabs::Sample { file_name: "sample.wav".into(), bytes }],
        )
    });
    crate::prep::cleanup(bundle, &id);
    let mut job = crate::job::Job {
        id,
        kind: Kind::Voice,
        model: model.id.clone(),
        request: Request { action: Some(a.clone()), name: Some(name.into()), ..Default::default() },
        status: if res.is_ok() { crate::Status::Succeeded } else { crate::Status::Failed },
        progress: None,
        item_id: None,
        estimate_usd: crate::spend::estimate(&model.price, &crate::spend::Units::default()),
        remote_id: None,
        remote: None,
        output: None,
        error: res.as_ref().err().map(|e| e.message.clone()),
        created_at: now_ms,
        updated_at: now_ms,
        worker_pid: None,
        details: json!({"consent": true, "voiceId": res.as_ref().ok().map(|v| v.id.clone())}),
        actor,
        awaiting: None,
    };
    job.request.prompt = format!("voice clone: {name}");
    let _ = crate::job::save(bundle, &job);
    res
}

/// A voice clone (D6): refused without the person's consent, before anything is read or uploaded.
pub fn check_consent(a: &ActionRequest) -> Result<(), crate::GenError> {
    if !a.consent {
        return Err(crate::GenError::new(
            "consent.required",
            "Cloning a voice needs your confirmation that you have the right to use this voice; nothing was uploaded.",
        ));
    }
    Ok(())
}
