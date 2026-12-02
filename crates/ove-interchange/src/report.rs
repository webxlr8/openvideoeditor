//! What an export leaves behind, so the person can see it before writing the file (design D6): items a format can't
//! hold (`omitted`) and properties of the written clips that the chosen format, target and version do not carry
//! (`lost`, with how many items use each and example names; `not_carried` lists the same properties by name).

use serde_json::{Value, json};

use ove_core::model::{Document, Item};

use crate::model::{ClipKind, Timeline};
use crate::{ExportOptions, Format};

/// How many item names a report entry shows.
pub const EXAMPLES: usize = 3;

/// Items of one kind left out of the file, and why.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Omitted {
    /// What was left out, in plain words ("captions", "titles", "video clips above V1").
    pub kind: String,
    pub count: usize,
    pub reason: String,
}

/// A property the file does not carry: how many written items use it, and the first few of their names.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Lost {
    pub property: String,
    pub count: usize,
    pub items: Vec<String>,
}

/// The fidelity report of one export.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ExportReport {
    pub omitted: Vec<Omitted>,
    /// Properties the file does not carry, in plain words ("effects", "crop"), in first-seen order.
    pub not_carried: Vec<String>,
    /// The same properties with item counts and example names (track states have no items).
    pub lost: Vec<Lost>,
}

impl ExportReport {
    /// Nothing is lost.
    pub fn is_empty(&self) -> bool {
        self.omitted.is_empty() && self.not_carried.is_empty()
    }

    /// Adds `count` items of `kind` (merged with an entry of the same kind and reason).
    pub fn omit(&mut self, kind: &str, count: usize, reason: &str) {
        if count == 0 {
            return;
        }
        match self.omitted.iter_mut().find(|o| o.kind == kind && o.reason == reason) {
            Some(o) => o.count += count,
            None => self.omitted.push(Omitted { kind: kind.into(), count, reason: reason.into() }),
        }
    }

    /// A property the file does not carry, with no item to name (a track state, a timeline setting).
    pub fn not_carried(&mut self, property: &str) {
        if !self.not_carried.iter().any(|p| p == property) {
            self.not_carried.push(property.into());
        }
    }

    /// An item whose `property` the file does not carry.
    pub fn lose(&mut self, property: &str, item: &str) {
        self.not_carried(property);
        match self.lost.iter_mut().find(|l| l.property == property) {
            Some(l) => {
                l.count += 1;
                if l.items.len() < EXAMPLES && !l.items.iter().any(|i| i == item) {
                    l.items.push(item.into());
                }
            }
            None => self.lost.push(Lost { property: property.into(), count: 1, items: vec![item.into()] }),
        }
    }

    /// `{"omitted": [{"kind", "count", "reason"}], "notCarried": [...], "lost": [{"property", "count", "items"}]}`.
    pub fn to_json(&self) -> Value {
        json!({
            "omitted": self.omitted.iter().map(|o| json!({"kind": o.kind, "count": o.count, "reason": o.reason})).collect::<Vec<_>>(),
            "notCarried": self.not_carried,
            "lost": self.lost.iter().map(|l| json!({"property": l.property, "count": l.count, "items": l.items})).collect::<Vec<_>>(),
        })
    }

    /// One line per entry, for the command line; "nothing will be lost" when the report is empty.
    pub fn lines(&self) -> Vec<String> {
        if self.is_empty() {
            return vec!["nothing will be lost".into()];
        }
        let mut out: Vec<String> =
            self.omitted.iter().map(|o| format!("left out: {} ({}): {}", o.kind, o.count, o.reason)).collect();
        for p in &self.not_carried {
            match self.lost.iter().find(|l| &l.property == p) {
                Some(l) => {
                    let more = if l.count > l.items.len() { ", …" } else { "" };
                    let noun = if l.count == 1 { "item" } else { "items" };
                    out.push(format!("not carried: {p}: {} {noun} ({}{more})", l.count, l.items.join(", ")));
                }
                None => out.push(format!("not carried: {p}")),
            }
        }
        out
    }
}

/// Items `from_document` does not write, by item type: (what to call them, why).
pub(crate) fn unsupported_kind(kind: &str) -> (&'static str, &'static str) {
    match kind {
        "caption" => ("captions", "timeline files have no caption track; captions stay in the project"),
        "code" => ("motion graphics", "they are drawn by OpenVideoEditor and have no equivalent in other editors"),
        "shader" => ("shader layers", "they are drawn by OpenVideoEditor and have no equivalent in other editors"),
        "adjustment" => ("adjustment layers", "adjustment layers are not written to timeline files yet"),
        _ => ("other items", "this item type has no equivalent in timeline files"),
    }
}

pub(crate) const PENDING: (&str, &str) = ("placeholders", "they have no media yet");
pub(crate) const HIDDEN: (&str, &str) =
    ("hidden items", "an EDL has no disabled clips, so hidden items are not written");
pub(crate) const TOO_SHORT: (&str, &str) = ("clips shorter than one frame", "they vanish at this frame rate");

/// Which formats carry a property.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Carried {
    /// No format here.
    Never,
    /// FCPXML and FCP7 XML.
    Rich,
    /// FCPXML only.
    Fcpxml,
}

impl Carried {
    fn by(self, opts: &ExportOptions) -> bool {
        matches!(
            (self, opts.format),
            (_, Format::Otio) | (Carried::Rich, Format::Fcpxml | Format::Xml) | (Carried::Fcpxml, Format::Fcpxml)
        )
    }
}

/// Properties of written items: (document field, plain name, which formats carry it, is it set?).
type Check = fn(&Value) -> bool;
const PROPERTIES: &[(&str, &str, Carried, Check)] = &[
    ("effects", "effects", Carried::Never, non_empty_array),
    ("transform", "position, scale and rotation", Carried::Rich, moved),
    ("transform", "horizontal flip", Carried::Fcpxml, |v| v.get("flipX").and_then(Value::as_bool) == Some(true)),
    ("crop", "crop", Carried::Rich, |v| {
        v.as_object().is_some_and(|o| o.values().any(|x| x.as_f64().is_some_and(|x| x != 0.0)))
    }),
    ("opacity", "opacity", Carried::Rich, |v| v.as_f64().is_some_and(|o| (o - 1.0).abs() > 1e-6)),
    ("transitionIn", "transitions", Carried::Never, non_empty_object),
    ("transitionOut", "transitions", Carried::Never, non_empty_object),
    ("volume", "volume", Carried::Rich, |v| v.as_f64().is_some_and(|x| (x - 100.0).abs() > 1e-6)),
    ("audioFadeIn", "audio fades", Carried::Rich, non_empty_object),
    ("audioFadeOut", "audio fades", Carried::Rich, non_empty_object),
    ("colorGrading", "colour grading", Carried::Never, non_empty_object),
    ("colorGrade", "colour grading", Carried::Never, non_empty_object),
    ("blendMode", "blend modes", Carried::Never, |v| v.as_str().is_some_and(|s| s != "normal")),
    ("borderRadius", "rounded corners", Carried::Never, positive),
    ("gaussianBlur", "blur", Carried::Never, positive),
    ("playbackDirection", "reverse playback", Carried::Never, |v| v.as_str().is_some_and(|s| s != "forward")),
    ("layout", "layout slots", Carried::Never, non_empty_object),
    ("textAnimation", "text animation", Carried::Never, |v| {
        v.get("preset").and_then(Value::as_str).is_some_and(|p| p != "none") || v.get("out").is_some()
    }),
];

/// Keyframed properties the formats carry; others (blur, corners, effect parameters) are not.
const KEYED: &[&str] = &["x", "y", "scale", "rotation", "opacity", "volume"];

/// Title look: none of the formats keeps the font, size or colours (titles are written in a default style).
const TITLE_STYLE: &[&str] = &[
    "fontFamily",
    "fontSize",
    "fontWeight",
    "fontStyle",
    "color",
    "textAlign",
    "lineHeight",
    "letterSpacing",
    "strokeColor",
    "strokeWidth",
    "shadowColor",
    "backgroundColor",
];

fn non_empty_array(v: &Value) -> bool {
    v.as_array().is_some_and(|a| !a.is_empty())
}

fn non_empty_object(v: &Value) -> bool {
    v.as_object().is_some_and(|o| !o.is_empty())
}

fn positive(v: &Value) -> bool {
    v.as_f64().is_some_and(|x| x > 0.0)
}

fn moved(v: &Value) -> bool {
    let n = |k: &str, d: f64| v.get(k).and_then(Value::as_f64).is_some_and(|x| (x - d).abs() > 1e-9);
    n("x", 0.0) || n("y", 0.0) || n("scale", 1.0) || n("rotation", 0.0)
}

/// Records the properties a written item uses that the export does not carry.
fn note_item(report: &mut ExportReport, doc: &Document, it: &Item, name: &str, opts: &ExportOptions) {
    for (field, property, carried, set) in PROPERTIES {
        if !carried.by(opts) && it.fields.get(*field).is_some_and(set) {
            report.lose(property, name);
        }
    }
    // Muted video clips are written as picture-only use; a muted sound has no equivalent.
    if it.kind == "audio"
        && it.fields.get("muted").and_then(Value::as_bool) == Some(true)
        && opts.format != Format::Otio
    {
        report.lose("muted clips", name);
    }
    if it.kind == "video" && it.fields.get("muted").and_then(Value::as_bool) == Some(true) && !Carried::Rich.by(opts) {
        report.lose("muted clips", name);
    }
    let tracks = it.fields.get("keyframeTracks").and_then(Value::as_array).cloned().unwrap_or_default();
    for t in &tracks {
        let property = t.get("property").and_then(Value::as_str).unwrap_or("");
        let keyed = t.get("keyframes").and_then(Value::as_array).is_some_and(|k| !k.is_empty());
        if !keyed {
            continue;
        }
        if !KEYED.contains(&property) || !Carried::Rich.by(opts) {
            let what = if KEYED.contains(&property) { "keyframes" } else { "keyframes of blur, corners and effects" };
            report.lose(what, name);
        } else if opts.format == Format::Xml && t.get("easing").and_then(Value::as_str).is_some_and(|e| e != "linear") {
            report.lose("keyframe easing", name);
        }
    }
    if it.kind == "text" && TITLE_STYLE.iter().any(|k| it.fields.contains_key(*k)) && opts.format != Format::Otio {
        report.lose("title styling (font, size, colours)", name);
    }
    // Footage fills a non-16:9 frame with a centred crop unless it was placed by hand. FCPXML and FCP7 XML write that
    // placement when the footage's size is known; other formats, or footage of unknown size, are fitted instead.
    let visual = matches!(it.kind.as_str(), "video" | "image");
    let auto_reframe = it.fields.get("autoReframe").and_then(Value::as_bool).unwrap_or(true);
    if visual && auto_reframe && !it.fields.contains_key("transform") && doc.project.aspect_ratio != "16:9" {
        let sized = it
            .media_id()
            .and_then(|m| doc.project.media.get(m))
            .and_then(|m| m.data())
            .is_some_and(|d| d.get("width").is_some() && d.get("height").is_some());
        if !(sized && Carried::Rich.by(opts)) {
            report.lose("fill-the-frame crop", name);
        }
    }
}

/// Track states the formats don't write: hidden and muted tracks are written as normal tracks.
pub(crate) fn note_track(report: &mut ExportReport, t: &ove_core::model::Track, has_items: bool) {
    if !has_items {
        return;
    }
    if t.fields.get("visible").and_then(Value::as_bool) == Some(false) {
        report.not_carried("hidden tracks (written as visible)");
    }
    if t.fields.get("muted").and_then(Value::as_bool) == Some(true) {
        report.not_carried("muted tracks (written as audible)");
    }
}

/// What the chosen format, target and version drop from the neutral timeline built from `doc`.
pub(crate) fn note_format(report: &mut ExportReport, doc: &Document, t: &Timeline, opts: &ExportOptions) {
    let titles = |tracks: &[crate::model::Track]| {
        tracks.iter().flat_map(|tr| &tr.clips).filter(|c| c.kind == ClipKind::Title).count()
    };
    let unlinked = |tracks: &[crate::model::Track]| {
        tracks.iter().flat_map(|tr| &tr.clips).filter(|c| c.kind != ClipKind::Title && c.path.is_none()).count()
    };
    let unlinked_reason = "their media file is not linked in the project";
    // Properties of the clips that are written.
    let written: Vec<&crate::model::Clip> = match opts.format {
        Format::Otio => vec![],
        Format::Edl => t
            .video
            .first()
            .into_iter()
            .chain(t.audio.first())
            .flat_map(|tr| &tr.clips)
            .filter(|c| c.enabled && c.path.is_some() && c.kind != ClipKind::Title)
            .collect(),
        _ => t.video.iter().chain(&t.audio).flat_map(|tr| &tr.clips).collect(),
    };
    for c in written {
        if let Some(it) = c.id.as_deref().and_then(|id| doc.item(id)) {
            note_item(report, doc, it, &c.name, opts);
        }
    }
    match opts.format {
        Format::Edl => {
            let upper = t.video.iter().skip(1);
            report.omit(
                "video clips above the main track",
                upper.flat_map(|tr| &tr.clips).filter(|c| c.kind != ClipKind::Title && c.path.is_some()).count(),
                "an EDL has one video track (V1)",
            );
            report.omit("titles", titles(&t.video), "an EDL has no titles");
            report.omit(
                "audio clips after the first audio track",
                t.audio.iter().skip(1).flat_map(|tr| &tr.clips).filter(|c| c.path.is_some()).count(),
                "an EDL holds the main video's sound and one audio track (A1)",
            );
            let v1_unlinked = t.video.first().map_or(0, |tr| unlinked(std::slice::from_ref(tr)));
            let a1_unlinked = t.audio.first().map_or(0, |tr| unlinked(std::slice::from_ref(tr)));
            report.omit("clips", v1_unlinked + a1_unlinked, unlinked_reason);
            let disabled = |tr: Option<&crate::model::Track>| {
                tr.map_or(0, |tr| tr.clips.iter().filter(|c| !c.enabled && c.kind != ClipKind::Title).count())
            };
            report.omit(HIDDEN.0, disabled(t.video.first()) + disabled(t.audio.first()), HIDDEN.1);
            if t.rate.ntsc() {
                report.not_carried("drop-frame timecode (the EDL is written non-drop frame)");
            }
        }
        Format::Fcpxml => {
            report.omit("clips", unlinked(&t.video) + unlinked(&t.audio), unlinked_reason);
        }
        // Audio clips without a file are still written (as offline clips); video ones are not.
        Format::Xml => report.omit("clips", unlinked(&t.video), unlinked_reason),
        Format::Otio => {
            report.omit(
                "titles",
                titles(&t.video),
                "OpenTimelineIO has no titles: they are written as empty clips, their text kept only for OpenVideoEditor",
            );
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn entries_merge_and_serialise() {
        let mut r = ExportReport::default();
        assert!(r.is_empty());
        assert_eq!(r.lines(), vec!["nothing will be lost"]);
        r.omit("captions", 2, "no caption track");
        r.omit("captions", 1, "no caption track");
        r.omit("titles", 0, "ignored: nothing left out");
        for name in ["A", "B", "C", "D", "A"] {
            r.lose("effects", name);
        }
        r.not_carried("crop");
        assert!(!r.is_empty());
        assert_eq!(r.omitted, vec![Omitted { kind: "captions".into(), count: 3, reason: "no caption track".into() }]);
        assert_eq!(r.not_carried, vec!["effects".to_string(), "crop".to_string()]);
        assert_eq!(
            r.lost,
            vec![Lost { property: "effects".into(), count: 5, items: vec!["A".into(), "B".into(), "C".into()] }]
        );
        assert_eq!(
            r.to_json(),
            json!({"omitted": [{"kind": "captions", "count": 3, "reason": "no caption track"}], "notCarried": ["effects", "crop"],
                   "lost": [{"property": "effects", "count": 5, "items": ["A", "B", "C"]}]})
        );
        assert_eq!(
            r.lines(),
            vec![
                "left out: captions (3): no caption track",
                "not carried: effects: 5 items (A, B, C, …)",
                "not carried: crop"
            ]
        );
    }

    #[test]
    fn defaults_are_not_reported() {
        let set = |name: &str, v: Value| PROPERTIES.iter().find(|p| p.1 == name).map(|p| (p.3)(&v)).unwrap();
        assert!(!set("opacity", json!(1.0)));
        assert!(set("opacity", json!(0.5)));
        assert!(!set("volume", json!(100)));
        assert!(!set("effects", json!([])));
        assert!(!set("blend modes", json!("normal")));
        assert!(!set("reverse playback", json!("forward")));
        assert!(set("reverse playback", json!("reverse")));
        assert!(!set("text animation", json!({"preset": "none"})));
        assert!(set("text animation", json!({"preset": "rise"})));
        assert!(!set("position, scale and rotation", json!({"scale": 1, "flipX": true})));
        assert!(set("horizontal flip", json!({"scale": 1, "flipX": true})));
        assert!(!set("crop", json!({"top": 0})));
    }
}
