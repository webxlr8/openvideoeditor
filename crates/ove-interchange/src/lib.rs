//! Timeline interchange with other editors (roadmap change 15): FCPXML (Final Cut Pro, DaVinci Resolve), Final Cut
//! Pro 7 XML (Premiere Pro), CMX3600 EDL and OpenTimelineIO. Export reads the project document and reports what the
//! file can't carry; import produces one batch of document ops that adds the imported tracks, media and clips to a
//! project.
#![forbid(unsafe_code)]

pub mod edl;
pub mod fcpxml;
pub mod model;
pub mod otio;
pub mod props;
pub mod report;
pub mod xmeml;

use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;

use serde_json::{Map, Value, json};

use ove_core::model::Document;
use ove_core::ops::Op;
use ove_core::time::micros_to_json;

pub use fcpxml::{Target, Version};
pub use model::{Clip, ClipKind, Rate, Timeline, Track};
pub use props::{Crop, Key, KeyProp, KeyTrack, Props, SourceTc, Transform};
pub use report::Lost;
pub use report::{ExportReport, Omitted};

#[derive(Debug, thiserror::Error)]
pub enum Error {
    #[error("{0}")]
    Parse(String),
    #[error("unknown format: {0} (use fcpxml, xml, edl or otio)")]
    Format(String),
    /// An export option the format or target does not take.
    #[error("{0}")]
    Option(String),
}

pub type Result<T> = std::result::Result<T, Error>;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Format {
    /// FCPXML 1.10–1.14 — Final Cut Pro, DaVinci Resolve.
    Fcpxml,
    /// Final Cut Pro 7 XML — Premiere Pro, Resolve.
    Xml,
    /// CMX3600 EDL.
    Edl,
    /// OpenTimelineIO JSON.
    Otio,
}

impl Format {
    pub fn parse(s: &str) -> Result<Format> {
        match s.trim_start_matches('.').to_ascii_lowercase().as_str() {
            "fcpxml" | "fcpxmld" => Ok(Format::Fcpxml),
            "xml" | "xmeml" | "premiere" | "fcp7" => Ok(Format::Xml),
            "edl" => Ok(Format::Edl),
            "otio" | "json" => Ok(Format::Otio),
            other => Err(Error::Format(other.to_string())),
        }
    }

    /// From a file name's extension.
    pub fn from_path(p: &Path) -> Result<Format> {
        Format::parse(&p.extension().map(|e| e.to_string_lossy().into_owned()).unwrap_or_default())
    }

    pub fn extension(self) -> &'static str {
        match self {
            Format::Fcpxml => "fcpxml",
            Format::Xml => "xml",
            Format::Edl => "edl",
            Format::Otio => "otio",
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Format::Fcpxml => "FCPXML (Final Cut Pro, DaVinci Resolve)",
            Format::Xml => "XML (Premiere Pro, Final Cut Pro 7)",
            Format::Edl => "EDL (CMX3600)",
            Format::Otio => "OpenTimelineIO",
        }
    }
}

/// A written timeline file and what it leaves out.
#[derive(Debug, Clone, PartialEq)]
pub struct Exported {
    pub text: String,
    pub report: ExportReport,
}

/// What to write: format, frame rate, and for FCPXML the target editor and version.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ExportOptions {
    pub format: Format,
    pub rate: Rate,
    pub fcpxml: fcpxml::Options,
}

impl ExportOptions {
    /// The format at a rate, for the default FCPXML target and version.
    pub fn new(format: Format, rate: Rate) -> ExportOptions {
        ExportOptions { format, rate, fcpxml: fcpxml::Options::default() }
    }

    /// Sets the FCPXML target and version from their names (`resolve` / `fcp`, `1.10` … `1.14`) and checks that the
    /// target opens that version. Other formats refuse a target or version.
    pub fn with_target(mut self, target: Option<&str>, version: Option<&str>) -> Result<ExportOptions> {
        if self.format != Format::Fcpxml && (target.is_some() || version.is_some()) {
            return Err(Error::Option(format!(
                "a target and version apply to FCPXML only, not to {}",
                self.format.label()
            )));
        }
        if let Some(t) = target {
            self.fcpxml.target = Target::parse(t)?;
        }
        if let Some(v) = version {
            self.fcpxml.version = Version::parse(v)?;
        }
        self.fcpxml.check()?;
        Ok(self)
    }
}

/// Writes a project's timeline in a format. `bundle` resolves media owned by the bundle.
pub fn export(doc: &Document, bundle: Option<&Path>, format: Format, rate: Rate) -> String {
    export_with_report(doc, bundle, format, rate).text
}

/// Writes a project's timeline in a format, with the report of what the file leaves out.
pub fn export_with_report(doc: &Document, bundle: Option<&Path>, format: Format, rate: Rate) -> Exported {
    export_with(doc, bundle, &ExportOptions::new(format, rate))
}

/// Writes a project's timeline with options, with the report of what the file leaves out. The options are checked
/// by [`ExportOptions::with_target`].
pub fn export_with(doc: &Document, bundle: Option<&Path>, opts: &ExportOptions) -> Exported {
    let (t, report) = prepare(doc, bundle, opts);
    let text = match opts.format {
        Format::Fcpxml => fcpxml::write_with(&t, opts.fcpxml),
        Format::Xml => xmeml::write(&t),
        Format::Edl => edl::write(&t),
        Format::Otio => otio::write(&t),
    };
    Exported { text, report }
}

/// What an export in `format` would leave out, without writing anything.
pub fn export_report(doc: &Document, bundle: Option<&Path>, format: Format, rate: Rate) -> ExportReport {
    export_report_with(doc, bundle, &ExportOptions::new(format, rate))
}

/// What an export with options would leave out, without writing anything.
pub fn export_report_with(doc: &Document, bundle: Option<&Path>, opts: &ExportOptions) -> ExportReport {
    prepare(doc, bundle, opts).1
}

fn prepare(doc: &Document, bundle: Option<&Path>, opts: &ExportOptions) -> (Timeline, ExportReport) {
    let (t, mut report) = model::build_with(doc, bundle, opts.rate, opts.format == Format::Otio);
    report::note_format(&mut report, doc, &t, opts);
    (t, report)
}

/// Reads a timeline file.
pub fn read(text: &str, format: Format, rate: Rate) -> Result<Timeline> {
    read_with(text, format, rate, None)
}

/// Reads a timeline file; for FCPXML, `target` overrides the target the file names.
pub fn read_with(text: &str, format: Format, rate: Rate, target: Option<Target>) -> Result<Timeline> {
    match format {
        Format::Fcpxml => fcpxml::read_as(text, target),
        Format::Xml => xmeml::read(text),
        Format::Edl => edl::read(text, rate),
        Format::Otio => otio::read(text, None),
    }
}

fn media_type(p: &Path, kind: ClipKind) -> &'static str {
    let ext = p.extension().map(|e| e.to_string_lossy().to_lowercase()).unwrap_or_default();
    match ext.as_str() {
        "png" | "jpg" | "jpeg" | "tif" | "tiff" | "webp" | "heic" | "bmp" | "gif" => "image",
        "wav" | "mp3" | "m4a" | "aac" | "flac" | "aif" | "aiff" | "ogg" | "opus" | "caf" => "audio",
        _ if kind == ClipKind::Audio => "audio",
        _ => "video",
    }
}

/// What an import will do.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct ImportSummary {
    pub tracks: usize,
    pub clips: usize,
    pub media_added: usize,
    /// Clips whose media could not be found (added as pending placeholders).
    pub missing: Vec<String>,
    /// What the file could not restore, in plain words.
    pub not_restored: Vec<String>,
}

/// Media record fields that point into the source project's bundle (thumbnails, waveforms): left out on import, the
/// new project makes its own.
const BUNDLE_LOCAL_MEDIA: &[&str] = &["thumbnailIds", "waveformId", "albumArtId"];

/// A track the import adds.
struct NewTrack {
    id: String,
    track: Map<String, Value>,
}

/// Turns an imported timeline into one batch of ops on `doc`: new tracks (video above the existing ones, audio
/// below), media registered by path (reusing entries with the same path), clips as items. EDL clips without a path
/// are matched by file name against the project's media; unmatched clips become pending placeholders.
///
/// Clips that carry their document item (lossless OTIO) are added as that item with new ids, on tracks rebuilt from
/// their document tracks in the original order; other clips get the item fields their extended properties map to.
pub fn to_ops(doc: &Document, t: &Timeline, now_ms: i64) -> (Vec<Op>, ImportSummary) {
    let mut ops = Vec::new();
    let mut summary = ImportSummary { not_restored: t.notes.clone(), ..Default::default() };
    let us = |f: i64| t.rate.micros(f);
    let mut by_path: BTreeMap<String, String> =
        doc.registry.values().map(|e| (e.native_path.clone(), e.media_id.clone())).collect();
    let by_name: BTreeMap<String, String> =
        doc.project.media.values().filter_map(|m| m.file_name().map(|n| (n.to_lowercase(), m.id.clone()))).collect();
    let tag = format!("{:x}", now_ms & 0xff_ffff);
    let mut taken: BTreeSet<String> = doc.project.tracks.iter().map(|t| t.id.clone()).collect();
    let mut n_media = 0;
    let mut n_item = 0;
    let mut new_id = |base: String| {
        let mut id = base;
        while taken.contains(&id) {
            id.push('x');
        }
        taken.insert(id.clone());
        id
    };

    // Tracks, top first. Lossless tracks (one per document track, however many lanes it was spread on) keep their
    // original order and fields; the others are named after the file's tracks.
    let lossless_of = |tr: &Track| -> Option<Map<String, Value>> {
        tr.ove.as_ref()?.get("track")?.as_object().cloned().filter(|o| o.get("type").and_then(Value::as_str).is_some())
    };
    let mut top: Vec<NewTrack> = Vec::new();
    let mut by_source: BTreeMap<String, String> = BTreeMap::new();
    let mut lossless: Vec<(i64, Map<String, Value>)> = t
        .video
        .iter()
        .chain(&t.audio)
        .filter_map(lossless_of)
        .map(|o| (o.get("order").and_then(Value::as_i64).unwrap_or(0), o))
        .collect();
    lossless.sort_by_key(|(order, _)| *order);
    for (_, o) in lossless {
        let source = o.get("id").and_then(Value::as_str).unwrap_or("").to_string();
        if by_source.contains_key(&source) {
            continue;
        }
        let kind = o.get("type").and_then(Value::as_str).unwrap_or("video").to_string();
        let id = new_id(format!("t_imp_{tag}_{}_{kind}", top.len()));
        by_source.insert(source, id.clone());
        top.push(NewTrack { id, track: o });
    }
    let lossless_count = top.len();
    let mut track_of: Vec<String> = Vec::new(); // per timeline track: video bottom-first, then audio
    let mut plain_video: Vec<(usize, NewTrack)> = Vec::new();
    for (i, tr) in t.video.iter().enumerate() {
        match lossless_of(tr).and_then(|o| by_source.get(o.get("id")?.as_str()?).cloned()) {
            Some(id) => track_of.push(id),
            None => {
                let id = new_id(format!("t_imp_{tag}_{}_video", lossless_count + t.video.len() - 1 - i));
                let name =
                    format!("Imported {}", if tr.name.is_empty() { format!("V{}", i + 1) } else { tr.name.clone() });
                let mut o = Map::new();
                o.insert("name".into(), name.into());
                o.insert("type".into(), "video".into());
                plain_video.push((i, NewTrack { id: id.clone(), track: o }));
                track_of.push(id);
            }
        }
    }
    // Plain video tracks go under the lossless ones, top (highest V) first.
    top.extend(plain_video.into_iter().rev().map(|(_, nt)| nt));
    // Lossless audio tracks go below the existing tracks, like plain ones, in their original order.
    let (mut bottom, top): (Vec<NewTrack>, Vec<NewTrack>) =
        top.into_iter().partition(|nt| nt.track.get("type").and_then(Value::as_str) == Some("audio"));
    for (i, tr) in t.audio.iter().enumerate() {
        match lossless_of(tr).and_then(|o| by_source.get(o.get("id")?.as_str()?).cloned()) {
            Some(id) => track_of.push(id),
            None => {
                let id = new_id(format!("t_imp_{tag}_{}_audio", doc.project.tracks.len() + top.len() + i));
                let name =
                    format!("Imported {}", if tr.name.is_empty() { format!("A{}", i + 1) } else { tr.name.clone() });
                let mut o = Map::new();
                o.insert("name".into(), name.into());
                o.insert("type".into(), "audio".into());
                bottom.push(NewTrack { id: id.clone(), track: o });
                track_of.push(id);
            }
        }
    }
    let first_bottom = doc.project.tracks.len() + top.len();
    for (order, nt) in top.iter().enumerate().chain(bottom.iter().enumerate().map(|(j, nt)| (first_bottom + j, nt))) {
        let mut track = nt.track.clone();
        track.insert("id".into(), nt.id.clone().into());
        track.insert("order".into(), order.into());
        ops.push(Op::AddTrack { track: Value::Object(track) });
    }
    summary.tracks = top.len() + bottom.len();

    let mut media_for = |path: &std::path::Path, c: &Clip, ops: &mut Vec<Op>, summary: &mut ImportSummary| -> String {
        let key = path.display().to_string();
        if let Some(id) = by_path.get(&key) {
            return id.clone();
        }
        n_media += 1;
        let id = format!("m_imp_{tag}_{n_media}");
        let carried = c.ove.as_ref().and_then(|o| o.get("media")).and_then(Value::as_object);
        let mut data = carried.cloned().unwrap_or_default();
        for k in BUNDLE_LOCAL_MEDIA {
            data.remove(*k);
        }
        data.entry("type").or_insert_with(|| media_type(path, c.kind).into());
        data.entry("fileName")
            .or_insert_with(|| path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default().into());
        if let Some(d) = c.media_duration {
            data.entry("duration").or_insert_with(|| micros_to_json(us(d)));
        }
        if let Some(tc) = c.source_tc {
            data.entry("sourceTimecode").or_insert_with(|| tc.to_json());
        }
        if let Some((w, h)) = c.props.media_size {
            data.entry("width").or_insert_with(|| w.into());
            data.entry("height").or_insert_with(|| h.into());
        }
        ops.push(Op::AddMedia {
            media: json!({"id": id, "createdAt": now_ms, "addedAt": now_ms, "data": Value::Object(data)}),
            entry: Some(
                json!({"mediaId": id, "nativePath": key, "ownedByBundle": false, "probeStatus": "awaiting-probe"}),
            ),
        });
        by_path.insert(key, id.clone());
        summary.media_added += 1;
        id
    };

    let tracks = t.video.iter().chain(&t.audio).zip(track_of);
    for (tr, track_id) in tracks {
        for c in &tr.clips {
            n_item += 1;
            let item_id = format!("i_imp_{tag}_{n_item}");
            let carried = c.ove.as_ref().and_then(|o| o.get("item")).and_then(Value::as_object);
            let item = match carried {
                Some(src) => {
                    let mut item = src.clone();
                    item.insert("id".into(), item_id.into());
                    item.insert("trackId".into(), track_id.clone().into());
                    if item.contains_key("mediaItemId") {
                        match &c.path {
                            Some(p) => {
                                let id = media_for(p, c, &mut ops, &mut summary);
                                item.insert("mediaItemId".into(), id.into());
                            }
                            None if item.get("pending").and_then(Value::as_bool) == Some(true) => {}
                            None => {
                                item.remove("mediaItemId");
                                item.insert("pending".into(), true.into());
                                item.insert("pendingDescription".into(), format!("Missing media: {}", c.name).into());
                                summary.missing.push(c.name.clone());
                            }
                        }
                    }
                    item
                }
                None => {
                    let mut item = plain_item(c, t.rate, &by_name, &mut media_for, &mut ops, &mut summary);
                    item.insert("id".into(), item_id.into());
                    item.insert("trackId".into(), track_id.clone().into());
                    item
                }
            };
            ops.push(Op::AddItem { item: Value::Object(item) });
            summary.clips += 1;
        }
    }
    (ops, summary)
}

type MediaFor<'a> = dyn FnMut(&std::path::Path, &Clip, &mut Vec<Op>, &mut ImportSummary) -> String + 'a;

/// The document item for a clip read from a file's own fields.
fn plain_item(
    c: &Clip,
    rate: Rate,
    by_name: &BTreeMap<String, String>,
    media_for: &mut MediaFor,
    ops: &mut Vec<Op>,
    summary: &mut ImportSummary,
) -> Map<String, Value> {
    let us = |f: i64| rate.micros(f);
    let mut item = Map::new();
    item.insert("startTime".into(), micros_to_json(us(c.start)));
    item.insert("endTime".into(), micros_to_json(us(c.end)));
    item.insert("name".into(), c.name.clone().into());
    let kind = match c.kind {
        ClipKind::Title => {
            item.insert("type".into(), "text".into());
            item.insert("textContent".into(), c.text.clone().unwrap_or_default().into());
            "text"
        }
        _ => {
            let media_id = match &c.path {
                Some(p) => Some(media_for(p, c, ops, summary)),
                None => by_name.get(&c.name.to_lowercase()).cloned(),
            };
            let kind = match (&c.path, c.kind) {
                (Some(p), k) => media_type(p, k),
                (None, ClipKind::Audio) => "audio",
                _ => "video",
            };
            item.insert("type".into(), kind.into());
            match media_id {
                Some(id) => {
                    item.insert("mediaItemId".into(), id.into());
                }
                None => {
                    item.insert("pending".into(), true.into());
                    item.insert("pendingDescription".into(), format!("Missing media: {}", c.name).into());
                    summary.missing.push(c.name.clone());
                }
            }
            if c.source_in > 0 {
                item.insert("trimStart".into(), micros_to_json(us(c.source_in)));
            }
            if (c.speed - 1.0).abs() > 1e-6 && kind != "image" {
                item.insert("playbackSpeed".into(), json!((c.speed * 1000.0).round() / 1000.0));
            }
            kind
        }
    };
    let visual = kind != "audio";
    let sound = matches!(kind, "audio" | "video");
    item.extend(c.props.to_fields(rate, visual, sound));
    if !c.enabled {
        item.insert("hidden".into(), true.into());
    }
    item
}
