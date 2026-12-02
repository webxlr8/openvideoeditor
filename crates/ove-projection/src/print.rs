//! The printer (design D2): deterministic `timeline.tsx` text from a document.

use std::collections::{BTreeMap, BTreeSet};

use serde_json::Value;

use ove_core::model::{Document, Item, Marker, MediaItem};
use ove_core::schema;

use crate::format::{attr_value, micros};
use crate::normal;

/// Projection format marker, written in the header.
pub const FORMAT_LINE: &str = "ove timeline projection, format 1";
/// Maximum line width before attributes wrap one per line.
pub const MAX_WIDTH: usize = 120;

/// Projection tag for an item type.
pub fn tag_for(kind: &str) -> &str {
    if kind == "video" { "clip" } else { kind }
}

/// Item type for a projection tag.
pub fn kind_for(tag: &str) -> Option<&'static str> {
    match tag {
        "clip" => Some("video"),
        t => schema::ITEM_TYPES.iter().find(|k| **k == t && t != "video").copied(),
    }
}

/// Item attribute name for a document field.
pub fn attr_for(field: &str) -> &str {
    match field {
        "startTime" => "start",
        "endTime" => "end",
        "trimStart" => "in",
        "trimEnd" => "out",
        "mediaItemId" => "src",
        f => f,
    }
}

/// Document field for an item attribute name.
pub fn field_for(attr: &str) -> &str {
    match attr {
        "start" => "startTime",
        "end" => "endTime",
        "in" => "trimStart",
        "out" => "trimEnd",
        "src" => "mediaItemId",
        a => a,
    }
}

/// Media names shown in the header and used by `src`: the file stem, de-duplicated with `-2`, `-3`, … in id order.
pub fn media_names(doc: &Document) -> BTreeMap<String, String> {
    let mut taken = BTreeSet::new();
    let mut out = BTreeMap::new();
    for (id, m) in &doc.project.media {
        let base = stem(m).unwrap_or_else(|| id.clone());
        let mut name = base.clone();
        let mut n = 2;
        while taken.contains(&name) || (doc.project.media.contains_key(&name) && &name != id) {
            name = format!("{base}-{n}");
            n += 1;
        }
        taken.insert(name.clone());
        out.insert(id.clone(), name);
    }
    out
}

fn stem(m: &MediaItem) -> Option<String> {
    // A display name given by a rename (add-semantic-media-search) wins over the file name.
    if let Some(n) = m.fields.get("name").and_then(Value::as_str).map(str::trim).filter(|n| !n.is_empty()) {
        return Some(n.to_string());
    }
    let f = m.file_name()?;
    let s = std::path::Path::new(f).file_stem()?.to_string_lossy().into_owned();
    if s.is_empty() { None } else { Some(s) }
}

/// Extra context the printer shows in the header.
#[derive(Debug, Default, Clone)]
pub struct PrintContext {
    /// Diagnostics lines (warnings from the last apply, verify findings).
    pub diagnostics: Vec<String>,
    /// Media ids whose files are offline.
    pub offline: BTreeSet<String>,
}

fn media_row(m: &MediaItem, doc: &Document, ctx: &PrintContext, name: &str) -> Vec<String> {
    let d = m.data();
    let get = |k: &str| d.and_then(|d| d.get(k));
    let kind = get("type").and_then(Value::as_str).unwrap_or("-").to_string();
    let duration = get("duration")
        .and_then(ove_core::time::json_to_micros)
        .map(|us| format!("{}s", micros(us)))
        .unwrap_or_else(|| "-".into());
    let res = match (get("width").and_then(Value::as_u64), get("height").and_then(Value::as_u64)) {
        (Some(w), Some(h)) => format!("{w}x{h}"),
        _ => "-".into(),
    };
    let status = if ctx.offline.contains(&m.id) {
        "offline".to_string()
    } else {
        doc.registry.get(&m.id).map(|e| e.probe_status().to_string()).unwrap_or_else(|| "-".into())
    };
    vec![name.to_string(), m.id.clone(), kind, duration, res, status]
}

/// The projection file of a timeline, relative to the bundle: `timeline.tsx` for the main timeline and
/// `timelines/<id>.tsx` for the others (add-timelines-nesting-and-multicam D2).
pub fn file_for(timeline: &str) -> String {
    if timeline == schema::MAIN_TIMELINE { "timeline.tsx".into() } else { format!("timelines/{timeline}.tsx") }
}

/// The timeline a projection file path names (`timeline.tsx`, `timelines/<id>.tsx`), if any.
pub fn timeline_for_file(path: &std::path::Path) -> Option<String> {
    let name = path.file_name()?.to_str()?;
    if name == "timeline.tsx" {
        return Some(schema::MAIN_TIMELINE.into());
    }
    let parent = path.parent()?.file_name()?.to_str()?;
    (parent == "timelines").then(|| name.strip_suffix(".tsx").map(str::to_string)).flatten()
}

/// Header lines naming the printed timeline and the project's timelines; none for a project with one timeline.
fn timeline_lines(full: &Document, id: &str) -> Vec<String> {
    if full.has_one_timeline() && id == schema::MAIN_TIMELINE {
        return Vec::new();
    }
    let label = |t: &ove_core::model::Timeline| {
        let kind = if t.kind == "edit" { String::new() } else { format!(" ({})", t.kind) };
        format!("{} \"{}\"{kind}", t.id, full.timeline_name(&t.id))
    };
    let this = full.timeline(id).map(label).unwrap_or_else(|| id.to_string());
    let all: Vec<String> = full.timelines_in_order().into_iter().map(label).collect();
    vec![format!("timeline: {this} · file: {}", file_for(id)), format!("timelines: {}", all.join(", "))]
}

fn header(doc: &Document, ctx: &PrintContext, names: &BTreeMap<String, String>, timelines: &[String]) -> String {
    let mut h = String::new();
    let mut line = |s: &str| {
        if s.is_empty() {
            h.push_str(" *\n");
        } else {
            h.push_str(" * ");
            h.push_str(s);
            h.push('\n');
        }
    };
    line(FORMAT_LINE);
    line("Edit the elements below and apply with `ove source apply`. This header is informational:");
    line("edits to it are ignored, except `rev`, which names the revision this file was printed from.");
    line("");
    for t in timelines {
        line(t);
    }
    line(&format!("aspect: {}", doc.project.aspect_ratio));
    line(&format!("duration: {}s", micros(doc.duration())));
    line(&format!("tracks: {} · items: {}", doc.project.tracks.len(), doc.project.items.len()));
    line("");
    if doc.project.media.is_empty() {
        line("media: (none)");
    } else {
        line("media:");
        // Media panel folders (add-semantic-media-search) get a column when any media is in one.
        let folders = doc.project.media.values().any(|m| m.fields.get("folder").and_then(Value::as_str).is_some());
        let mut head: Vec<String> =
            ["name", "id", "type", "duration", "resolution", "status"].map(String::from).to_vec();
        if folders {
            head.push("folder".into());
        }
        let mut rows = vec![head];
        for (id, m) in &doc.project.media {
            let mut r = media_row(m, doc, ctx, &names[id]);
            if folders {
                r.push(m.fields.get("folder").and_then(Value::as_str).unwrap_or("-").to_string());
            }
            rows.push(r);
        }
        let columns = rows[0].len();
        let widths: Vec<usize> =
            (0..columns).map(|c| rows.iter().map(|r| r[c].chars().count()).max().unwrap_or(0)).collect();
        for r in rows {
            let cells: Vec<String> = r.iter().enumerate().map(|(c, v)| format!("{v:<w$}", w = widths[c])).collect();
            line(&format!("  {}", cells.join("  ").trim_end()));
        }
    }
    let cast: Vec<String> = doc
        .project
        .extra
        .get("cast")
        .and_then(Value::as_array)
        .map(|a| {
            a.iter()
                .map(|c| {
                    let name = c.get("name").and_then(Value::as_str).unwrap_or("?");
                    match c.get("role").and_then(Value::as_str) {
                        Some(r) => format!("{name} ({r})"),
                        None => name.to_string(),
                    }
                })
                .collect()
        })
        .unwrap_or_default();
    line(&format!("cast: {}", if cast.is_empty() { "(none)".into() } else { cast.join(", ") }));
    // Project speakers (add-speakers-and-caption-tools): names and colours here are applied.
    if let Some(s) = crate::speakers::header_line(doc) {
        line(&s);
    }
    if ctx.diagnostics.is_empty() {
        line("diagnostics: (none)");
    } else {
        line("diagnostics:");
        for d in &ctx.diagnostics {
            line(&format!("  {}", d.replace("*/", "* /")));
        }
    }
    let pending = doc.project.items.values().filter(|i| i.is_pending()).count();
    line(&format!("pending: {pending}"));
    line(&format!("rev: {}", doc.project.rev));
    format!("/*\n{h} */\n")
}

/// Attributes of an item in print order: id, name, timing, src, content, look, sound, then unknown sorted by key.
pub fn item_attrs(item: &Item, names: &BTreeMap<String, String>) -> Vec<(String, String)> {
    let n = normal::item(item);
    let mut attrs: Vec<(String, String)> = vec![("id".into(), attr_value(&Value::String(n.id.clone())))];
    let mut push = |k: &str, v: &Value| attrs.push((attr_for(k).to_string(), attr_value(v)));
    let known = schema::item_fields(&n.kind);
    let mut emitted = BTreeSet::new();
    for f in known {
        if f.name == "trimStart" {
            // Timing goes after identity (`name`): start, end, then in/out.
            push("startTime", &Value::String(String::new()));
            push("endTime", &Value::String(String::new()));
        }
        if let Some(v) = n.fields.get(f.name) {
            if f.name == "mediaItemId" {
                let id = v.as_str().unwrap_or_default();
                let shown = names.get(id).cloned().unwrap_or_else(|| id.to_string());
                push("mediaItemId", &Value::String(shown));
            } else {
                push(f.name, v);
            }
            emitted.insert(f.name);
        }
    }
    // Fill in the timing placeholders.
    for (k, v) in attrs.iter_mut() {
        if k == "start" {
            *v = format!("{{{}}}", micros(n.start));
        } else if k == "end" {
            *v = format!("{{{}}}", micros(n.end));
        }
    }
    let unknown: Vec<(&String, &Value)> = n.fields.iter().filter(|(k, _)| !emitted.contains(k.as_str())).collect();
    push_unknown(&mut attrs, unknown, ITEM_RESERVED);
    attrs
}

/// Attribute holding unknown fields whose names cannot be attributes.
pub const EXTRA_ATTR: &str = "extraFields";
/// Attribute names with a meaning in projections; unknown fields with these names go to `extraFields`.
pub const ITEM_RESERVED: &[&str] = &[
    "id",
    "start",
    "end",
    "in",
    "out",
    "src",
    "trackId",
    "type",
    "startTime",
    "endTime",
    "trimStart",
    "trimEnd",
    "mediaItemId",
    EXTRA_ATTR,
];
pub const TRACK_RESERVED: &[&str] = &["id", "name", "kind", "order", "type", EXTRA_ATTR];
/// Marker attributes with a meaning in projections.
pub const MARKER_RESERVED: &[&str] = &["id", "at", "dur", "status", EXTRA_ATTR];
/// Notes longer than this print as a braced string, so they sit on their own line.
pub const LONG_NOTE: usize = 200;

/// Attributes of a marker in print order: id, at, dur (when not 0), name, color, status (when not open), assignee,
/// note, then unknown fields sorted by key.
pub fn marker_attrs(m: &Marker) -> Vec<(String, String)> {
    let mut attrs = vec![("id".to_string(), attr_value(&Value::String(m.id.clone())))];
    attrs.push(("at".into(), format!("{{{}}}", micros(m.at))));
    if m.dur != 0 {
        attrs.push(("dur".into(), format!("{{{}}}", micros(m.dur))));
    }
    for f in schema::MARKER_FIELDS.iter().skip(3) {
        let v = if f.name == "status" {
            Some(Value::String(m.status.clone()))
        } else {
            m.fields.get(f.name).map(normal::canon)
        };
        let Some(v) = v else { continue };
        if schema::is_default(f, &v) {
            continue;
        }
        let text = match &v {
            Value::String(s) if f.name == "note" && s.chars().count() > LONG_NOTE => {
                format!("{{{}}}", crate::format::literal(&v))
            }
            _ => attr_value(&v),
        };
        attrs.push((f.name.to_string(), text));
    }
    let unknown: Vec<(&String, &Value)> = m.fields.iter().filter(|(k, _)| schema::marker_field(k).is_none()).collect();
    push_unknown(&mut attrs, unknown, MARKER_RESERVED);
    attrs
}

/// True when a field name can be written as a JSX attribute.
pub fn is_attr_name(k: &str) -> bool {
    let mut c = k.chars();
    matches!(c.next(), Some(ch) if ch.is_ascii_alphabetic() || ch == '_' || ch == '$')
        && c.all(|ch| ch.is_ascii_alphanumeric() || ch == '_' || ch == '$' || ch == '-')
}

/// Unknown fields sorted by key; names that cannot be attributes are grouped in `extraFields={{…}}`.
fn push_unknown(attrs: &mut Vec<(String, String)>, mut unknown: Vec<(&String, &Value)>, reserved: &[&str]) {
    unknown.sort_by(|a, b| a.0.cmp(b.0));
    let mut extra = serde_json::Map::new();
    for (k, v) in unknown {
        if is_attr_name(k) && !reserved.contains(&k.as_str()) {
            attrs.push((k.clone(), attr_value(v)));
        } else {
            extra.insert(k.clone(), v.clone());
        }
    }
    if !extra.is_empty() {
        attrs.push((EXTRA_ATTR.to_string(), attr_value(&Value::Object(extra))));
    }
}

fn element(out: &mut String, indent: &str, tag: &str, attrs: &[(String, String)], self_close: bool) {
    let close = if self_close { " />" } else { ">" };
    let one = format!("{indent}<{tag}{}{close}", attrs.iter().map(|(k, v)| format!(" {k}={v}")).collect::<String>());
    if one.chars().count() <= MAX_WIDTH || attrs.is_empty() {
        out.push_str(&one);
        out.push('\n');
    } else {
        out.push_str(&format!("{indent}<{tag}\n"));
        for (k, v) in attrs {
            out.push_str(&format!("{indent}  {k}={v}\n"));
        }
        out.push_str(&format!("{indent}{}\n", close.trim_start()));
    }
}

/// Prints the projection of a document's main timeline (`timeline.tsx`).
pub fn print(doc: &Document, ctx: &PrintContext) -> String {
    print_timeline(doc, schema::MAIN_TIMELINE, ctx)
}

/// Prints the projection of one timeline of a document (see [`file_for`]). The header `rev` is the project's.
pub fn print_timeline(full: &Document, id: &str, ctx: &PrintContext) -> String {
    let view = if id == schema::MAIN_TIMELINE && full.has_one_timeline() {
        std::borrow::Cow::Borrowed(full)
    } else {
        std::borrow::Cow::Owned(full.timeline_view(id))
    };
    let doc: &Document = &view;
    let names = media_names(doc);
    let mut out = header(doc, ctx, &names, &timeline_lines(full, id));
    out.push_str("export default (\n");
    let mut timeline_attrs = Vec::new();
    if id != schema::MAIN_TIMELINE {
        timeline_attrs.push(("id".to_string(), attr_value(&Value::String(id.to_string()))));
        timeline_attrs.push(("name".to_string(), attr_value(&Value::String(full.timeline_name(id)))));
    }
    timeline_attrs.push(("aspect".to_string(), attr_value(&Value::String(doc.project.aspect_ratio.clone()))));
    if let Some(fps) = doc.project.extra.get("fps").map(normal::canon)
        && schema::project_field("fps").is_some_and(|f| !schema::is_default(f, &fps))
    {
        timeline_attrs.push(("fps".into(), attr_value(&fps)));
    }
    if let Some(t) = full.timeline(id).filter(|t| t.kind != "edit") {
        timeline_attrs.push(("kind".into(), attr_value(&Value::String(t.kind.clone()))));
    }
    element(&mut out, "  ", "timeline", &timeline_attrs, false);
    for m in doc.markers_in_order() {
        element(&mut out, "    ", "marker", &marker_attrs(m), true);
    }
    for t in &doc.project.tracks {
        let t = normal::track(t);
        let mut attrs = vec![
            ("id".to_string(), attr_value(&Value::String(t.id.clone()))),
            ("name".to_string(), attr_value(&Value::String(t.name.clone()))),
            ("kind".to_string(), attr_value(&Value::String(t.kind.clone()))),
        ];
        for f in schema::TRACK_FIELDS {
            if let Some(v) = t.fields.get(f.name) {
                attrs.push((f.name.to_string(), attr_value(v)));
            }
        }
        let unknown: Vec<_> = t.fields.iter().filter(|(k, _)| schema::track_field(k).is_none()).collect();
        push_unknown(&mut attrs, unknown, TRACK_RESERVED);
        element(&mut out, "    ", "track", &attrs, false);
        for item in doc.items_on_track(&t.id) {
            element(&mut out, "      ", tag_for(&item.kind), &item_attrs(item, &names), true);
        }
        out.push_str("    </track>\n");
    }
    out.push_str("  </timeline>\n);\n");
    out
}

/// A line range of a printed projection (`source print --from --lines`). Lines are 1-based.
pub fn slice_lines(text: &str, from: usize, count: Option<usize>) -> String {
    text.lines().skip(from.saturating_sub(1)).take(count.unwrap_or(usize::MAX)).map(|l| format!("{l}\n")).collect()
}
