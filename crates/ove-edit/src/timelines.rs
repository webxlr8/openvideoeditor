//! Timeline planners (add-timelines-nesting-and-multicam D1, D4): add, rename and remove a timeline, nest a
//! selection into a new timeline and flatten a nest back. Nesting and flattening keep item ids, so markers, history
//! and agent references stay valid. Each plan is one batch, so one revision and one undo step.

use std::collections::{BTreeMap, BTreeSet};

use serde::Serialize;
use serde_json::{Map, Value, json};

use ove_core::model::{Document, Item};
use ove_core::ops::{Op, apply_batch};
use ove_core::schema::{self, MAIN_TIMELINE};
use ove_core::time::{Micros, micros_to_json};

use crate::{Plan, Refusal};

/// A timeline plan: the batch, the timeline it made or worked on, the nest item it added or flattened, and what
/// it could not keep.
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct TimelinePlan {
    #[serde(flatten)]
    pub plan: Plan,
    pub timeline: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub nest: Option<String>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub warnings: Vec<String>,
}

/// Applies `ops` to check them and wraps them as a plan.
pub(crate) fn finish(doc: &Document, ops: Vec<Op>, summary: String, touched: Vec<String>) -> Result<Plan, Refusal> {
    let applied = apply_batch(doc, &ops).map_err(|e| {
        let culprit = e.path.split('.').next().unwrap_or_default();
        let id = culprit.split_once('[').map(|(_, r)| r.trim_end_matches(']').to_string());
        Refusal::new(e.code, id.into_iter().collect(), e.message)
    })?;
    Ok(Plan { ops, summary, touched, time_map: Default::default(), limited: vec![], result: applied.doc })
}

fn set(v: Value) -> Map<String, Value> {
    match v {
        Value::Object(m) => m,
        _ => Map::new(),
    }
}

/// A timeline id made from a name (`tl_intro`), unique in the document.
pub fn fresh_timeline_id(doc: &Document, name: &str) -> String {
    let mut slug: String = name
        .to_lowercase()
        .chars()
        .map(|c| if c.is_ascii_alphanumeric() { c } else { '_' })
        .collect::<String>()
        .split('_')
        .filter(|s| !s.is_empty())
        .collect::<Vec<_>>()
        .join("_");
    slug.truncate(24);
    if slug.is_empty() {
        slug = "timeline".into();
    }
    let base = format!("tl_{slug}");
    unique(&base, &|id| doc.timeline(id).is_some())
}

/// `base`, else `base_2`, `base_3`, … the first that is not taken.
fn unique(base: &str, taken: &dyn Fn(&str) -> bool) -> String {
    if !taken(base) {
        return base.to_string();
    }
    (2..).map(|n| format!("{base}_{n}")).find(|id| !taken(id)).unwrap_or_default()
}

/// An item or track id not used in the document (nor in `also`).
fn fresh(doc: &Document, base: &str, also: &BTreeSet<String>) -> String {
    unique(base, &|id| doc.item(id).is_some() || doc.track(id).is_some() || also.contains(id))
}

/// Adds a timeline. Aspect ratio and frame rate default to the project's and are stored on the timeline.
pub fn new_timeline(
    doc: &Document,
    name: &str,
    aspect: Option<&str>,
    fps: Option<f64>,
    kind: &str,
) -> Result<TimelinePlan, Refusal> {
    let id = fresh_timeline_id(doc, name);
    let aspect = aspect.map(str::to_string).unwrap_or_else(|| doc.project.aspect_ratio.clone());
    let fps = fps.unwrap_or_else(|| doc.fps());
    let t = json!({"id": id, "name": name, "kind": kind, "aspectRatio": aspect, "fps": fps_json(fps)});
    let plan = finish(doc, vec![Op::AddTimeline { timeline: t }], format!("New timeline {name}"), vec![])?;
    Ok(TimelinePlan { plan, timeline: id, nest: None, warnings: vec![] })
}

fn fps_json(f: f64) -> Value {
    if f.fract() == 0.0 { Value::from(f as i64) } else { Value::from(f) }
}

fn known(doc: &Document, id: &str) -> Result<(), Refusal> {
    if doc.timeline(id).is_some() {
        Ok(())
    } else {
        Err(Refusal::new("timeline.missing", vec![id.into()], format!("timeline {id} does not exist")))
    }
}

/// Renames a timeline.
pub fn rename_timeline(doc: &Document, id: &str, name: &str) -> Result<Plan, Refusal> {
    known(doc, id)?;
    let op = Op::UpdateTimeline { id: id.into(), set: set(json!({"name": name})), unset: vec![] };
    finish(doc, vec![op], format!("Rename timeline to {name}"), vec![])
}

/// Nest and multicam items that show a timeline.
pub fn users_of<'a>(doc: &'a Document, id: &str) -> Vec<&'a Item> {
    let mut v: Vec<&Item> = doc
        .project
        .items
        .values()
        .map(|a| a.as_ref())
        .filter(|i| {
            matches!(i.kind.as_str(), "nest" | "multicam")
                && i.fields.get("timeline").and_then(Value::as_str) == Some(id)
        })
        .collect();
    v.sort_by(|a, b| a.id.cmp(&b.id));
    v
}

/// Removes a timeline with its tracks and items. Refused for the main timeline and for a timeline that a nest or
/// multicam item shows (`timeline.inUse`, listing the items).
pub fn remove_timeline(doc: &Document, id: &str) -> Result<Plan, Refusal> {
    known(doc, id)?;
    if id == MAIN_TIMELINE {
        return Err(Refusal::new("timeline.main", vec![], "the main timeline cannot be removed"));
    }
    let users = users_of(doc, id);
    if !users.is_empty() {
        let ids: Vec<String> = users.iter().map(|i| i.id.clone()).collect();
        return Err(Refusal::new(
            "timeline.inUse",
            ids.clone(),
            format!("timeline {id} is used by {}; flatten or remove them first", ids.join(", ")),
        ));
    }
    let mut items: Vec<String> = doc.timeline_items(id).iter().map(|i| i.id.clone()).collect();
    items.sort();
    let mut ops = Vec::new();
    if !items.is_empty() {
        ops.push(Op::RemoveItems { ids: items.clone() });
    }
    for t in doc.timeline_tracks(id) {
        ops.push(Op::RemoveTrack { id: t.id.clone() });
    }
    ops.push(Op::RemoveTimeline { id: id.into() });
    finish(doc, ops, format!("Remove timeline {}", doc.timeline_name(id)), items)
}

fn locked(doc: &Document, track: &str) -> bool {
    doc.track(track).and_then(|t| t.fields.get("locked")).and_then(Value::as_bool) == Some(true)
}

/// Moves the selected items (and their link partners in the same timeline) into a new timeline and puts one nest
/// item in their place, on the topmost of their tracks that has room. Item ids do not change; times shift so the
/// selection starts at 0 in the new timeline. Each track of the selection gets a track in the new timeline, which
/// remembers it (`trackOrigins`) so flattening puts the items back.
pub fn nest(doc: &Document, items: &[String], name: Option<&str>) -> Result<TimelinePlan, Refusal> {
    let mut chosen: BTreeSet<String> = BTreeSet::new();
    for id in items {
        if doc.item(id).is_none() {
            return Err(Refusal::new("item.missing", vec![id.clone()], format!("item {id} does not exist")));
        }
        chosen.insert(id.clone());
    }
    let Some(first) = chosen.iter().next().cloned() else {
        return Err(Refusal::new("nest.empty", vec![], "select the items to nest"));
    };
    let parent = doc.item_timeline(&first).unwrap_or(MAIN_TIMELINE).to_string();
    // Link partners nest with their items.
    let links: BTreeSet<String> =
        chosen.iter().filter_map(|id| doc.item(id)?.fields.get("link")?.as_str().map(str::to_string)).collect();
    if !links.is_empty() {
        for it in doc.timeline_items(&parent) {
            if it.fields.get("link").and_then(Value::as_str).is_some_and(|l| links.contains(l)) {
                chosen.insert(it.id.clone());
            }
        }
    }
    let sel: Vec<&Item> = chosen.iter().filter_map(|id| doc.item(id)).collect();
    if let Some(other) = sel.iter().find(|i| doc.item_timeline(&i.id) != Some(parent.as_str())) {
        return Err(Refusal::new(
            "nest.timelines",
            vec![other.id.clone()],
            "the items to nest must all be in one timeline",
        ));
    }
    if let Some(l) = sel.iter().find(|i| locked(doc, &i.track_id)) {
        return Err(Refusal::new("item.locked", vec![l.id.clone()], format!("item {} is on a locked track", l.id)));
    }
    let s0 = sel.iter().map(|i| i.start).min().unwrap_or(0);
    let e0 = sel.iter().map(|i| i.end).max().unwrap_or(0);
    let tracks: Vec<&ove_core::model::Track> =
        doc.timeline_tracks(&parent).into_iter().filter(|t| sel.iter().any(|i| i.track_id == t.id)).collect();
    // The nest goes on the topmost selected track where nothing else overlaps its range.
    let blocking = |track: &str| -> Vec<String> {
        doc.items_on_track(track)
            .into_iter()
            .filter(|i| !chosen.contains(&i.id) && i.start < e0 && i.end > s0)
            .map(|i| i.id.clone())
            .collect()
    };
    let Some(host) = tracks.iter().find(|t| blocking(&t.id).is_empty()) else {
        let culprits = tracks.first().map(|t| blocking(&t.id)).unwrap_or_default();
        return Err(Refusal::new(
            "nest.overlap",
            culprits.clone(),
            format!(
                "other items ({}) overlap the range of the selection on each of its tracks; select them too or move them",
                culprits.join(", ")
            ),
        ));
    };
    let n = doc.project.timelines.len();
    let name = name.map(str::to_string).unwrap_or_else(|| {
        (n..)
            .map(|k| format!("Nest {k}"))
            .find(|nm| !doc.project.timelines.values().any(|t| &t.name == nm))
            .unwrap_or_default()
    });
    let tl = fresh_timeline_id(doc, &name);
    let mut taken = BTreeSet::new();
    let mut origins = Map::new();
    let mut child_of: BTreeMap<String, String> = BTreeMap::new();
    for t in &tracks {
        let id = fresh(doc, &format!("{}_{}", tl, t.id), &taken);
        taken.insert(id.clone());
        origins.insert(id.clone(), Value::String(t.id.clone()));
        child_of.insert(t.id.clone(), id);
    }
    let mut ops = vec![Op::AddTimeline {
        timeline: json!({"id": tl, "name": name, "kind": "edit", "aspectRatio": doc.timeline_aspect(&parent),
            "fps": fps_json(doc.timeline_fps(&parent)), "trackOrigins": origins}),
    }];
    for (k, t) in tracks.iter().enumerate() {
        let mut track = json!({"id": child_of[&t.id], "name": t.name, "order": doc.project.tracks.len() + k,
            "type": t.kind, "timelineId": tl});
        for f in ["visible", "muted"] {
            if let Some(v) = t.fields.get(f) {
                track[f] = v.clone();
            }
        }
        ops.push(Op::AddTrack { track });
    }
    for it in &sel {
        ops.push(Op::UpdateItem {
            id: it.id.clone(),
            set: set(json!({"trackId": child_of[&it.track_id], "startTime": micros_to_json(it.start - s0),
                "endTime": micros_to_json(it.end - s0)})),
        });
    }
    let nest_id =
        (1..).map(|k| format!("n_{k}")).find(|x| doc.item(x).is_none() && !taken.contains(x)).unwrap_or_default();
    ops.push(Op::AddItem {
        item: json!({"id": nest_id, "trackId": host.id, "type": "nest", "startTime": micros_to_json(s0),
            "endTime": micros_to_json(e0), "name": name, "timeline": tl}),
    });
    let mut touched: Vec<String> = chosen.into_iter().collect();
    touched.push(nest_id.clone());
    let summary = format!("Nest {} item{} into {name}", touched.len() - 1, if touched.len() == 2 { "" } else { "s" });
    let plan = finish(doc, ops, summary, touched)?;
    Ok(TimelinePlan { plan, timeline: tl, nest: Some(nest_id), warnings: vec![] })
}

/// Look and sound fields a nest can carry that flattening cannot push down onto the nested items.
fn lost_properties(nest: &Item) -> Vec<String> {
    let keep = ["name", "timeline", "trimStart", "trimEnd", "link", "zIndex"];
    let mut lost: Vec<String> = nest
        .fields
        .iter()
        .filter(|(k, v)| {
            !keep.contains(&k.as_str()) && schema::item_field("nest", k).is_none_or(|f| !schema::is_default(f, v))
        })
        .map(|(k, _)| k.clone())
        .collect();
    lost.sort();
    lost
}

/// Puts a nest's items back into the timeline that holds the nest, with times mapped through the nest's start and
/// in point and clipped to its range, and removes the nest item. When no other nest shows the timeline, the items
/// move (ids kept) onto the parent tracks they came from (or their tracks move into the parent, above the nest's
/// track) and the emptied timeline is removed; otherwise remapped copies are made and the timeline stays. Warnings
/// name the nest's own looks that were not kept, items outside the nest's range and new overlaps.
pub fn flatten(doc: &Document, nest_id: &str) -> Result<TimelinePlan, Refusal> {
    let nest = doc
        .item(nest_id)
        .ok_or_else(|| Refusal::new("item.missing", vec![nest_id.into()], format!("item {nest_id} does not exist")))?;
    if nest.kind != "nest" {
        return Err(Refusal::new("flatten.notNest", vec![nest_id.into()], format!("item {nest_id} is not a nest")));
    }
    if locked(doc, &nest.track_id) {
        return Err(Refusal::new("item.locked", vec![nest_id.into()], format!("item {nest_id} is on a locked track")));
    }
    let tl = nest.fields.get("timeline").and_then(Value::as_str).unwrap_or_default().to_string();
    known(doc, &tl)?;
    let parent = doc.item_timeline(nest_id).unwrap_or(MAIN_TIMELINE).to_string();
    let copy = users_of(doc, &tl).len() > 1;
    let shift = nest.start - nest.time_field("trimStart");
    let origins: Map<String, Value> = doc
        .timeline(&tl)
        .and_then(|t| t.fields.get("trackOrigins"))
        .and_then(Value::as_object)
        .cloned()
        .unwrap_or_default();
    let mut warnings: Vec<String> =
        lost_properties(nest).into_iter().map(|k| format!("the nest's {k} was not kept")).collect();
    let mut ops = vec![Op::RemoveItems { ids: vec![nest_id.to_string()] }];
    let mut taken = BTreeSet::new();
    let mut touched = vec![nest_id.to_string()];
    let mut moved_tracks: Vec<String> = Vec::new();
    let mut emptied: Vec<String> = Vec::new();
    let (mut outside, mut clipped) = (Vec::new(), Vec::new());
    let mut placed: Vec<(String, Micros, Micros, String)> = Vec::new();
    for ct in doc.timeline_tracks(&tl) {
        let origin = origins
            .get(&ct.id)
            .and_then(Value::as_str)
            .filter(|o| doc.track_timeline(o) == Some(parent.as_str()))
            .map(str::to_string);
        // Where this track's items go: back to their origin, else the track itself (or a copy) into the parent.
        let target = match (&origin, copy) {
            (Some(o), _) => o.clone(),
            (None, false) => ct.id.clone(),
            (None, true) => {
                let id = fresh(doc, &format!("{}_flat", ct.id), &taken);
                taken.insert(id.clone());
                let mut track = json!({"id": id, "name": ct.name, "order": doc.project.tracks.len(), "type": ct.kind});
                if parent != MAIN_TIMELINE {
                    track["timelineId"] = json!(parent);
                }
                ops.push(Op::AddTrack { track });
                id
            }
        };
        if origin.is_none() {
            moved_tracks.push(target.clone());
            if !copy {
                ops.push(if parent == MAIN_TIMELINE {
                    Op::UnsetTrackFields { id: ct.id.clone(), fields: vec!["timelineId".into()] }
                } else {
                    Op::UpdateTrack { id: ct.id.clone(), set: set(json!({"timelineId": parent})) }
                });
            }
        } else if !copy {
            emptied.push(ct.id.clone());
        }
        for it in doc.items_on_track(&ct.id) {
            let (s, e) = (it.start + shift, it.end + shift);
            let (ns, ne) = (s.max(nest.start), e.min(nest.end));
            if ns >= ne {
                outside.push(it.id.clone());
                if !copy {
                    ops.push(Op::RemoveItems { ids: vec![it.id.clone()] });
                    touched.push(it.id.clone());
                }
                continue;
            }
            let speed = it.fields.get("playbackSpeed").and_then(Value::as_f64).unwrap_or(1.0);
            let mut fields = json!({"trackId": target, "startTime": micros_to_json(ns), "endTime": micros_to_json(ne)});
            if ns > s || ne < e {
                clipped.push(it.id.clone());
                fields["trimStart"] = micros_to_json(it.time_field("trimStart") + ((ns - s) as f64 * speed) as Micros);
                fields["trimEnd"] = micros_to_json(it.time_field("trimEnd") + ((e - ne) as f64 * speed) as Micros);
            }
            let id = if copy {
                let id = fresh(doc, &format!("{}_flat", it.id), &taken);
                taken.insert(id.clone());
                let mut item = it.to_json();
                if let (Value::Object(m), Value::Object(f)) = (&mut item, fields) {
                    m.extend(f);
                    m.insert("id".into(), Value::String(id.clone()));
                }
                ops.push(Op::AddItem { item });
                id
            } else {
                ops.push(Op::UpdateItem { id: it.id.clone(), set: set(fields) });
                it.id.clone()
            };
            placed.push((id.clone(), ns, ne, target.clone()));
            touched.push(id);
        }
    }
    // Tracks that came into the parent sit just above the nest's track, in the nested order.
    if !moved_tracks.is_empty() {
        let after = apply_batch(doc, &ops).map_err(|e| Refusal::new(e.code, vec![], e.message))?;
        let mut order: Vec<String> =
            after.doc.project.tracks.iter().map(|t| t.id.clone()).filter(|t| !moved_tracks.contains(t)).collect();
        let at = order.iter().position(|t| *t == nest.track_id).unwrap_or(order.len());
        for (k, t) in moved_tracks.iter().enumerate() {
            order.insert(at + k, t.clone());
        }
        ops.push(Op::ReorderTracks { order });
    }
    for t in &emptied {
        ops.push(Op::RemoveTrack { id: t.clone() });
    }
    if !copy {
        ops.push(Op::RemoveTimeline { id: tl.clone() });
    }
    // Overlaps the flatten makes on the parent tracks.
    let mut overlaps = BTreeSet::new();
    for (id, s, e, track) in &placed {
        for other in doc.items_on_track(track) {
            if other.id != *id
                && other.id != nest_id
                && !placed.iter().any(|p| p.0 == other.id)
                && other.start < *e
                && other.end > *s
            {
                overlaps.insert(format!("{id} and {}", other.id));
            }
        }
    }
    if !outside.is_empty() {
        warnings.push(format!(
            "{} outside the nest's range {}: {}",
            if outside.len() == 1 { "an item was" } else { "items were" },
            if copy { "not copied" } else { "removed" },
            outside.join(", ")
        ));
    }
    if !clipped.is_empty() {
        warnings.push(format!("trimmed to the nest's range: {}", clipped.join(", ")));
    }
    if !overlaps.is_empty() {
        warnings.push(format!("now overlapping: {}", overlaps.into_iter().collect::<Vec<_>>().join("; ")));
    }
    let name = doc.timeline_name(&tl);
    let plan = finish(doc, ops, format!("Flatten {name}"), touched)?;
    Ok(TimelinePlan { plan, timeline: tl, nest: Some(nest_id.into()), warnings })
}
