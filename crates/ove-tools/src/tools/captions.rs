//! Caption tools (add-speakers-and-caption-tools D4, D5, D8): `caption_from_transcript` builds caption items from the
//! timeline transcript with words, characters and lines per caption, gap closing and case; `import_subtitles` reads an
//! SRT or WebVTT file into a new caption track; `export_subtitles` writes a caption track as SRT or WebVTT. Each change
//! is one revision. The line limit measures with the renderer's caption layout, so it matches the export.

use std::path::{Path, PathBuf};

use serde_json::{Value, json};

use ove_core::model::{Document, Item};
use ove_core::ops::Op;
use ove_core::time::{Micros, micros_to_json};
use ove_transcribe::captions::{CaptionOptions, TextCase};
use ove_transcribe::segment::Segment;
use ove_transcribe::subtitles::{self, Cue, Format};
use ove_transcribe::transcript::Word;

use crate::ctx::{ToolCtx, edit, read, via};
use crate::fail::{Fail, plural};
use crate::receipt::Receipt;
use crate::spec::Kind::{Bool, Int, List, Num, Str};
use crate::spec::{Arg, Args, arg, req};

pub const CAPTION_FROM_TRANSCRIPT_ABOUT: &str = "Build caption items from the timeline transcript (transcribe_media first), as one revision with apply, else a dry run listing the captions. Captions break at sentence ends and long pauses; a caption over a limit splits at a clause boundary, else near its middle. Limits: wordsPerCaption, maxChars (default 42), maxLines (measured with the caption style's real text layout at the project's canvas size, so it matches the export), and maxGap (0–2 s, default 0.5: shorter gaps between captions are closed). case: asWritten (default), upper, lower or sentence. A word longer than a limit gets its own caption and a warning naming it. The captions go on the caption track, replacing captions they overlap when replace is true, else on a new caption track.";
pub const CAPTION_FROM_TRANSCRIPT_ARGS: &[Arg] = &[
    crate::registry::PROJECT,
    arg("wordsPerCaption", Int, "Most words per caption"),
    arg("maxChars", Int, "Most characters per caption, spaces included (default 42)"),
    arg("maxLines", Int, "Most lines a caption may draw on with its style"),
    arg("maxGap", Num, "Close gaps between captions up to this many seconds, 0–2 (default 0.5)"),
    arg("case", Str, "asWritten (default), upper, lower or sentence"),
    arg("preset", Str, "Caption style id (default the default style)"),
    arg("language", Str, "Use the transcripts in this language (ISO 639-1)"),
    arg("trackName", Str, "Name of a new caption track"),
    arg("clips", List, "Only the words of these clips (default every clip with a transcript)"),
    arg("replace", Bool, "Replace captions the new ones overlap on the caption track (default false: a new track)"),
    arg("apply", Bool, "Add the captions (default false: a dry run)"),
];

pub const IMPORT_SUBTITLES_ABOUT: &str = "Import an SRT or WebVTT file as caption items on a new caption track, keeping the file's timing, as one revision. Markup tags are removed and HTML entities decoded; UTF-8 with or without a byte-order mark, UTF-16 and Windows-1252 files read correctly. A cue with an unreadable time line fails the import with its line number, and nothing changes.";
pub const IMPORT_SUBTITLES_ARGS: &[Arg] = &[
    crate::registry::PROJECT,
    req("file", Str, "Path of the .srt or .vtt file"),
    arg("trackName", Str, "Name of the new caption track (default the file name)"),
    arg("offset", Num, "Seconds added to every cue (default 0)"),
    arg("preset", Str, "Caption style id for the new items"),
];

pub const EXPORT_SUBTITLES_ABOUT: &str = "Write a caption track as an SRT or WebVTT file (format from `format` or the file extension). wordTimestamps adds WebVTT word timestamps from the captions' word timings. Refused with captions.none when the project has no caption track with captions.";
pub const EXPORT_SUBTITLES_ARGS: &[Arg] = &[
    crate::registry::PROJECT,
    req("out", Str, "Path of the file to write (.srt or .vtt)"),
    arg("format", Str, "srt or vtt (default from the extension)"),
    arg("track", Str, "Caption track id or name (default the first caption track with captions)"),
    arg("wordTimestamps", Bool, "WebVTT only: add word timestamps"),
];

pub const TRANSLATE_CAPTIONS_ABOUT: &str = "Translate a caption track into another language as a new caption track with the same timings and `language` set, as one revision; word highlights move through the translated words (word times spread by character share). You are the translator: call first without `translations` to get each caption's id and text (nothing changes), then again with `translations`, an object of caption id to translated text covering every id exactly. Missing or unknown ids are refused with captions.translationIds naming them, and nothing changes.";
pub const TRANSLATE_CAPTIONS_ARGS: &[Arg] = &[
    crate::registry::PROJECT,
    req("language", Str, "Target language (ISO 639-1, for example es)"),
    arg("track", Str, "Caption track id or name (default the first caption track with captions)"),
    arg(
        "translations",
        crate::spec::Kind::Json(r#"{"type": "object", "additionalProperties": {"type": "string"}}"#),
        "Caption id to translated text, for every caption of the track (leave out to get the captions)",
    ),
];

/// Item ids for new caption items, unique per process.
fn new_id() -> String {
    crate::tools::edit::new_id()
}

/// The caption item of one caption: timeline start and end, text, and word timings (timeline times) when known.
pub fn caption_item(id: &str, track: &str, c: &Segment, preset: Option<&str>) -> Value {
    let start = c.start_us;
    let rel = |t: Micros| micros_to_json((t - start).max(0));
    let mut seg = json!({"id": "s1", "text": c.text, "startTime": 0, "endTime": rel(c.end_us)});
    if !c.words.is_empty() {
        seg["wordTimings"] = c
            .words
            .iter()
            .map(|w| json!({"word": w.text, "start": rel(w.start_us), "end": rel(w.end_us.min(c.end_us))}))
            .collect();
    }
    let mut item = json!({
        "id": id,
        "trackId": track,
        "type": "caption",
        "startTime": micros_to_json(start),
        "endTime": micros_to_json(c.end_us.max(start + 1000)),
        "name": "Caption",
        "captionText": c.text,
        "captionSegments": [seg],
    });
    if let Some(p) = preset {
        item["captionPresetId"] = p.into();
    }
    item
}

/// A new caption track's ops and id: `t_captions` when free, else a fresh id.
fn new_track(doc: &Document, name: &str, ops: &mut Vec<Op>, extra: Option<(&str, Value)>) -> String {
    let id = if doc.track("t_captions").is_none() && !ops_add_track(ops, "t_captions") {
        "t_captions".to_string()
    } else {
        format!("t_{}", new_id().trim_start_matches("i_"))
    };
    let mut track = json!({"id": id, "name": name, "order": 0, "type": "caption"});
    if let Some((k, v)) = extra {
        track[k] = v;
    }
    ops.push(Op::AddTrack { track });
    id
}

fn ops_add_track(ops: &[Op], id: &str) -> bool {
    ops.iter().any(|o| matches!(o, Op::AddTrack { track } if track.get("id").and_then(Value::as_str) == Some(id)))
}

/// Ops that put `captions` on a caption track: the first caption track when nothing on it overlaps (or `replace`
/// removes what overlaps), else a new track named `track_name`.
pub fn caption_ops(
    doc: &Document,
    captions: &[Segment],
    preset: Option<&str>,
    replace: bool,
    track_name: Option<&str>,
) -> Vec<Op> {
    if captions.is_empty() {
        return Vec::new();
    }
    let (lo, hi) = (captions[0].start_us, captions[captions.len() - 1].end_us);
    let mut ops = Vec::new();
    let existing = doc
        .project
        .tracks
        .iter()
        .filter(|t| t.kind == "caption" && t.timeline_id() == ove_core::schema::MAIN_TIMELINE)
        .min_by_key(|t| t.order);
    let track_id = match (existing, track_name) {
        (Some(t), None) => {
            let clash: Vec<String> =
                doc.items_on_track(&t.id).iter().filter(|i| i.start < hi && i.end > lo).map(|i| i.id.clone()).collect();
            if clash.is_empty() {
                t.id.clone()
            } else if replace {
                ops.push(Op::RemoveItems { ids: clash });
                t.id.clone()
            } else {
                new_track(doc, "Captions 2", &mut ops, None)
            }
        }
        (_, name) => new_track(doc, name.unwrap_or("Captions"), &mut ops, None),
    };
    for c in captions {
        ops.push(Op::AddItem { item: caption_item(&new_id(), &track_id, c, preset) });
    }
    ops
}

fn options(a: &Args) -> Result<CaptionOptions, Fail> {
    let d = CaptionOptions::default();
    let pos = |k: &str| -> Result<Option<usize>, Fail> {
        match a.i64(k) {
            None => Ok(None),
            Some(n) if n >= 1 => Ok(Some(n as usize)),
            Some(n) => Err(Fail::new("argument.invalid", format!("`{k}` must be 1 or more, got {n}"))),
        }
    };
    let gap = match a.f64("maxGap") {
        None => d.max_gap_us,
        Some(g) if (0.0..=2.0).contains(&g) => (g * 1e6).round() as i64,
        Some(g) => return Err(Fail::new("argument.invalid", format!("`maxGap` must be 0–2 seconds, got {g}"))),
    };
    let case = match a.str("case") {
        None => d.case,
        Some(c) => TextCase::parse(c).ok_or_else(|| {
            Fail::new("argument.invalid", format!("`case` is asWritten, upper, lower or sentence, not {c}"))
        })?,
    };
    Ok(CaptionOptions {
        max_words: pos("wordsPerCaption")?,
        max_chars: pos("maxChars")?.unwrap_or(d.max_chars),
        max_lines: pos("maxLines")?,
        max_gap_us: gap,
        case,
        ..d
    })
}

fn check_preset(p: Option<&str>) -> Result<(), Fail> {
    #[cfg(feature = "media")]
    if let Some(id) = p
        && ove_render::captions_presets::preset(id).is_none()
    {
        return Err(Fail::new("argument.invalid", format!("no caption style {id}")));
    }
    let _ = p;
    Ok(())
}

/// Builds captions with the caption style's line counter at the project's reference canvas.
#[cfg(feature = "media")]
pub fn build_for(
    doc: &Document,
    words: &[Word],
    opts: &CaptionOptions,
    preset: Option<&str>,
) -> ove_transcribe::captions::Built {
    let mut fields = serde_json::Map::new();
    if let Some(p) = preset {
        fields.insert("captionPresetId".into(), p.into());
    }
    let (w, h) = ove_render::eval::reference_size(&doc.project.aspect_ratio);
    let mut cache = ove_render::captions::CaptionCache::default();
    let mut lines =
        |ws: &[String]| ove_render::captions::line_count(&mut cache, &fields, ws, (w as f32, h as f32), 1.0);
    ove_transcribe::captions::build(words, opts, &mut lines)
}

#[cfg(not(feature = "media"))]
pub fn build_for(
    _: &Document,
    words: &[Word],
    opts: &CaptionOptions,
    _: Option<&str>,
) -> ove_transcribe::captions::Built {
    // Without the renderer there is no line layout: the line limit is not measured (the tool refuses it first).
    ove_transcribe::captions::build(words, opts, &mut |_| 1)
}

pub fn caption_from_transcript(ctx: &mut dyn ToolCtx, a: &Args) -> Result<Receipt, Fail> {
    let opts = options(a)?;
    if cfg!(not(feature = "media")) && opts.max_lines.is_some() {
        return Err(Fail::new("media.unavailable", "`maxLines` needs the renderer; build ove with `--features media`"));
    }
    let preset = a.str("preset").map(str::to_string);
    check_preset(preset.as_deref())?;
    let (apply, replace, name) = (a.bool("apply"), a.bool("replace"), a.str("trackName").map(str::to_string));
    let bundle = ctx.bundle(a.project())?;
    edit(ctx, &bundle, |w| {
        let doc = w.doc().clone();
        let (tw, untranscribed, _) = crate::tools::transcript::words_of(w.bundle(), &doc, a)?;
        let words: Vec<Word> = tw
            .iter()
            .map(|x| Word {
                text: x.text.clone(),
                start_us: (x.start * 1e6).round() as i64,
                end_us: (x.end * 1e6).round() as i64,
                confidence: 1.0,
            })
            .collect();
        if words.is_empty() {
            return Err(Fail::new(
                "transcript.none",
                format!(
                    "there are no transcribed words to caption{}; run transcribe_media first",
                    if untranscribed.is_empty() {
                        String::new()
                    } else {
                        format!(" ({} not transcribed)", untranscribed.join(", "))
                    }
                ),
            ));
        }
        let built = build_for(&doc, &words, &opts, preset.as_deref());
        let list: Vec<Value> = built
            .captions
            .iter()
            .map(|c| json!({"start": c.start_us as f64 / 1e6, "end": c.end_us as f64 / 1e6, "text": c.text, "words": c.words.len()}))
            .collect();
        let mut v = json!({"captions": list, "count": built.captions.len(), "warnings": built.warnings,
            "untranscribed": untranscribed, "dryRun": !apply});
        let mut text = plural(built.captions.len(), "caption").to_string();
        for wn in &built.warnings {
            text.push_str(&format!("\nwarning: {wn}"));
        }
        if !apply {
            v["rev"] = w.rev().into();
            for c in built.captions.iter().take(20) {
                text.push_str(&format!("\n{:.2}\t{:.2}\t{}", c.start_us as f64 / 1e6, c.end_us as f64 / 1e6, c.text));
            }
            return Ok(Receipt::new(v, format!("would add {text}")));
        }
        let ops = caption_ops(&doc, &built.captions, preset.as_deref(), replace, name.as_deref());
        let rev = w.apply(ops, format!("captions from transcript ({})", plural(built.captions.len(), "caption")))?;
        v["rev"] = rev.into();
        Ok(Receipt::new(v, format!("rev {rev}: added {text}{}", via(w))))
    })
}

pub fn import_subtitles(ctx: &mut dyn ToolCtx, a: &Args) -> Result<Receipt, Fail> {
    let file = PathBuf::from(a.req_str("file")?);
    let offset = (a.f64("offset").unwrap_or(0.0) * 1e6).round() as i64;
    let preset = a.str("preset").map(str::to_string);
    check_preset(preset.as_deref())?;
    let bytes = std::fs::read(&file)
        .map_err(|e| Fail::new("file.unreadable", format!("could not read {}: {e}", file.display())))?;
    let cues = subtitles::parse(&subtitles::decode(&bytes)).map_err(|e| {
        let details = match &e {
            subtitles::ParseError::BadTime { line, .. } | subtitles::ParseError::Backwards { line } => {
                json!({"line": line})
            }
            subtitles::ParseError::Empty => Value::Null,
        };
        Fail::new(e.code(), format!("{}: {e}; nothing was imported", file.display())).details(details)
    })?;
    let name = a.str("trackName").map(str::to_string).unwrap_or_else(|| {
        file.file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or_else(|| "Subtitles".into())
    });
    let bundle = ctx.bundle(a.project())?;
    edit(ctx, &bundle, |w| {
        let mut ops = Vec::new();
        let track = new_track(w.doc(), &name, &mut ops, None);
        let mut shown = 0;
        for c in &cues {
            let (s, e) = (c.start_us + offset, c.end_us + offset);
            if e <= 0 {
                continue;
            }
            let seg = Segment { text: c.text.replace('\n', " "), start_us: s.max(0), end_us: e, words: Vec::new() };
            ops.push(Op::AddItem { item: caption_item(&new_id(), &track, &seg, preset.as_deref()) });
            shown += 1;
        }
        let fname = file.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
        let rev = w.apply(ops, format!("import subtitles {fname} ({})", plural(shown, "caption")))?;
        Ok(Receipt::new(
            json!({"rev": rev, "track": track, "captions": shown}),
            format!("rev {rev}: imported {} from {fname} on track {name}{}", plural(shown, "caption"), via(w)),
        ))
    })
}

/// The caption track to export: by id or name, else the first caption track (by order) with captions.
fn caption_track(doc: &Document, q: Option<&str>) -> Result<String, Fail> {
    let tracks: Vec<_> = doc.project.tracks.iter().filter(|t| t.kind == "caption").collect();
    if let Some(q) = q {
        return tracks
            .iter()
            .find(|t| t.id == q || t.name.eq_ignore_ascii_case(q))
            .map(|t| t.id.clone())
            .ok_or_else(|| Fail::new("track.unknown", format!("no caption track {q}")));
    }
    let mut with: Vec<_> = tracks.into_iter().filter(|t| !doc.items_on_track(&t.id).is_empty()).collect();
    with.sort_by_key(|t| t.order);
    with.first().map(|t| t.id.clone()).ok_or_else(|| {
        Fail::new("captions.none", "there are no captions to export: the project has no caption track with captions")
    })
}

/// A caption item as a cue, with its word timings in timeline time.
pub fn cue_of(i: &Item) -> Cue {
    let text = i.fields.get("captionText").and_then(Value::as_str).unwrap_or_default().to_string();
    let mut words = Vec::new();
    for seg in i.fields.get("captionSegments").and_then(Value::as_array).into_iter().flatten() {
        for wt in seg.get("wordTimings").and_then(Value::as_array).into_iter().flatten() {
            let t = |k: &str| wt.get(k).and_then(Value::as_f64).map(|s| i.start + (s * 1e6).round() as i64);
            if let (Some(w), Some(s), Some(e)) = (wt.get("word").and_then(Value::as_str), t("start"), t("end")) {
                words.push((w.to_string(), s, e));
            }
        }
    }
    Cue { start_us: i.start, end_us: i.end, text, words }
}

pub fn export_subtitles(ctx: &mut dyn ToolCtx, a: &Args) -> Result<Receipt, Fail> {
    let out = PathBuf::from(a.req_str("out")?);
    let format = match a.str("format") {
        Some(f) => {
            Format::parse(f).ok_or_else(|| Fail::new("format.unknown", format!("format is srt or vtt, not {f}")))?
        }
        None => Format::of_path(&out).ok_or_else(|| {
            Fail::new("format.unknown", format!("{} does not end in .srt or .vtt; give `format`", out.display()))
        })?,
    };
    let words = a.bool("wordTimestamps");
    let track_q = a.str("track").map(str::to_string);
    let bundle = ctx.bundle(a.project())?;
    let (track, cues) = read(ctx, &bundle, |p| {
        let doc = p.doc();
        let track = caption_track(doc, track_q.as_deref())?;
        let mut items = doc.items_on_track(&track);
        items.sort_by_key(|i| (i.start, i.end));
        Ok((track, items.into_iter().map(cue_of).collect::<Vec<_>>()))
    })?;
    if cues.is_empty() {
        return Err(Fail::new("captions.none", format!("there are no captions to export on track {track}")));
    }
    let text = subtitles::write(&cues, format, words && format == Format::Vtt);
    write_file(&out, &text)?;
    Ok(Receipt::new(
        json!({"path": out, "format": format.extension(), "track": track, "cues": cues.len(), "bytes": text.len()}),
        format!("wrote {} ({} cues, {})", out.display(), cues.len(), format.extension()),
    ))
}

fn write_file(out: &Path, text: &str) -> Result<(), Fail> {
    std::fs::write(out, text)
        .map_err(|e| Fail::new("file.unwritable", format!("could not write {}: {e}", out.display())))
}

/// What a translator is asked: the target language and each caption's id and text.
#[derive(Debug, Clone, PartialEq, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct TranslationRequest {
    pub language: String,
    pub captions: Vec<(String, String)>,
}

impl TranslationRequest {
    /// The prompt an agent answers with strict JSON: an object of caption id to translated text.
    pub fn prompt(&self) -> String {
        let list: serde_json::Map<String, Value> =
            self.captions.iter().map(|(id, t)| (id.clone(), Value::String(t.clone()))).collect();
        format!(
            "Translate these captions into the language with ISO 639-1 code \"{}\". Answer with only a JSON object that maps every caption id below to its translated text, with exactly these ids and nothing else.\n{}",
            self.language,
            Value::Object(list)
        )
    }
}

/// Something that translates captions: the connected agent.
pub trait Translator {
    /// Caption id to translated text. `Err` with `agent.none` when no agent is connected.
    fn translate(&mut self, req: &TranslationRequest) -> Result<serde_json::Map<String, Value>, Fail>;
}

/// The caption track's captions in time order.
fn track_captions<'a>(doc: &'a Document, track: &str) -> Vec<&'a Item> {
    let mut items = doc.items_on_track(track);
    items.sort_by_key(|i| (i.start, i.end));
    items
}

/// Ids missing from `got`, and ids in `got` that are not captions.
type Mismatch = (Vec<String>, Vec<String>);

fn id_mismatch(want: &[(String, String)], got: &serde_json::Map<String, Value>) -> Option<Mismatch> {
    let missing: Vec<String> =
        want.iter().filter(|(id, _)| !got.get(id).is_some_and(Value::is_string)).map(|(id, _)| id.clone()).collect();
    let extra: Vec<String> = got.keys().filter(|k| !want.iter().any(|(id, _)| id == *k)).cloned().collect();
    (!missing.is_empty() || !extra.is_empty()).then_some((missing, extra))
}

/// Word timings spread over `text`'s words by character share, from `start` to `end` (microseconds).
pub fn spread_words(text: &str, start: Micros, end: Micros) -> Vec<Word> {
    let words: Vec<&str> = text.split_whitespace().collect();
    let total: usize = words.iter().map(|w| w.chars().count().max(1)).sum();
    let len = (end - start).max(0) as f64;
    let mut at = 0usize;
    words
        .iter()
        .map(|w| {
            let n = w.chars().count().max(1);
            let s = start + (len * at as f64 / total.max(1) as f64).round() as i64;
            at += n;
            let e = start + (len * at as f64 / total.max(1) as f64).round() as i64;
            Word { text: (*w).to_string(), start_us: s, end_us: e, confidence: 1.0 }
        })
        .collect()
}

/// Translation of a caption track (design D8): asks `translator`, checks the id set, asks once more on a mismatch,
/// and returns the ops of a new caption track with `language` set and the same timings, the new track's id and the
/// number of captions.
pub fn translate_ops(
    doc: &Document,
    track_q: Option<&str>,
    language: &str,
    translator: &mut dyn Translator,
) -> Result<(Vec<Op>, String, usize), Fail> {
    let lang = language.trim();
    if lang.is_empty() || lang.len() > 12 || !lang.chars().all(|c| c.is_ascii_alphanumeric() || c == '-') {
        return Err(Fail::new(
            "argument.invalid",
            format!("`language` must be a language code such as es, got {language:?}"),
        ));
    }
    let track = caption_track(doc, track_q)?;
    let items = track_captions(doc, &track);
    let req = TranslationRequest {
        language: lang.to_string(),
        captions: items
            .iter()
            .map(|i| {
                (i.id.clone(), i.fields.get("captionText").and_then(Value::as_str).unwrap_or_default().to_string())
            })
            .collect(),
    };
    let mut got = translator.translate(&req)?;
    if id_mismatch(&req.captions, &got).is_some() {
        got = translator.translate(&req)?;
    }
    if let Some((missing, extra)) = id_mismatch(&req.captions, &got) {
        let mut parts = Vec::new();
        if !missing.is_empty() {
            parts.push(format!("missing caption ids: {}", missing.join(", ")));
        }
        if !extra.is_empty() {
            parts.push(format!("unknown ids: {}", extra.join(", ")));
        }
        return Err(Fail::new(
            "captions.translationIds",
            format!("the translation does not match the captions ({}); nothing changed", parts.join("; ")),
        )
        .details(json!({"missing": missing, "unknown": extra})));
    }
    let name = format!(
        "{} ({lang})",
        doc.track(&track).map(|t| t.name.clone()).filter(|n| !n.is_empty()).unwrap_or_else(|| "Captions".into())
    );
    let mut ops = Vec::new();
    let new = new_track(doc, &name, &mut ops, Some(("language", json!(lang))));
    for i in &items {
        let text = got.get(&i.id).and_then(Value::as_str).unwrap_or_default().trim().to_string();
        let seg = Segment { words: spread_words(&text, i.start, i.end), text, start_us: i.start, end_us: i.end };
        let mut item = caption_item(&new_id(), &new, &seg, None);
        // The source caption's style and position carry over.
        for k in [
            "captionPresetId",
            "captionPosition",
            "captionFontSize",
            "captionFontFamily",
            "captionTextColor",
            "captionHighlightColor",
        ] {
            if let Some(v) = i.fields.get(k) {
                item[k] = v.clone();
            }
        }
        ops.push(Op::AddItem { item });
    }
    Ok((ops, new, items.len()))
}

/// The translations an agent passed to the tool: one answer, no second ask.
struct Given(serde_json::Map<String, Value>);

impl Translator for Given {
    fn translate(&mut self, _: &TranslationRequest) -> Result<serde_json::Map<String, Value>, Fail> {
        Ok(self.0.clone())
    }
}

pub fn translate_captions(ctx: &mut dyn ToolCtx, a: &Args) -> Result<Receipt, Fail> {
    let language = a.req_str("language")?.to_string();
    let track_q = a.str("track").map(str::to_string);
    let given = match a.value("translations") {
        None | Some(Value::Null) => None,
        Some(Value::Object(m)) => Some(m.clone()),
        Some(_) => return Err(Fail::new("argument.invalid", "`translations` must be an object of caption id to text")),
    };
    let surface = ctx.surface();
    let bundle = ctx.bundle(a.project())?;
    let Some(given) = given else {
        if !surface.is_agent() {
            return Err(Fail::new(
                "agent.none",
                "translation needs an agent: ask the assistant in the app (set one up in Settings > Agents), or connect an agent over MCP (`ove mcp`) and ask it to translate the captions; or pass --from with a JSON file of caption id to text",
            ));
        }
        // The agent is the translator: give it the captions to translate.
        return read(ctx, &bundle, |p| {
            let doc = p.doc();
            let track = caption_track(doc, track_q.as_deref())?;
            let caps: Vec<Value> = track_captions(doc, &track)
                .iter()
                .map(|i| json!({"id": i.id, "text": i.fields.get("captionText").and_then(Value::as_str).unwrap_or_default()}))
                .collect();
            let text = format!(
                "{} on track {track} to translate into {language}; call translate_captions again with translations: {{caption id: text}} for every id",
                plural(caps.len(), "caption")
            );
            Ok(Receipt::new(
                json!({"status": "needsTranslation", "rev": p.rev(), "track": track, "language": language, "captions": caps}),
                text,
            ))
        });
    };
    edit(ctx, &bundle, |w| {
        let mut t = Given(given.clone());
        let (ops, track, n) = translate_ops(w.doc(), track_q.as_deref(), &language, &mut t)?;
        let rev = w.apply(ops, format!("translate captions to {language} ({})", plural(n, "caption")))?;
        Ok(Receipt::new(
            json!({"status": "ready", "rev": rev, "track": track, "language": language, "captions": n}),
            format!("rev {rev}: translated {} to {language} on track {track}{}", plural(n, "caption"), via(w)),
        ))
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use ove_core::ops::apply_batch;

    /// 30 English captions, one per second.
    fn doc() -> Document {
        let mut ops =
            vec![Op::AddTrack { track: json!({"id": "t_cap", "name": "Captions", "order": 0, "type": "caption"}) }];
        for i in 0..30 {
            let seg = Segment {
                text: format!("line {i}"),
                start_us: i * 1_000_000,
                end_us: i * 1_000_000 + 900_000,
                words: vec![],
            };
            ops.push(Op::AddItem { item: caption_item(&format!("c{i:02}"), "t_cap", &seg, Some("word-pop")) });
        }
        apply_batch(&Document::new("p", "p", 1), &ops).unwrap().doc
    }

    /// A mock agent: answers from a list, one answer per ask, and counts the asks.
    struct Mock {
        answers: Vec<serde_json::Map<String, Value>>,
        asks: usize,
    }

    impl Translator for Mock {
        fn translate(&mut self, req: &TranslationRequest) -> Result<serde_json::Map<String, Value>, Fail> {
            assert!(req.prompt().contains("\"es\""));
            self.asks += 1;
            if self.answers.is_empty() {
                return Err(Fail::new("agent.none", "no agent is connected"));
            }
            Ok(self.answers.remove(0))
        }
    }

    fn all(d: &Document) -> serde_json::Map<String, Value> {
        d.items_on_track("t_cap").iter().map(|i| (i.id.clone(), json!(format!("línea {}", i.id)))).collect()
    }

    #[test]
    fn a_translation_is_a_new_track_with_the_same_timings() {
        let d = doc();
        let mut agent = Mock { answers: vec![all(&d)], asks: 0 };
        let (ops, track, n) = translate_ops(&d, None, "es", &mut agent).unwrap();
        assert_eq!((n, agent.asks), (30, 1));
        let after = apply_batch(&d, &ops).unwrap().doc;
        assert_eq!(after.track(&track).unwrap().fields["language"], "es");
        assert_eq!(after.track(&track).unwrap().name, "Captions (es)");
        let mut es = after.items_on_track(&track);
        es.sort_by_key(|i| i.start);
        let mut en = after.items_on_track("t_cap");
        en.sort_by_key(|i| i.start);
        for (a, b) in en.iter().zip(&es) {
            assert_eq!((a.start, a.end), (b.start, b.end));
            assert_eq!(b.fields["captionPresetId"], "word-pop");
            assert_eq!(b.fields["captionSegments"][0]["wordTimings"].as_array().unwrap().len(), 2);
        }
    }

    #[test]
    fn wrong_ids_are_asked_once_more_then_refused_by_name() {
        let d = doc();
        let mut short = all(&d);
        short.remove("c07");
        // Wrong, then right: the second answer is used.
        let mut agent = Mock { answers: vec![short.clone(), all(&d)], asks: 0 };
        assert!(translate_ops(&d, None, "es", &mut agent).is_ok());
        assert_eq!(agent.asks, 2);
        // Wrong twice: refused, naming the missing id.
        let mut agent = Mock { answers: vec![short.clone(), short], asks: 0 };
        let e = translate_ops(&d, None, "es", &mut agent).unwrap_err();
        assert_eq!(e.code, "captions.translationIds");
        assert!(e.message.contains("c07"), "{}", e.message);
        assert_eq!(agent.asks, 2);
    }

    #[test]
    fn no_agent_and_no_captions_are_refused() {
        let d = doc();
        let mut agent = Mock { answers: vec![], asks: 0 };
        assert_eq!(translate_ops(&d, None, "es", &mut agent).unwrap_err().code, "agent.none");
        let empty = Document::new("p", "p", 1);
        assert_eq!(translate_ops(&empty, None, "es", &mut agent).unwrap_err().code, "captions.none");
        assert_eq!(translate_ops(&d, None, "spanish please", &mut agent).unwrap_err().code, "argument.invalid");
    }

    #[test]
    fn words_spread_by_character_share() {
        let w = spread_words("aa bbbb", 0, 600_000);
        assert_eq!((w[0].start_us, w[0].end_us, w[1].start_us, w[1].end_us), (0, 200_000, 200_000, 600_000));
        assert!(spread_words("", 0, 1).is_empty());
    }

    /// Segmentation of a 1-hour transcript with the renderer-based line check (design Results).
    #[cfg(feature = "media")]
    #[test]
    fn a_one_hour_transcript_builds_in_seconds() {
        let vocab =
            ["the", "editor", "keeps", "every", "interview", "short,", "clear", "and", "honest.", "Today", "we", "cut"];
        let words: Vec<Word> = (0..10_800)
            .map(|i| {
                let s = i as i64 * 333_000;
                // About 3,000 different words, as a real hour of speech has: every new word is measured once.
                let k = (i * 7919) % 3000;
                let stem: String =
                    (0..3 + k % 7).map(|j| (b'a' + ((k / (j + 1) + j * 5) % 26) as u8) as char).collect();
                let text = if i % 9 == 8 {
                    format!("{stem}.")
                } else if k % 5 == 0 {
                    vocab[k % vocab.len()].to_string()
                } else {
                    stem
                };
                Word { text, start_us: s, end_us: s + 280_000, confidence: 1.0 }
            })
            .collect();
        let mut doc = Document::new("p", "p", 1);
        for aspect in ["9:16", "16:9"] {
            doc.project.aspect_ratio = aspect.into();
            let opts = CaptionOptions { max_lines: Some(2), max_chars: 200, ..CaptionOptions::default() };
            let t0 = std::time::Instant::now();
            let built = build_for(&doc, &words, &opts, Some("word-pop"));
            let took = t0.elapsed().as_secs_f64();
            println!("{aspect}: {} words to {} captions in {took:.2} s", words.len(), built.captions.len());
            assert!(took < 60.0, "{took} s");
            assert_eq!(built.captions.iter().map(|c| c.words.len()).sum::<usize>(), words.len());
        }
    }
}
