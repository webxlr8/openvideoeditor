//! Nested timelines in rendering (add-timelines-nesting-and-multicam D3, D5): the cache of drawn nested frames,
//! keyed by the child timeline, its time, the frame size and the revision of the child's subtree, and the sound of
//! nest and multicam program items as the audible items of their timelines mapped to parent time.

use std::borrow::Cow;
use std::collections::{BTreeSet, HashMap};
use std::hash::{Hash, Hasher};
use std::sync::Arc;

use ove_core::model::{Document, Item};
use ove_core::schema::{MAIN_TIMELINE, MAX_NEST_DEPTH};
use ove_core::time::Micros;
use serde_json::Value;

use crate::canvas::Rgba;

/// Nested frames kept per renderer.
const KEEP: usize = 64;

/// What a drawn nested frame depends on.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct NestKey {
    pub timeline: String,
    pub angle: Option<String>,
    pub child_us: Micros,
    pub size: (u32, u32),
    /// Fingerprint of the child timeline's subtree (its tracks and items, and those of timelines it nests).
    pub subtree: u64,
}

/// Drawn nested frames, and subtree fingerprints for the document they were made from.
#[derive(Default)]
pub struct NestCache {
    frames: HashMap<NestKey, Arc<Rgba>>,
    /// The document the fingerprints belong to: its item map and tracks (compared by identity and value).
    items: Option<ove_core::model::ItemMap>,
    tracks: Vec<ove_core::model::Track>,
    subtree: HashMap<String, u64>,
    /// Nesting depth of the frame being drawn.
    pub depth: usize,
    /// Nested frames drawn, and taken from the cache (for the benchmark).
    pub drawn: u64,
    pub reused: u64,
}

impl NestCache {
    pub fn get(&mut self, key: &NestKey) -> Option<Arc<Rgba>> {
        let hit = self.frames.get(key).cloned();
        if hit.is_some() {
            self.reused += 1;
        }
        hit
    }

    pub fn put(&mut self, key: NestKey, frame: Arc<Rgba>) {
        if self.frames.len() >= KEEP {
            self.frames.clear();
        }
        self.drawn += 1;
        self.frames.insert(key, frame);
    }

    /// The fingerprint of `timeline`'s subtree in `doc`, computed once per document.
    pub fn subtree(&mut self, doc: &Document, timeline: &str) -> u64 {
        let same =
            self.items.as_ref().is_some_and(|i| i.ptr_eq(&doc.project.items)) && self.tracks == doc.project.tracks;
        if !same {
            self.items = Some(doc.project.items.clone());
            self.tracks = doc.project.tracks.clone();
            self.subtree.clear();
        }
        if let Some(h) = self.subtree.get(timeline) {
            return *h;
        }
        let h = fingerprint(doc, timeline);
        self.subtree.insert(timeline.to_string(), h);
        h
    }
}

/// Hash of a timeline's tracks and items and, through its nests, of the timelines below it.
fn fingerprint(doc: &Document, timeline: &str) -> u64 {
    let mut seen = BTreeSet::new();
    let mut todo = vec![timeline.to_string()];
    let mut h = std::collections::hash_map::DefaultHasher::new();
    while let Some(t) = todo.pop() {
        if !seen.insert(t.clone()) {
            continue;
        }
        t.hash(&mut h);
        doc.timeline_aspect(&t).hash(&mut h);
        for track in doc.timeline_tracks(&t) {
            track.to_json().to_string().hash(&mut h);
        }
        let mut items = doc.timeline_items(&t);
        items.sort_by(|a, b| a.id.cmp(&b.id));
        for i in items {
            i.to_json().to_string().hash(&mut h);
            if let Some(c) = child_of(i) {
                todo.push(c.to_string());
            }
        }
        // Media a nested item shows may be relinked or reprobed.
        for (id, m) in &doc.project.media {
            if doc.timeline_items(&t).iter().any(|i| i.media_id() == Some(id.as_str())) {
                m.to_json().to_string().hash(&mut h);
            }
        }
    }
    h.finish()
}

/// The timeline a nest or multicam item shows.
pub fn child_of(item: &Item) -> Option<&str> {
    if matches!(item.kind.as_str(), "nest" | "multicam") { item.fields.get("timeline")?.as_str() } else { None }
}

/// True when the main timeline has a nest or multicam item, so the mix must look into other timelines.
pub fn has_nests(doc: &Document) -> bool {
    !doc.has_one_timeline() && doc.project.items.values().any(|i| child_of(i).is_some())
}

/// An audible item of a mix: the key its decoder is cached under and the item with parent-timeline times.
pub type Audible<'a> = (Cow<'a, str>, Cow<'a, Item>);

/// The items whose sound plays in `[t0, t1)` of the main timeline, with nested and multicam sound mapped to main
/// timeline time: a nested item is clipped to the nest's range, shifted by the nest's start and in point, and scaled
/// by the nest's volume; a multicam program item plays its audio members (or its angle). Track mutes apply at every
/// level. Keys are unique per nesting path, so one timeline nested twice keeps two decoders.
pub fn audible(doc: &Document, t0: Micros, t1: Micros) -> Vec<Audible<'_>> {
    let mut out = Vec::new();
    collect(doc, MAIN_TIMELINE, None, None, "", t0, t1, 0, &mut out);
    out
}

#[allow(clippy::too_many_arguments)]
fn collect<'a>(
    doc: &'a Document,
    timeline: &str,
    only: Option<&BTreeSet<String>>,
    parent: Option<(&Item, Micros)>,
    prefix: &str,
    t0: Micros,
    t1: Micros,
    depth: usize,
    out: &mut Vec<Audible<'a>>,
) {
    if depth > MAX_NEST_DEPTH {
        return;
    }
    // The window in this timeline's time.
    let (c0, c1) = match parent {
        None => (t0, t1),
        Some((nest, shift)) => (t0.max(nest.start) - shift, t1.min(nest.end) - shift),
    };
    if c0 >= c1 {
        return;
    }
    for track in doc.project.tracks.iter().filter(|t| t.timeline_id() == timeline) {
        if track.fields.get("muted").and_then(Value::as_bool) == Some(true) {
            continue;
        }
        if only.is_some_and(|o| !o.contains(&track.id)) {
            continue;
        }
        for item in doc.items_on_track(&track.id) {
            if item.end <= c0 || item.start >= c1 || item.is_pending() {
                continue;
            }
            if let Some(child) = child_of(item) {
                if item.fields.get("muted").and_then(Value::as_bool) == Some(true) {
                    continue;
                }
                let members = members(item);
                let shift = item.start - item.time_field("trimStart");
                // The nest as seen from the main timeline: its range and volume in main time.
                let mut outer = item.clone();
                if let Some((p, pshift)) = parent {
                    outer.start = (item.start + pshift).max(p.start);
                    outer.end = (item.end + pshift).min(p.end);
                    let v = volume(item) * volume(p);
                    outer.fields.insert("volume".into(), Value::from(v * 100.0));
                }
                let total = shift + parent.map_or(0, |(_, s)| s);
                let key = format!("{prefix}{}/", item.id);
                collect(doc, child, members.as_ref(), Some((&outer, total)), &key, t0, t1, depth + 1, out);
                continue;
            }
            match parent {
                None => out.push((Cow::Borrowed(item.id.as_str()), Cow::Borrowed(item))),
                Some((nest, shift)) => {
                    let mut it = item.clone();
                    let start = (item.start + shift).max(nest.start);
                    let end = (item.end + shift).min(nest.end);
                    if start >= end {
                        continue;
                    }
                    // Clipping the start moves the in point with it.
                    let speed = it.fields.get("playbackSpeed").and_then(Value::as_f64).unwrap_or(1.0);
                    let cut = start - (item.start + shift);
                    if cut > 0 {
                        let trim = item.time_field("trimStart") + (cut as f64 * speed) as Micros;
                        it.fields.insert("trimStart".into(), ove_core::time::micros_to_json(trim));
                    }
                    it.start = start;
                    it.end = end;
                    let v = volume(item) * volume(nest);
                    it.fields.insert("volume".into(), Value::from(v * 100.0));
                    out.push((Cow::Owned(format!("{prefix}{}", item.id)), Cow::Owned(it)));
                }
            }
        }
    }
}

/// An item's volume as a factor (1 = 100 %).
fn volume(item: &Item) -> f64 {
    item.fields.get("volume").and_then(Value::as_f64).unwrap_or(100.0).clamp(0.0, 200.0) / 100.0
}

/// The member tracks whose sound a multicam program item plays: its `audio` list, else its angle.
fn members(item: &Item) -> Option<BTreeSet<String>> {
    if item.kind != "multicam" {
        return None;
    }
    let mut set: BTreeSet<String> = item
        .fields
        .get("audio")
        .and_then(Value::as_array)
        .map(|a| a.iter().filter_map(|v| v.as_str().map(str::to_string)).collect())
        .unwrap_or_default();
    if set.is_empty()
        && let Some(a) = item.fields.get("angle").and_then(Value::as_str)
    {
        set.insert(a.to_string());
    }
    Some(set)
}
