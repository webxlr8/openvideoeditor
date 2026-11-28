//! Document invariants (spec: Document invariants). Every invariant has a stable code.
//!
//! | code | meaning |
//! |---|---|
//! | `track.id.unique` | track ids are unique |
//! | `track.order.contiguous` | track orders are 0..n, unique |
//! | `item.id.unique` | item ids are unique (enforced when adding) |
//! | `item.track.exists` | an item's `trackId` names an existing track |
//! | `item.media.exists` | an item's `mediaItemId` names an existing media item |
//! | `item.time.order` | `startTime < endTime` |
//! | `media.id.unique` | media ids are unique (enforced when adding) |
//! | `registry.media.exists` | a registry entry names an existing media item |
//! | `enum.known` | enum fields hold known values (track/item type, aspect ratio, …) |
//! | `value.type` | a known field has the wrong JSON type |
//! | `value.finite` | a number is finite |
//! | `value.nonNegative` | times, trims, durations and other non-negative values are ≥ 0 |
//! | `value.range` | a number is within its documented range |
//! | `project.format` | the document's format id is this app's |
//! | `subclip.id.unique` | subclip ids are unique within their media item |
//! | `subclip.range` | a subclip's `out` is after its `in` |

use std::collections::{BTreeSet, HashSet};

use crate::model::{Document, FORMAT_ID, Item, Track};
use crate::schema::{self, Issue, Kind, Severity};

fn err(code: &'static str, path: String, message: String) -> Issue {
    Issue { severity: Severity::Error, code, path, message }
}

/// Path prefix used for an item in issues: `items[<id>]`.
pub fn item_path(id: &str) -> String {
    format!("items[{id}]")
}

/// Path prefix used for a track in issues: `tracks[<id>]`.
pub fn track_path(id: &str) -> String {
    format!("tracks[{id}]")
}

/// Checks one item (fields and references). Pushes errors and warnings.
pub fn check_item(doc: &Document, item: &Item, out: &mut Vec<Issue>) {
    let p = item_path(&item.id);
    // add-audio-intelligence: the amount is stored, but playback and export do not use it until the clean-up render
    // and the mixer blend land. Said on every change that sets it, so nobody takes it for working.
    if item.fields.get("denoise").and_then(serde_json::Value::as_f64).is_some_and(|d| d > 0.0) {
        out.push(Issue {
            severity: Severity::Warning,
            code: "denoise.notApplied",
            path: format!("{p}.denoise"),
            message: format!(
                "{p}.denoise is stored but not applied yet: playback and export still use the original sound"
            ),
        });
    }
    if !schema::ITEM_TYPES.contains(&item.kind.as_str()) {
        out.push(err(
            "enum.known",
            format!("{p}.type"),
            format!("{p}.type must be one of {}, got \"{}\"", schema::ITEM_TYPES.join(", "), item.kind),
        ));
    }
    if doc.track(&item.track_id).is_none() {
        out.push(err(
            "item.track.exists",
            format!("{p}.trackId"),
            format!("item {} is on track \"{}\", which does not exist", item.id, item.track_id),
        ));
    }
    if item.start < 0 {
        out.push(err("value.nonNegative", format!("{p}.startTime"), format!("{p}.startTime must not be negative")));
    }
    if item.start >= item.end {
        out.push(err(
            "item.time.order",
            format!("{p}.endTime"),
            format!("item {} must end after it starts (start < end)", item.id),
        ));
    }
    for (k, v) in &item.fields {
        if let Some(field) = schema::item_field(&item.kind, k) {
            schema::validate(&field.kind, v, &format!("{p}.{k}"), out);
        }
    }
    effect_keyframes(item, &p, out);
    if let Some(mid) = item.fields.get("mediaItemId").and_then(|v| v.as_str())
        && !doc.project.media.contains_key(mid)
    {
        out.push(err(
            "item.media.exists",
            format!("{p}.mediaItemId"),
            format!("item {} references media \"{mid}\", which does not exist", item.id),
        ));
    }
}

/// Keyframe tracks on effect parameters (`effects.<entry id>.<parameter>`) must name an effect entry of the item and
/// one of that effect's numeric parameters.
fn effect_keyframes(item: &Item, p: &str, out: &mut Vec<Issue>) {
    let Some(tracks) = item.fields.get("keyframeTracks").and_then(|v| v.as_array()) else { return };
    let effects = item.fields.get("effects").and_then(|v| v.as_array());
    for (i, t) in tracks.iter().enumerate() {
        let Some(prop) = t.get("property").and_then(|v| v.as_str()) else { continue };
        let Some((id, param)) = crate::effect_params::split_property(prop) else { continue };
        let path = format!("{p}.keyframeTracks[{i}].property");
        let entry = effects.and_then(|e| e.iter().find(|e| e.get("id").and_then(|v| v.as_str()) == Some(id)));
        let Some(entry) = entry else {
            out.push(err(
                "keyframe.effect.exists",
                path,
                format!("item {} has no effect with id \"{id}\" to animate (keyframes on {prop})", item.id),
            ));
            continue;
        };
        let kind = entry.get("type").or_else(|| entry.get("template")).and_then(|v| v.as_str()).unwrap_or("");
        match crate::effect_params::params(kind) {
            Some(params) if params.contains(&param) => {}
            Some(params) => out.push(err(
                "keyframe.effect.param",
                path,
                format!(
                    "effect {kind} (\"{id}\") has no numeric parameter \"{param}\" to animate; it has {}",
                    params.join(", ")
                ),
            )),
            None => out.push(err(
                "keyframe.effect.param",
                path,
                format!(
                    "effect \"{id}\" has the unknown type \"{kind}\", so its parameter \"{param}\" cannot be animated"
                ),
            )),
        }
    }
}

/// Checks one track's fields.
pub fn check_track(track: &Track, out: &mut Vec<Issue>) {
    let p = track_path(&track.id);
    if !schema::TRACK_TYPES.contains(&track.kind.as_str()) {
        out.push(err(
            "enum.known",
            format!("{p}.type"),
            format!("{p}.type must be one of {}, got \"{}\"", schema::TRACK_TYPES.join(", "), track.kind),
        ));
    }
    for (k, v) in &track.fields {
        if let Some(field) = schema::track_field(k) {
            schema::validate(&field.kind, v, &format!("{p}.{k}"), out);
        }
    }
}

/// Global checks: format, aspect ratio, track ids and order, registry and media-item fields.
pub fn check_global(doc: &Document, out: &mut Vec<Issue>) {
    if doc.format != FORMAT_ID {
        out.push(err("project.format", "format".into(), format!("format must be \"{FORMAT_ID}\"")));
    }
    if !schema::ASPECT_RATIOS.contains(&doc.project.aspect_ratio.as_str()) {
        out.push(err(
            "enum.known",
            "project.aspectRatio".into(),
            format!(
                "aspectRatio must be one of {}, got \"{}\"",
                schema::ASPECT_RATIOS.join(", "),
                doc.project.aspect_ratio
            ),
        ));
    }
    for (k, v) in &doc.project.extra {
        if let Some(f) = schema::project_field(k) {
            schema::validate(&f.kind, v, &format!("project.{k}"), out);
        }
    }
    let mut ids = HashSet::new();
    for (i, t) in doc.project.tracks.iter().enumerate() {
        if !ids.insert(t.id.as_str()) {
            out.push(err(
                "track.id.unique",
                format!("{}.id", track_path(&t.id)),
                format!("duplicate track id {}", t.id),
            ));
        }
        if t.order as usize != i {
            out.push(err(
                "track.order.contiguous",
                format!("{}.order", track_path(&t.id)),
                "track order values must be unique and contiguous from 0".into(),
            ));
            break;
        }
    }
    for (id, e) in &doc.registry {
        if !doc.project.media.contains_key(id) {
            out.push(err(
                "registry.media.exists",
                format!("media[{id}]"),
                format!("registry entry {id} has no media item"),
            ));
        }
        for (k, v) in &e.fields {
            if let Some(f) = schema::REGISTRY_FIELDS.iter().find(|f| f.name == k) {
                schema::validate(&f.kind, v, &format!("media[{id}].{k}"), out);
            }
        }
    }
    for (id, m) in &doc.project.media {
        for key in ["createdAt", "addedAt"] {
            if let Some(v) = m.fields.get(key) {
                schema::validate(&Kind::Int { min: None, max: None }, v, &format!("project.media[{id}].{key}"), out);
            }
        }
        // Organisation fields (add-semantic-media-search).
        for key in ["name", "folder", "tags", "subclips"] {
            if let (Some(v), Some(f)) = (m.fields.get(key), schema::MEDIA_ITEM_FIELDS.iter().find(|f| f.name == key)) {
                schema::validate(&f.kind, v, &format!("project.media[{id}].{key}"), out);
            }
        }
        check_subclips(id, m.fields.get("subclips"), out);
    }
}

/// Subclip ids are unique within their media item and each range ends after it starts.
fn check_subclips(media: &str, v: Option<&serde_json::Value>, out: &mut Vec<Issue>) {
    let Some(list) = v.and_then(serde_json::Value::as_array) else { return };
    let mut ids = HashSet::new();
    for (i, s) in list.iter().enumerate() {
        let p = format!("project.media[{media}].subclips[{i}]");
        if let Some(sid) = s.get("id").and_then(serde_json::Value::as_str)
            && !ids.insert(sid)
        {
            out.push(err("subclip.id.unique", format!("{p}.id"), format!("duplicate subclip id {sid}")));
        }
        let t = |k: &str| s.get(k).and_then(crate::time::json_to_micros);
        if let (Some(a), Some(b)) = (t("in"), t("out"))
            && b <= a
        {
            out.push(err("subclip.range", p, "a subclip's out must be after its in".into()));
        }
    }
}

/// Checks the whole document. Returns errors and warnings.
pub fn check_document(doc: &Document) -> Vec<Issue> {
    let mut out = Vec::new();
    check_global(doc, &mut out);
    for t in &doc.project.tracks {
        check_track(t, &mut out);
    }
    for item in doc.project.items.values() {
        check_item(doc, item, &mut out);
    }
    out
}

/// Errors only.
pub fn errors(issues: Vec<Issue>) -> Vec<Issue> {
    issues.into_iter().filter(|i| i.severity == Severity::Error).collect()
}

/// Incremental check after a batch: global checks, touched tracks and items fully, and cheap reference checks for
/// every item when a track or media item was removed (that can invalidate untouched items).
pub fn check_touched(
    doc: &Document,
    tracks: &BTreeSet<String>,
    items: &BTreeSet<String>,
    references_may_break: bool,
) -> Vec<Issue> {
    let mut out = Vec::new();
    check_global(doc, &mut out);
    for t in &doc.project.tracks {
        if tracks.contains(&t.id) {
            check_track(t, &mut out);
        }
    }
    if !references_may_break {
        for id in items {
            if let Some(item) = doc.project.items.get(id) {
                check_item(doc, item, &mut out);
            }
        }
        return out;
    }
    for (id, item) in &doc.project.items {
        if items.contains(id) {
            check_item(doc, item, &mut out);
        } else {
            if doc.track(&item.track_id).is_none() {
                out.push(err(
                    "item.track.exists",
                    format!("{}.trackId", item_path(id)),
                    format!("item {id} is on track \"{}\", which does not exist", item.track_id),
                ));
            }
            if let Some(mid) = item.media_id()
                && !doc.project.media.contains_key(mid)
            {
                out.push(err(
                    "item.media.exists",
                    format!("{}.mediaItemId", item_path(id)),
                    format!("item {id} references media \"{mid}\", which does not exist"),
                ));
            }
        }
    }
    out
}

#[cfg(test)]
mod denoise_tests {
    use serde_json::json;

    use crate::model::Document;
    use crate::ops::{Op, apply_batch};

    #[test]
    fn a_denoise_amount_warns_that_it_is_not_applied_yet() {
        let ops: Vec<Op> = serde_json::from_value(json!([
            {"op": "addTrack", "track": {"id": "a", "name": "A", "order": 0, "type": "audio"}},
            {"op": "addItem", "item": {"id": "x", "trackId": "a", "type": "audio", "startTime": 0, "endTime": 2, "denoise": 70}},
            {"op": "addItem", "item": {"id": "y", "trackId": "a", "type": "audio", "startTime": 2, "endTime": 4, "denoise": 0}}
        ]))
        .unwrap();
        let r = apply_batch(&Document::new("p", "t", 1), &ops).unwrap();
        let w: Vec<_> = r.warnings.iter().filter(|w| w.code == "denoise.notApplied").collect();
        assert_eq!(w.len(), 1, "{:?}", r.warnings);
        assert!(w[0].message.contains("not applied yet"));
    }
}
