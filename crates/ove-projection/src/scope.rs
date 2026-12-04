//! Scoped apply (add-timelines-nesting-and-multicam D2): a projection file edits one timeline. The base and current
//! documents are reduced to that timeline's view, the usual merge runs on the views, and the merged view is spliced
//! back into the current document, so content of other timelines cannot change. The header `rev` stays the
//! project's.

use std::borrow::Cow;
use std::collections::BTreeSet;

use serde_json::Value;

use ove_core::model::Document;
use ove_core::schema::MAIN_TIMELINE;

use crate::merge::{Conflict, Merged, Prefer, fresh_id};
use crate::parse::{Diagnostic, Element, Severity};
use crate::read::FileModel;

/// The timeline a parsed projection edits: its root `id`, or the main timeline.
pub fn timeline_of(root: &Element) -> String {
    root.attr("id").and_then(|a| a.value.as_str()).filter(|s| !s.is_empty()).unwrap_or(MAIN_TIMELINE).to_string()
}

/// The base and current documents an apply of `timeline` works on: the documents themselves for a project that
/// has only the main timeline (so existing callers see no change), else the timeline's views.
pub struct Views<'a> {
    pub timeline: String,
    pub scoped: bool,
    pub base: Cow<'a, Document>,
    pub current: Cow<'a, Document>,
}

pub fn views<'a>(timeline: String, base: &'a Document, current: &'a Document) -> Views<'a> {
    let scoped = timeline != MAIN_TIMELINE || !current.has_one_timeline() || !base.has_one_timeline();
    if !scoped {
        return Views { timeline, scoped, base: Cow::Borrowed(base), current: Cow::Borrowed(current) };
    }
    let b = Cow::Owned(base.timeline_view(&timeline));
    let c = Cow::Owned(current.timeline_view(&timeline));
    Views { timeline, scoped, base: b, current: c }
}

/// File-level checks of a scoped file: markers belong to the main timeline's file.
pub fn check_file(timeline: &str, file: &FileModel, diags: &mut Vec<Diagnostic>) {
    if timeline == MAIN_TIMELINE {
        return;
    }
    for m in &file.markers {
        diags.push(Diagnostic {
            severity: Severity::Error,
            line: m.pos.line.max(1),
            column: m.pos.column.max(1),
            code: "structure.element".into(),
            message: "markers belong to the main timeline; add them in timeline.tsx".into(),
        });
    }
}

/// Splices the merged view back into `current` and applies the file's timeline name and kind. Ids the view holds
/// that belong to another timeline of `current` are resolved first: new ids are renamed, and items or tracks the
/// editor moved to another timeline since the base are left there with a conflict.
pub fn splice(
    v: &Views,
    full_base: &Document,
    current: &Document,
    file: &FileModel,
    merged: &mut Merged,
    prefer: Prefer,
    now_ms: i64,
) -> Document {
    let id = v.timeline.as_str();
    let mut seed = (now_ms as u64) ^ 0x5bd1_e995_7f4a_7c15 ^ (current.project.rev as u64);
    let (items, mut tracks) = current.foreign_ids(id, &merged.target);
    // A file's item can sit on a track the merge dropped (the editor removed it). When `current` holds a track of
    // that id in another timeline, the item would land there: resolve that track like a foreign one.
    let target = &merged.target;
    let orphan_hosts: BTreeSet<String> = target
        .project
        .items
        .values()
        .filter(|i| target.track(&i.track_id).is_none())
        .filter(|i| current.track_timeline(&i.track_id).is_some_and(|tl| tl != id))
        .map(|i| i.track_id.clone())
        .collect();
    // Disjoint from `tracks`, which lists tracks the merged view holds.
    tracks.extend(orphan_hosts);
    let base_view = &v.base;
    for t in tracks {
        let elsewhere = current.track_timeline(&t).unwrap_or_default().to_string();
        let target = &mut merged.target;
        if base_view.track(&t).is_some() || v.current.track(&t).is_some() {
            // The editor moved the track to another timeline: it stays there.
            merged.conflicts.push(Conflict {
                id: t.clone(),
                field: "track".into(),
                file_value: None,
                editor_value: Some(Value::String(elsewhere.clone())),
                kept: Prefer::Editor,
                message: format!(
                    "track {t} was moved to timeline {elsewhere} in the editor; the file's edits to it were not kept"
                ),
                group: None,
            });
            target.project.tracks.retain(|x| x.id != t);
            let gone: Vec<String> =
                target.project.items.values().filter(|i| i.track_id == t).map(|i| i.id.clone()).collect();
            for g in gone {
                target.project.items.remove(&g);
            }
            for (n, x) in target.project.tracks.iter_mut().enumerate() {
                x.order = n as u32;
            }
            continue;
        }
        let taken = |x: &str| current.track(x).is_some() || target.track(x).is_some() || full_base.track(x).is_some();
        let fresh = fresh_id("t_", &taken, &mut seed);
        for x in target.project.tracks.iter_mut().filter(|x| x.id == t) {
            x.id = fresh.clone();
        }
        let on: Vec<String> = target.project.items.values().filter(|i| i.track_id == t).map(|i| i.id.clone()).collect();
        for i in on {
            if let Some(arc) = target.project.items.get_mut(&i) {
                std::sync::Arc::make_mut(arc).track_id = fresh.clone();
            }
        }
        if let Some(p) = merged.positions.remove(&t) {
            merged.positions.insert(fresh, p);
        }
    }
    let new_ids: BTreeSet<String> = merged.new_ids.iter().cloned().collect();
    for i in items {
        let target = &mut merged.target;
        let Some(item) = target.project.items.remove(&i) else { continue };
        if new_ids.contains(&i) {
            let taken = |x: &str| current.item(x).is_some() || target.item(x).is_some() || full_base.item(x).is_some();
            let fresh = fresh_id("i_", &taken, &mut seed);
            let mut item = (*item).clone();
            item.id = fresh.clone();
            target.project.items.insert(fresh.clone(), std::sync::Arc::new(item));
            if let Some(p) = merged.positions.remove(&i) {
                merged.positions.insert(fresh.clone(), p);
            }
            for n in merged.new_ids.iter_mut().filter(|n| **n == i) {
                *n = fresh.clone();
            }
        } else {
            let elsewhere = current.item_timeline(&i).unwrap_or_default().to_string();
            merged.conflicts.push(Conflict {
                id: i.clone(),
                field: "item".into(),
                file_value: Some(item.to_json()),
                editor_value: Some(Value::String(elsewhere.clone())),
                kept: Prefer::Editor,
                message: format!(
                    "item {i} was moved to timeline {elsewhere} in the editor; the file's edits to it were not kept"
                ),
                group: None,
            });
        }
    }
    let mut out = current.splice_timeline(id, &merged.target);
    // Timeline name and kind from the root element, merged three ways like any field.
    if let Some(t) = out.timeline(id).cloned() {
        let mut t = t;
        let mut changed = false;
        let fields = [("name", file.timeline_name.clone()), ("kind", file.timeline_kind.clone())];
        for (k, fv) in fields {
            let Some(fv) = fv else { continue };
            let b = field(full_base, id, k);
            let c = field(current, id, k);
            if b.as_deref() == Some(fv.as_str()) || c.as_deref() == Some(fv.as_str()) {
                continue;
            }
            let take = if b == c {
                true
            } else {
                merged.conflicts.push(Conflict {
                    id: id.to_string(),
                    field: k.into(),
                    file_value: Some(Value::String(fv.clone())),
                    editor_value: c.clone().map(Value::String),
                    kept: prefer,
                    message: format!("the timeline {k} was changed both in the file and in the editor"),
                    group: None,
                });
                prefer == Prefer::File
            };
            if take {
                if k == "name" {
                    t.name = fv
                } else {
                    t.kind = fv
                }
                changed = true;
            }
        }
        if changed {
            out.project.timelines.insert(id.to_string(), std::sync::Arc::new(t));
        }
    }
    out
}

/// A timeline's name or kind as written in its file (the display name for an unnamed timeline).
fn field(doc: &Document, id: &str, k: &str) -> Option<String> {
    let t = doc.timeline(id)?;
    Some(if k == "name" { doc.timeline_name(id) } else { t.kind.clone() })
}
