//! Speakers (add-speakers-and-caption-tools D1–D3): `identify_speakers` finds who speaks in each media file on this
//! computer and matches them across the project's files; `list_speakers`, `update_speaker`, `merge_speakers` and
//! `split_speaker` read and correct the result. Every change is one revision of the project's `speakers` list and
//! the media items' `speakerMap`; analysis results stay in the bundle cache.
//!
//! The speaker model downloads only after the person agrees (Settings > Storage or `ove models install
//! campplus-voxceleb --yes`): a tool call never starts it and reports `status: modelNotInstalled` with its size.

use std::collections::BTreeMap;
use std::path::Path;

use serde_json::{Map, Value, json};

#[cfg(feature = "media")]
use ove_analyze::speakers::{self as sp, FileAnalysis, FileToMatch};
use ove_core::model::Document;
use ove_core::ops::Op;

use crate::ctx::{ToolCtx, edit, read, via};
use crate::fail::{Fail, plural};
use crate::receipt::Receipt;
use crate::spec::Kind::{Bool, List, Num, Str};
use crate::spec::{Arg, Args, arg, req};

pub const IDENTIFY_SPEAKERS_ABOUT: &str = "Find who speaks when in media files, on this computer (no network), and give the same person the same speaker in every file, as one revision: new speakers are added to the project's speaker list (S1, S2, … with a colour) and each file's speakers are recorded. Files already identified keep their speakers (and any corrections) unless `redo`. Matching does not depend on the order files were analysed. Analysis is cached per file. When the speaker model is not installed the result is `status: modelNotInstalled` with its size and how the person installs it; nothing is downloaded and nothing changes. Rename speakers with update_speaker or in the timeline.tsx header line `speakers:`.";
pub const IDENTIFY_SPEAKERS_ARGS: &[Arg] = &[
    crate::registry::PROJECT,
    arg("media", List, "Media ids or names (default: every media file with sound)"),
    arg(
        "threshold",
        Num,
        "How alike two stretches of one file must sound to be one speaker, 0.2–0.9 (default 0.45; higher finds more speakers)",
    ),
    arg("match", Num, "How alike speakers of two files must sound to be one person, 0.2–0.9 (default 0.5)"),
    arg("redo", Bool, "Identify again files that already have speakers (their corrections are replaced)"),
];

pub const LIST_SPEAKERS_ABOUT: &str = "The project's speakers (id, name, colour) with how long each speaks in each media file, and the files not identified yet.";
pub const LIST_SPEAKERS_ARGS: &[Arg] = &[crate::registry::PROJECT];

pub const UPDATE_SPEAKER_ABOUT: &str =
    "Rename or recolour a project speaker, as one revision. Refused with speaker.unknown when the id does not exist.";
pub const UPDATE_SPEAKER_ARGS: &[Arg] = &[
    crate::registry::PROJECT,
    req("id", Str, "Speaker id (S1, S2, … from list_speakers)"),
    arg("name", Str, "New name"),
    arg("color", Str, "New colour, #rrggbb"),
];

pub const MERGE_SPEAKERS_ABOUT: &str = "Merge speaker `from` into speaker `into`, as one revision: in one media file when `media` is given (other files are unchanged), else in every file, and then `from` leaves the speaker list. Refused with speaker.unknown naming the id when either does not exist.";
pub const MERGE_SPEAKERS_ARGS: &[Arg] = &[
    crate::registry::PROJECT,
    req("from", Str, "Speaker id to merge away"),
    req("into", Str, "Speaker id that keeps the words"),
    arg("media", Str, "Only in this media file"),
];

pub const SPLIT_SPEAKER_ABOUT: &str = "Split a speaker in one media file in two, as one revision: the speaker's largest stretch of voice in that file is divided by sound, and the second part becomes a new speaker. Refused with speaker.unknown when the id does not exist, and speaker.cannotSplit when the speaker has too little voice in that file.";
pub const SPLIT_SPEAKER_ARGS: &[Arg] = &[
    crate::registry::PROJECT,
    req("id", Str, "Speaker id to split"),
    req("media", Str, "Media id or name"),
    arg("name", Str, "Name of the new speaker (default its id)"),
];

/// Tint colours, in the order new speakers get them.
pub const PALETTE: [&str; 8] = ["#e5484d", "#3e63dd", "#30a46c", "#f76b15", "#8e4ec6", "#12a594", "#d6409f", "#ffc53d"];

/// A project speaker.
#[derive(Debug, Clone, PartialEq)]
pub struct Speaker {
    pub id: String,
    pub name: String,
    pub color: String,
}

/// The project's speakers.
pub fn speakers(doc: &Document) -> Vec<Speaker> {
    doc.project
        .extra
        .get("speakers")
        .and_then(Value::as_array)
        .map(|a| {
            a.iter()
                .filter_map(|s| {
                    let id = s.get("id")?.as_str()?.to_string();
                    Some(Speaker {
                        name: s.get("name").and_then(Value::as_str).unwrap_or(&id).to_string(),
                        color: s.get("color").and_then(Value::as_str).unwrap_or(PALETTE[0]).to_string(),
                        id,
                    })
                })
                .collect()
        })
        .unwrap_or_default()
}

fn speakers_json(list: &[Speaker]) -> Value {
    Value::Array(list.iter().map(|s| json!({"id": s.id, "name": s.name, "color": s.color})).collect())
}

/// A media file's `speakerMap` (local cluster to project speaker), when it was identified.
pub fn speaker_map(doc: &Document, media: &str) -> Option<BTreeMap<String, String>> {
    let m = doc.project.media.get(media)?.fields.get("speakerMap")?.as_object()?;
    Some(m.iter().filter_map(|(k, v)| Some((k.clone(), v.as_str()?.to_string()))).collect())
}

fn map_json(map: &BTreeMap<String, String>) -> Value {
    Value::Object(map.iter().map(|(k, v)| (k.clone(), Value::String(v.clone()))).collect())
}

fn set_map_op(media: &str, map: &BTreeMap<String, String>) -> Op {
    let mut set = Map::new();
    set.insert("speakerMap".into(), map_json(map));
    Op::UpdateMedia { id: media.into(), set, unset: vec![], entry_set: Map::new(), entry_unset: vec![] }
}

fn set_speakers_op(list: &[Speaker]) -> Op {
    let mut set = Map::new();
    set.insert("speakers".into(), speakers_json(list));
    Op::UpdateProject { set, unset: vec![] }
}

/// The next free `S<n>` ids.
#[cfg(feature = "media")]
fn next_ids(list: &[Speaker]) -> impl FnMut(usize) -> String + '_ {
    let top = list.iter().filter_map(|s| s.id.strip_prefix('S')?.parse::<usize>().ok()).max().unwrap_or(0);
    move |n| format!("S{}", top + n + 1)
}

fn unknown(id: &str, list: &[Speaker]) -> Fail {
    let known: Vec<&str> = list.iter().map(|s| s.id.as_str()).collect();
    Fail::new(
        "speaker.unknown",
        format!(
            "no speaker {id}; the project's speakers are {}",
            if known.is_empty() { "none yet (run identify_speakers)".to_string() } else { known.join(", ") }
        ),
    )
    .details(json!({"id": id}))
}

fn is_color(c: &str) -> bool {
    c.len() == 7 && c.starts_with('#') && c[1..].chars().all(|x| x.is_ascii_hexdigit())
}

#[cfg(feature = "media")]
/// The cache key of a media file: its content id.
fn key(doc: &Document, media: &str) -> Option<String> {
    crate::tools::transcript::content_id(doc, media)
}

#[cfg(feature = "media")]
/// The cached analysis of a media file (any threshold).
pub fn cached(bundle: &Path, doc: &Document, media: &str) -> Option<FileAnalysis> {
    sp::load_any(bundle, &key(doc, media)?)
}

#[cfg(feature = "media")]
/// Labelled source ranges of a media file, `(start_us, end_us, speaker id)`, when it was identified and analysed.
pub fn ranges(bundle: &Path, doc: &Document, media: &str) -> Vec<(i64, i64, String)> {
    match (speaker_map(doc, media), cached(bundle, doc, media)) {
        (Some(map), Some(a)) => sp::timeline(&a, &map),
        _ => Vec::new(),
    }
}

#[cfg(feature = "media")]
/// The speaker of each `(media, source start, source end)` word (microseconds), when known.
pub fn label_words(bundle: &Path, doc: &Document, words: &[(String, i64, i64)]) -> Vec<Option<String>> {
    type Labelled = Option<(FileAnalysis, BTreeMap<String, String>)>;
    let mut per_media: BTreeMap<&str, Labelled> = BTreeMap::new();
    let mut idx: BTreeMap<&str, Vec<usize>> = BTreeMap::new();
    for (i, (m, _, _)) in words.iter().enumerate() {
        idx.entry(m.as_str()).or_default().push(i);
        per_media.entry(m.as_str()).or_insert_with(|| Some((cached(bundle, doc, m)?, speaker_map(doc, m)?)));
    }
    let mut out = vec![None; words.len()];
    for (m, is) in idx {
        let Some(Some((a, map))) = per_media.get(m) else { continue };
        let spans: Vec<(i64, i64)> = is.iter().map(|&i| (words[i].1, words[i].2)).collect();
        for (i, l) in is.iter().zip(sp::word_labels(a, &spans)) {
            out[*i] = l.and_then(|l| sp::speaker_of(map, l)).map(str::to_string);
        }
    }
    out
}

/// Media ids with sound.
fn sound_media(doc: &Document) -> Vec<String> {
    doc.project
        .media
        .iter()
        .filter(|(_, m)| {
            let d = m.data();
            let kind = d.and_then(|d| d.get("type")).and_then(Value::as_str).unwrap_or("");
            kind == "audio"
                || (kind == "video" && d.and_then(|d| d.get("hasAudio")).and_then(Value::as_bool) != Some(false))
        })
        .map(|(id, _)| id.clone())
        .collect()
}

#[cfg(feature = "media")]
fn threshold(a: &Args, k: &str, default: f32) -> Result<f32, Fail> {
    match a.f64(k) {
        None => Ok(default),
        Some(t) if (0.2..=0.9).contains(&t) => Ok(t as f32),
        Some(t) => Err(Fail::new("argument.invalid", format!("`{k}` must be 0.2–0.9, got {t}"))),
    }
}

#[cfg(feature = "media")]
/// What analysing one media file gave.
enum Analysed {
    Ready(FileAnalysis),
    NotInstalled(Value, String),
}

#[cfg(feature = "media")]
fn analyse(bundle: &Path, doc: &Document, media: &str, thr: f32) -> Result<Analysed, Fail> {
    use ove_models::infer::Tensor;
    let k = key(doc, media);
    if let Some(a) = k.as_deref().and_then(|k| sp::load(bundle, k, thr)) {
        return Ok(Analysed::Ready(a));
    }
    // Another threshold needs no model work: the window embeddings are cached.
    if let Some(k) = k.as_deref()
        && let Some(old) = sp::load_any(bundle, k)
        && let Some(emb) = sp::load_embeddings(bundle, k, old.windows.len())
    {
        let wins: Vec<sp::Window> =
            old.windows.iter().map(|w| sp::Window { start_us: w.start_us, end_us: w.end_us }).collect();
        let a = sp::analyse(&wins, &emb, thr, &old.model);
        let _ = sp::store(bundle, k, &a, &emb);
        return Ok(Analysed::Ready(a));
    }
    let store = crate::tools::models::open_store()?;
    let manifest = ove_models::manifest::speaker_manifest();
    let Some(paths) = store.installed_paths(ove_models::manifest::SPEAKER_ID) else {
        let n = ove_models::NotInstalled::for_manifest(&manifest);
        let v = json!({"status": "modelNotInstalled", "model": n.id, "bytes": n.bytes, "downloadBytes": n.download_bytes,
            "host": n.host, "licence": n.licence, "install": n.install});
        return Ok(Analysed::NotInstalled(v, format!("{}; nothing was downloaded", n.message)));
    };
    // The runtime needs the person's consent too: without it, the same not-installed answer.
    if let Err(e) = ove_models::runtime::library_path(&store) {
        if ove_models::runtime::is_missing(&e) {
            let n = ove_models::runtime::missing(&store);
            let v = json!({"status": "modelNotInstalled", "model": n.id, "bytes": n.bytes, "downloadBytes": n.download_bytes,
                "host": n.host, "licence": n.licence, "install": n.install});
            return Ok(Analysed::NotInstalled(v, format!("{}; nothing was downloaded", n.message)));
        }
        return Err(e.into());
    }
    let model = paths.first().ok_or_else(|| Fail::new("model.unknown", "the speaker model has no file"))?;
    let _lease = store.lease(ove_models::manifest::SPEAKER_ID);
    let path = crate::tools::media::media_file(doc, bundle, media)?;
    if !path.is_file() {
        return Err(Fail::new("media.offline", format!("{} is offline", path.display())));
    }
    let mask = crate::tools::deadair::speech_mask(bundle, doc, &path, media)?;
    let wins = sp::windows(&mask.ranges(ove_transcribe::vad::THRESHOLD));
    let worker = crate::tools::search::shared_worker();
    let model_s = model.to_string_lossy().to_string();
    let mut embed = |data: &[f32], b: usize, t: usize| -> Result<Vec<Vec<f32>>, Fail> {
        let out = worker.run(&model_s, &[Tensor::f32("x", &[b, t, sp::fbank::BANDS], data.to_vec())])?;
        let e = out
            .iter()
            .find(|t| t.name == "embedding")
            .or_else(|| out.first())
            .and_then(|t| t.as_f32())
            .ok_or_else(|| Fail::new("model.inference", "the speaker model gave no embedding"))?;
        let dim = e.len() / b.max(1);
        Ok(e.chunks(dim.max(1)).map(<[f32]>::to_vec).collect())
    };
    let mut an = sp::Analyzer::new(wins.clone());
    let mut err: Option<Fail> = None;
    ove_transcribe::levels::decode(&path, &mut |chunk| {
        if err.is_none()
            && let Err(e) = an.push(chunk, &mut embed)
        {
            err = Some(e);
        }
    })
    .map_err(|e| Fail::new(e.code(), e.to_string()))?;
    if let Some(e) = err {
        return Err(e);
    }
    let emb = an.finish(&mut embed)?;
    let a = sp::analyse(&wins, &emb, thr, ove_models::manifest::SPEAKER_ID);
    if let Some(k) = &k {
        let _ = sp::store(bundle, k, &a, &emb);
    }
    Ok(Analysed::Ready(a))
}

#[cfg(not(feature = "media"))]
const NO_MEDIA: &str = "this build of ove cannot read media; build it with `--features media`";

#[cfg(not(feature = "media"))]
pub fn identify_speakers(_: &mut dyn ToolCtx, _: &Args) -> Result<Receipt, Fail> {
    Err(Fail::new("media.unavailable", NO_MEDIA))
}

#[cfg(not(feature = "media"))]
pub fn split_speaker(_: &mut dyn ToolCtx, _: &Args) -> Result<Receipt, Fail> {
    Err(Fail::new("media.unavailable", NO_MEDIA))
}

/// Without media reading there is no analysis cache to read: no ranges.
#[cfg(not(feature = "media"))]
pub fn ranges(_: &Path, _: &Document, _: &str) -> Vec<(i64, i64, String)> {
    Vec::new()
}

/// Without media reading there is no analysis cache to read: no labels.
#[cfg(not(feature = "media"))]
pub fn label_words(_: &Path, _: &Document, words: &[(String, i64, i64)]) -> Vec<Option<String>> {
    vec![None; words.len()]
}

#[cfg(not(feature = "media"))]
fn talk_time(_: &Path, _: &Document) -> BTreeMap<String, BTreeMap<String, f64>> {
    BTreeMap::new()
}

#[cfg(feature = "media")]
/// The plan of an identify run on `doc`: ops, the speakers found per media, and the new speakers.
pub struct IdentifyPlan {
    pub ops: Vec<Op>,
    pub per_media: BTreeMap<String, BTreeMap<String, String>>,
    pub added: Vec<Speaker>,
}

#[cfg(feature = "media")]
/// Matches `analyses` (media id to analysis) into `doc`'s speakers (design D2). Media already identified are the
/// known voices unless they are being identified again.
pub fn plan_identify(
    doc: &Document,
    bundle: &Path,
    analyses: &BTreeMap<String, FileAnalysis>,
    match_thr: f32,
    redo: bool,
) -> IdentifyPlan {
    let list = speakers(doc);
    let todo: Vec<&String> = analyses.keys().filter(|m| redo || speaker_map(doc, m).is_none()).collect();
    let known_files: Vec<(FileAnalysis, BTreeMap<String, String>)> = doc
        .project
        .media
        .keys()
        .filter(|m| !todo.contains(m))
        .filter_map(|m| Some((analyses.get(m).cloned().or_else(|| cached(bundle, doc, m))?, speaker_map(doc, m)?)))
        .collect();
    let refs: Vec<(&FileAnalysis, &BTreeMap<String, String>)> = known_files.iter().map(|(a, m)| (a, m)).collect();
    let mut known = sp::voices_from(&refs);
    // Speakers on the list with no voice yet (all their files re-identified) still keep their ids out of reuse.
    known.retain(|v| list.iter().any(|s| s.id == v.id));
    let files: Vec<FileToMatch<'_>> =
        todo.iter().map(|m| FileToMatch { key: m.as_str(), analysis: &analyses[*m] }).collect();
    let mut ids = next_ids(&list);
    let (maps, voices) = sp::match_files(&files, &known, match_thr, &mut ids);
    let mut all = list.clone();
    let mut added = Vec::new();
    for v in voices {
        if all.iter().any(|s| s.id == v.id) {
            continue;
        }
        let s = Speaker { id: v.id.clone(), name: v.id.clone(), color: PALETTE[all.len() % PALETTE.len()].into() };
        added.push(s.clone());
        all.push(s);
    }
    let mut ops = Vec::new();
    if !added.is_empty() {
        ops.push(set_speakers_op(&all));
    }
    for (m, map) in &maps {
        if speaker_map(doc, m).as_ref() != Some(map) {
            ops.push(set_map_op(m, map));
        }
    }
    IdentifyPlan { ops, per_media: maps, added }
}

#[cfg(feature = "media")]
pub fn identify_speakers(ctx: &mut dyn ToolCtx, a: &Args) -> Result<Receipt, Fail> {
    let thr = threshold(a, "threshold", sp::DEFAULT_THRESHOLD)?;
    let match_thr = threshold(a, "match", sp::DEFAULT_MATCH)?;
    let redo = a.bool("redo");
    let bundle = ctx.bundle(a.project())?;
    let (doc, bundle, _) = crate::ctx::snapshot(ctx, &bundle)?;
    let names = a.strings("media");
    let media: Vec<String> = if names.is_empty() {
        sound_media(&doc)
    } else {
        names.iter().map(|q| crate::tools::media::find_media(&doc, &bundle, q)).collect::<Result<_, _>>()?
    };
    if media.is_empty() {
        return Err(Fail::new("media.none", "the project has no media file with sound to identify speakers in"));
    }
    let mut analyses = BTreeMap::new();
    for m in &media {
        if !redo && speaker_map(&doc, m).is_some() {
            continue;
        }
        match analyse(&bundle, &doc, m, thr)? {
            Analysed::Ready(x) => {
                analyses.insert(m.clone(), x);
            }
            Analysed::NotInstalled(v, text) => return Ok(Receipt::new(v, text)),
        }
    }
    edit(ctx, &bundle, |w| {
        let plan = plan_identify(w.doc(), w.bundle(), &analyses, match_thr, redo);
        let doc = w.doc();
        let summary_media: Vec<Value> = media
            .iter()
            .map(|m| {
                let map = plan.per_media.get(m).cloned().or_else(|| speaker_map(doc, m)).unwrap_or_default();
                let mut ids: Vec<&String> = map.values().collect();
                ids.sort();
                ids.dedup();
                json!({"media": m, "speakers": ids, "identified": plan.per_media.contains_key(m)})
            })
            .collect();
        let what = format!(
            "{} in {}{}",
            plural(plan.added.len(), "new speaker"),
            plural(plan.per_media.len(), "file"),
            if plan.per_media.len() < media.len() { " (others already identified)" } else { "" }
        );
        if plan.ops.is_empty() {
            return Ok(Receipt::new(
                json!({"status": "ready", "rev": w.rev(), "media": summary_media, "added": []}),
                format!("no change: {what}"),
            ));
        }
        let rev = w.apply(plan.ops.clone(), format!("identify speakers: {what}"))?;
        let list = speakers(w.doc());
        let added: Vec<Value> =
            plan.added.iter().map(|s| json!({"id": s.id, "name": s.name, "color": s.color})).collect();
        let text = format!(
            "rev {rev}: {what}{}\nspeakers: {}",
            via(w),
            list.iter().map(|s| format!("{} \"{}\"", s.id, s.name)).collect::<Vec<_>>().join(", ")
        );
        Ok(Receipt::new(json!({"status": "ready", "rev": rev, "media": summary_media, "added": added}), text))
    })
}

#[cfg(feature = "media")]
/// Seconds each speaker talks in each identified media file.
fn talk_time(bundle: &Path, doc: &Document) -> BTreeMap<String, BTreeMap<String, f64>> {
    let mut out: BTreeMap<String, BTreeMap<String, f64>> = BTreeMap::new();
    for m in doc.project.media.keys() {
        for (a, b, s) in ranges(bundle, doc, m) {
            *out.entry(s).or_default().entry(m.clone()).or_default() += (b - a) as f64 / 1e6;
        }
    }
    out
}

pub fn list_speakers(ctx: &mut dyn ToolCtx, a: &Args) -> Result<Receipt, Fail> {
    let bundle = ctx.bundle(a.project())?;
    read(ctx, &bundle, |p| {
        let doc = p.doc();
        let list = speakers(doc);
        let times = talk_time(p.bundle(), doc);
        let pending: Vec<String> = sound_media(doc).into_iter().filter(|m| speaker_map(doc, m).is_none()).collect();
        let mut text = format!("{} (rev {})", plural(list.len(), "speaker"), p.rev());
        let rows: Vec<Value> = list
            .iter()
            .map(|s| {
                let t = times.get(&s.id).cloned().unwrap_or_default();
                let total: f64 = t.values().sum();
                text.push_str(&format!("\n{}\t{}\t{}\t{:.1}s", s.id, s.name, s.color, total));
                let per: Map<String, Value> =
                    t.iter().map(|(m, x)| (m.clone(), json!((x * 10.0).round() / 10.0))).collect();
                json!({"id": s.id, "name": s.name, "color": s.color, "seconds": (total * 10.0).round() / 10.0, "media": per})
            })
            .collect();
        if !pending.is_empty() {
            text.push_str(&format!("\nnot identified yet: {}", pending.join(", ")));
        }
        Ok(Receipt::new(json!({"rev": p.rev(), "speakers": rows, "notIdentified": pending}), text))
    })
}

pub fn update_speaker(ctx: &mut dyn ToolCtx, a: &Args) -> Result<Receipt, Fail> {
    let id = a.req_str("id")?.to_string();
    let name = a.str("name").map(|s| s.trim().to_string());
    let color = a.str("color").map(str::to_ascii_lowercase);
    if name.is_none() && color.is_none() {
        return Err(Fail::new("argument.missing", "update_speaker needs `name` or `color`"));
    }
    if name.as_deref().is_some_and(str::is_empty) {
        return Err(Fail::new("argument.invalid", "`name` must not be empty"));
    }
    if let Some(c) = &color
        && !is_color(c)
    {
        return Err(Fail::new("argument.invalid", format!("`color` must be #rrggbb, got {c}")));
    }
    let bundle = ctx.bundle(a.project())?;
    edit(ctx, &bundle, |w| {
        let mut list = speakers(w.doc());
        let Some(s) = list.iter_mut().find(|s| s.id == id) else { return Err(unknown(&id, &speakers(w.doc()))) };
        let before = s.clone();
        if let Some(n) = &name {
            s.name = n.clone();
        }
        if let Some(c) = &color {
            s.color = c.clone();
        }
        let after = s.clone();
        if before == after {
            return Ok(Receipt::new(json!({"rev": w.rev(), "speaker": speakers_json(&[after])[0]}), "no change"));
        }
        let what = if before.name != after.name {
            format!("rename speaker {id} \"{}\" to \"{}\"", before.name, after.name)
        } else {
            format!("recolour speaker {id} to {}", after.color)
        };
        let rev = w.apply(vec![set_speakers_op(&list)], what.clone())?;
        Ok(Receipt::new(
            json!({"rev": rev, "speaker": speakers_json(&[after])[0]}),
            format!("rev {rev}: {what}{}", via(w)),
        ))
    })
}

pub fn merge_speakers(ctx: &mut dyn ToolCtx, a: &Args) -> Result<Receipt, Fail> {
    let from = a.req_str("from")?.to_string();
    let into = a.req_str("into")?.to_string();
    if from == into {
        return Err(Fail::new("argument.invalid", "`from` and `into` are the same speaker"));
    }
    let media_q = a.str("media").map(str::to_string);
    let bundle = ctx.bundle(a.project())?;
    edit(ctx, &bundle, |w| {
        let doc = w.doc().clone();
        let list = speakers(&doc);
        for id in [&from, &into] {
            if !list.iter().any(|s| &s.id == id) {
                return Err(unknown(id, &list));
            }
        }
        let media: Vec<String> = match &media_q {
            Some(q) => vec![crate::tools::media::find_media(&doc, w.bundle(), q)?],
            None => doc.project.media.keys().cloned().collect(),
        };
        let mut ops = Vec::new();
        let mut touched = Vec::new();
        for m in &media {
            let Some(mut map) = speaker_map(&doc, m) else { continue };
            let mut changed = false;
            for v in map.values_mut() {
                if *v == from {
                    *v = into.clone();
                    changed = true;
                }
            }
            if changed {
                ops.push(set_map_op(m, &map));
                touched.push(m.clone());
            }
        }
        if media_q.is_none() {
            let rest: Vec<Speaker> = list.iter().filter(|s| s.id != from).cloned().collect();
            ops.push(set_speakers_op(&rest));
        } else if touched.is_empty() {
            return Err(Fail::new(
                "speaker.notInMedia",
                format!("speaker {from} does not speak in {}", media_q.as_deref().unwrap_or_default()),
            ));
        }
        let what = match &media_q {
            Some(_) => format!("merge speaker {from} into {into} in {}", touched.join(", ")),
            None => format!("merge speaker {from} into {into} in {}", plural(touched.len(), "file")),
        };
        let rev = w.apply(ops, what.clone())?;
        Ok(Receipt::new(
            json!({"rev": rev, "from": from, "into": into, "media": touched}),
            format!("rev {rev}: {what}{}", via(w)),
        ))
    })
}

#[cfg(feature = "media")]
pub fn split_speaker(ctx: &mut dyn ToolCtx, a: &Args) -> Result<Receipt, Fail> {
    let id = a.req_str("id")?.to_string();
    let media_q = a.req_str("media")?.to_string();
    let name = a.str("name").map(|s| s.trim().to_string()).filter(|s| !s.is_empty());
    let bundle = ctx.bundle(a.project())?;
    edit(ctx, &bundle, |w| {
        let doc = w.doc().clone();
        let mut list = speakers(&doc);
        if !list.iter().any(|s| s.id == id) {
            return Err(unknown(&id, &list));
        }
        let media = crate::tools::media::find_media(&doc, w.bundle(), &media_q)?;
        let (Some(mut map), Some(an)) = (speaker_map(&doc, &media), cached(w.bundle(), &doc, &media)) else {
            return Err(Fail::new("speaker.notInMedia", format!("speaker {id} does not speak in {media}")));
        };
        // The speaker's largest cluster (whole, not already split) that can be split.
        let cluster = an
            .clusters
            .iter()
            .filter(|c| c.parts.len() == 2 && map.get(&c.id) == Some(&id))
            .filter(|c| (0..2u8).all(|p| !map.contains_key(&sp::part_id(&c.id, p))))
            .max_by_key(|c| c.windows);
        let Some(c) = cluster else {
            return Err(Fail::new(
                "speaker.cannotSplit",
                format!("speaker {id} has too little voice in {media} to split, or it is already split there"),
            ));
        };
        let new = { next_ids(&list)(0) };
        map.insert(sp::part_id(&c.id, 0), id.clone());
        map.insert(sp::part_id(&c.id, 1), new.clone());
        let s = Speaker {
            id: new.clone(),
            name: name.clone().unwrap_or_else(|| new.clone()),
            color: PALETTE[list.len() % PALETTE.len()].into(),
        };
        list.push(s.clone());
        let what = format!("split speaker {id} in {media}: new speaker {new}");
        let rev = w.apply(vec![set_speakers_op(&list), set_map_op(&media, &map)], what.clone())?;
        Ok(Receipt::new(
            json!({"rev": rev, "speaker": id, "media": media, "added": speakers_json(&[s])[0]}),
            format!("rev {rev}: {what}{}", via(w)),
        ))
    })
}
