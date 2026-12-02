//! Fork a named version into a timeline and port the fork back (add-timelines-nesting-and-multicam D7).
//!
//! A fork copies one timeline of a version (by default the main one) into a new timeline of the current project:
//! tracks and items get new ids, and the timeline records `forkedFrom {timeline, rev, version, idMap}` with idMap
//! mapping each fork id to its source id. The version's snapshot is the pinned merge base. Porting prints the fork
//! with its ids mapped back as a projection of the source timeline whose header names the version's revision, and
//! applies it with the usual three-way merge: changes made in the fork land on the source timeline, edits made to
//! the source since the version are kept, and conflicts follow the chosen preference. A fork with no edits ports as
//! no change.

use std::collections::BTreeSet;

use serde_json::{Map, Value, json};

use ove_core::model::Document;
use ove_core::ops::Op;
use ove_core::schema::MAIN_TIMELINE;

use crate::apply::Refusal;

fn refuse(code: &str, message: impl Into<String>) -> Refusal {
    Refusal { code: code.into(), message: message.into(), diagnostics: vec![] }
}

/// The ops that fork timeline `source` of `version` (a named version's document, saved at `rev` under `name`) into
/// a new timeline `id` named `title` of `current`. Media the version uses that the project no longer has come back.
pub fn fork_ops(
    current: &Document,
    version: &Document,
    name: &str,
    rev: i64,
    source: &str,
    id: &str,
    title: &str,
) -> Result<Vec<Op>, Refusal> {
    if version.timeline(source).is_none() {
        return Err(refuse("timeline.missing", format!("version \"{name}\" has no timeline {source}")));
    }
    if current.timeline(id).is_some() {
        return Err(refuse("timeline.id.unique", format!("timeline {id} already exists")));
    }
    let view = version.timeline_view(source);
    let mut taken: BTreeSet<String> = BTreeSet::new();
    let mut fresh = |base: String| {
        let free = |x: &str| current.item(x).is_none() && current.track(x).is_none() && !taken.contains(x);
        let id = (1..)
            .map(|k| if k == 1 { base.clone() } else { format!("{base}_{k}") })
            .find(|x| free(x))
            .unwrap_or_default();
        taken.insert(id.clone());
        id
    };
    let mut id_map = Map::new();
    let mut track_ids = std::collections::BTreeMap::new();
    let mut ops = Vec::new();
    for (mid, m) in &version.project.media {
        if !current.project.media.contains_key(mid) {
            ops.push(Op::AddMedia { media: m.to_json(), entry: version.registry.get(mid).map(|e| e.to_json()) });
        }
    }
    ops.insert(0, Op::AddTimeline { timeline: Value::Null });
    for (k, t) in view.project.tracks.iter().enumerate() {
        let fid = fresh(format!("{id}_{}", t.id));
        id_map.insert(fid.clone(), Value::String(t.id.clone()));
        track_ids.insert(t.id.clone(), fid.clone());
        let mut tj = t.to_json();
        tj["id"] = json!(fid);
        tj["order"] = json!(current.project.tracks.len() + k);
        tj["timelineId"] = json!(id);
        ops.push(Op::AddTrack { track: tj });
    }
    for it in view.items_in_canonical_order() {
        let fid = fresh(format!("{id}_{}", it.id));
        id_map.insert(fid.clone(), Value::String(it.id.clone()));
        let mut ij = it.to_json();
        ij["id"] = json!(fid);
        ij["trackId"] = json!(track_ids[&it.track_id]);
        ops.push(Op::AddItem { item: ij });
    }
    ops[0] = Op::AddTimeline {
        timeline: json!({"id": id, "name": title, "kind": version.timeline(source).map_or("edit", |t| t.kind.as_str()),
            "aspectRatio": version.timeline_aspect(source), "fps": version.timeline_fps(source),
            "forkedFrom": {"timeline": source, "rev": rev, "version": name, "idMap": id_map}}),
    };
    Ok(ops)
}

/// Where a fork came from: (source timeline, version revision, version name, fork id → source id).
pub fn forked_from(doc: &Document, fork: &str) -> Option<(String, i64, String, Map<String, Value>)> {
    let f = doc.timeline(fork)?.fields.get("forkedFrom")?.as_object()?;
    Some((
        f.get("timeline")?.as_str()?.to_string(),
        f.get("rev")?.as_i64()?,
        f.get("version").and_then(Value::as_str).unwrap_or_default().to_string(),
        f.get("idMap").and_then(Value::as_object).cloned().unwrap_or_default(),
    ))
}

/// The projection text that ports fork `fork` back onto its source timeline: the fork's tracks and items with their
/// ids mapped back, printed as the source timeline's file at the version's revision. Plan it with a base lookup that
/// returns the version's document for that revision.
pub fn port_text(current: &Document, fork: &str) -> Result<String, Refusal> {
    let (source, rev, _, id_map) = forked_from(current, fork)
        .ok_or_else(|| refuse("fork.missing", format!("timeline {fork} is not a fork of a named version")))?;
    if current.timeline(&source).is_none() {
        return Err(refuse("timeline.missing", format!("the fork's source timeline {source} is gone")));
    }
    let back = |id: &str| id_map.get(id).and_then(Value::as_str).map_or_else(|| id.to_string(), str::to_string);
    let mut view = current.timeline_view(fork);
    for t in view.project.tracks.iter_mut() {
        t.id = back(&t.id);
    }
    let items: Vec<_> = view.project.items.values().map(|i| (**i).clone()).collect();
    view.project.items = Default::default();
    for mut it in items {
        it.id = back(&it.id);
        it.track_id = back(&it.track_id);
        view.project.items.insert(it.id.clone(), std::sync::Arc::new(it));
    }
    view.project.rev = rev;
    view.project.markers = Default::default();
    view.project.timelines = ove_core::model::Timeline::main_only();
    // The source timeline's markers stay as they are: a fork has none of its own.
    if source == MAIN_TIMELINE {
        view.project.markers = current.project.markers.clone();
    }
    let mut text = crate::print::print(&view, &Default::default());
    if source != MAIN_TIMELINE {
        text = text.replacen("  <timeline ", &format!("  <timeline id=\"{source}\" "), 1);
    }
    Ok(text)
}
