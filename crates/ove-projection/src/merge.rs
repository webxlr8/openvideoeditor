//! Diff and rebase (design D3/D4): the changes between the base revision and the file are applied onto the current
//! document item by item and field by field (objects one key deeper, arrays whole). For each changed field with base
//! value B, file value F and current value C: C == B → take F; C == F → nothing; otherwise a conflict resolved by the
//! policy and reported.

use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;

use serde::Serialize;
use serde_json::{Map, Value};

use ove_core::model::{Document, Item, Marker, MediaItem, RegistryEntry, Track};
use ove_core::schema::{self, Kind};
use ove_core::time::{Micros, json_to_micros, micros_to_json};
use ove_core::timemap::Ripple;

use crate::normal;
use crate::parse::Pos;
use crate::read::{FileItem, FileMarker, FileModel, FileTrack, new_media_json};

/// Which side wins a conflict.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Prefer {
    #[default]
    File,
    Editor,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Conflict {
    /// Item or track id (`aspect` / `track order` for document-level values).
    pub id: String,
    /// Field path (`opacity`, `transform.x`), or `item` when one side removed the item.
    pub field: String,
    pub file_value: Option<Value>,
    pub editor_value: Option<Value>,
    pub kept: Prefer,
    pub message: String,
    /// When the editor's side of the conflict comes from a ripple edit: `ripple <rev>`. Conflicts with one ripple
    /// share this value, so they read as one group (the ripple moved them together).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub group: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Removed {
    pub id: String,
    pub name: String,
}

/// The merged target document and what happened.
#[derive(Debug, Clone)]
pub struct Merged {
    pub target: Document,
    pub conflicts: Vec<Conflict>,
    pub removed: Vec<Removed>,
    /// Source positions of file items/tracks by their (possibly newly assigned) id, for error reporting.
    pub positions: BTreeMap<String, Pos>,
    /// Ids assigned to new items.
    pub new_ids: Vec<String>,
}

pub type Path = (String, Option<String>);

pub fn path_str(p: &Path) -> String {
    match &p.1 {
        Some(k) => format!("{}.{k}", p.0),
        None => p.0.clone(),
    }
}

/// Item fields as a flat comparable map including head fields (trackId, type, startTime, endTime).
pub fn item_view(i: &Item) -> Map<String, Value> {
    item_view_as(i, &i.kind)
}

/// The item's fields as an item of `kind` would show them: defaults of `kind` are dropped, everything else is kept.
/// For a file that changes an item's kind: a value that was only a default of the old kind (so not shown) may mean
/// nothing for the new one, and must then be seen, and removed, like any other field the file no longer has.
fn item_view_as(i: &Item, kind: &str) -> Map<String, Value> {
    let mut m = normal::item_fields(kind, &i.fields);
    m.insert("trackId".into(), i.track_id.clone().into());
    m.insert("type".into(), i.kind.clone().into());
    m.insert("startTime".into(), micros_to_json(i.start));
    m.insert("endTime".into(), micros_to_json(i.end));
    m
}

fn file_item_view(f: &FileItem, track_id: &str) -> Map<String, Value> {
    let mut m = f.fields.clone();
    m.insert("trackId".into(), track_id.into());
    m.insert("type".into(), f.kind.clone().into());
    m.insert("startTime".into(), micros_to_json(f.start));
    m.insert("endTime".into(), micros_to_json(f.end));
    m
}

fn is_obj_field(kind: &str, field: &str) -> bool {
    schema::item_field(kind, field).is_some_and(|f| matches!(f.kind, Kind::Obj { .. }))
}

/// The keyframe-track field. It merges as a map keyed by `property` (add-markers-keyframe-lanes-and-versions D6), so
/// edits to different properties of one item merge; one property's track is one value.
pub const KEYFRAME_TRACKS: &str = "keyframeTracks";

/// A keyframe-track list as a map from property to track (absent: empty). `None` when the value is not a list of
/// tracks with distinct properties; such a value merges as a whole.
fn tracks_by_property(v: Option<&Value>) -> Option<BTreeMap<String, Value>> {
    let Some(v) = v else { return Some(BTreeMap::new()) };
    let mut m = BTreeMap::new();
    for t in v.as_array()? {
        let p = t.get("property")?.as_str()?;
        if m.insert(p.to_string(), t.clone()).is_some() {
            return None;
        }
    }
    Some(m)
}

/// Field-level changes from `b` to `f`; known object fields are compared one key deeper, and keyframe tracks one
/// property deeper.
pub fn changes(kind_b: &str, b: &Map<String, Value>, f: &Map<String, Value>) -> Vec<(Path, Option<Value>)> {
    let mut out = Vec::new();
    let keys: BTreeSet<&String> = b.keys().chain(f.keys()).collect();
    for k in keys {
        let (bv, fv) = (b.get(k), f.get(k));
        if bv == fv {
            continue;
        }
        if k == KEYFRAME_TRACKS
            && let (Some(bm), Some(fm)) = (tracks_by_property(bv), tracks_by_property(fv))
        {
            let props: BTreeSet<&String> = bm.keys().chain(fm.keys()).collect();
            for p in props {
                if bm.get(p) != fm.get(p) {
                    out.push(((k.clone(), Some(p.clone())), fm.get(p).cloned()));
                }
            }
            continue;
        }
        let objectish = is_obj_field(kind_b, k) && bv.is_none_or(Value::is_object) && fv.is_none_or(Value::is_object);
        if objectish {
            let empty = Map::new();
            let bo = bv.and_then(Value::as_object).unwrap_or(&empty);
            let fo = fv.and_then(Value::as_object).unwrap_or(&empty);
            let sub: BTreeSet<&String> = bo.keys().chain(fo.keys()).collect();
            for s in sub {
                if bo.get(s) != fo.get(s) {
                    out.push(((k.clone(), Some(s.clone())), fo.get(s).cloned()));
                }
            }
        } else {
            out.push(((k.clone(), None), fv.cloned()));
        }
    }
    out
}

fn get(view: &Map<String, Value>, p: &Path) -> Option<Value> {
    match &p.1 {
        None => view.get(&p.0).cloned(),
        Some(prop) if p.0 == KEYFRAME_TRACKS => view
            .get(&p.0)
            .and_then(Value::as_array)
            .and_then(|a| a.iter().find(|t| t.get("property").and_then(Value::as_str) == Some(prop)))
            .cloned(),
        Some(k) => view.get(&p.0).and_then(|o| o.get(k)).cloned(),
    }
}

/// Sets (or removes, with `None`) one property's keyframe track on an item; the list is dropped when it empties.
fn set_keyframe_track(item: &mut Item, prop: &str, v: Option<Value>) {
    let mut list: Vec<Value> = item.fields.get(KEYFRAME_TRACKS).and_then(Value::as_array).cloned().unwrap_or_default();
    let at = list.iter().position(|t| t.get("property").and_then(Value::as_str) == Some(prop));
    match (at, v) {
        (Some(i), Some(v)) => list[i] = v,
        (Some(i), None) => {
            list.remove(i);
        }
        (None, Some(v)) => list.push(v),
        (None, None) => {}
    }
    if list.is_empty() {
        item.fields.shift_remove(KEYFRAME_TRACKS);
    } else {
        item.fields.insert(KEYFRAME_TRACKS.into(), Value::Array(list));
    }
}

/// Sets (or removes, with `None`) a field path on an item.
fn set_path(item: &mut Item, p: &Path, v: Option<Value>) {
    if p.0 == KEYFRAME_TRACKS
        && let Some(prop) = &p.1
    {
        set_keyframe_track(item, prop, v);
        return;
    }
    match p.0.as_str() {
        "trackId" => item.track_id = v.and_then(|v| v.as_str().map(str::to_string)).unwrap_or_default(),
        "type" => item.kind = v.and_then(|v| v.as_str().map(str::to_string)).unwrap_or_default(),
        "startTime" => item.start = v.as_ref().and_then(ove_core::time::json_to_micros).unwrap_or(0),
        "endTime" => item.end = v.as_ref().and_then(ove_core::time::json_to_micros).unwrap_or(0),
        field => match (&p.1, v) {
            (None, Some(v)) => {
                item.fields.insert(field.to_string(), v);
            }
            (None, None) => {
                item.fields.shift_remove(field);
            }
            (Some(k), v) => {
                let obj = item.fields.entry(field.to_string()).or_insert_with(|| Value::Object(Map::new()));
                if !obj.is_object() {
                    *obj = Value::Object(Map::new());
                }
                if let Value::Object(o) = obj {
                    match v {
                        Some(v) => {
                            o.insert(k.clone(), v);
                        }
                        None => {
                            o.shift_remove(k);
                        }
                    }
                    if o.is_empty() {
                        item.fields.shift_remove(field);
                    }
                }
            }
        },
    }
}

fn track_view(t: &Track) -> Map<String, Value> {
    let mut m = normal::track_fields(&t.fields);
    m.insert("name".into(), t.name.clone().into());
    m.insert("type".into(), t.kind.clone().into());
    m
}

fn file_track_view(t: &FileTrack) -> Map<String, Value> {
    let mut m = t.fields.clone();
    m.insert("name".into(), t.name.clone().into());
    m.insert("type".into(), t.kind.clone().into());
    m
}

fn set_track_field(t: &mut Track, k: &str, v: Option<Value>) {
    match k {
        "name" => t.name = v.and_then(|v| v.as_str().map(str::to_string)).unwrap_or_default(),
        "type" => t.kind = v.and_then(|v| v.as_str().map(str::to_string)).unwrap_or_default(),
        _ => match v {
            Some(v) => {
                t.fields.insert(k.to_string(), v);
            }
            None => {
                t.fields.shift_remove(k);
            }
        },
    }
}

/// Generates an id not used in any of the given documents or the reserved set.
pub(crate) fn fresh_id(prefix: &str, taken: &dyn Fn(&str) -> bool, seed: &mut u64) -> String {
    loop {
        *seed = seed.wrapping_mul(6_364_136_223_846_793_005).wrapping_add(1_442_695_040_888_963_407);
        let id = format!("{prefix}{:08x}", (*seed >> 32) as u32);
        if !taken(&id) {
            return id;
        }
    }
}

struct Ctx<'r> {
    prefer: Prefer,
    conflicts: Vec<Conflict>,
    ripples: &'r [Ripple],
}

impl Ctx<'_> {
    /// The conflict group of an id: the latest ripple that touched it.
    fn group(&self, id: &str) -> Option<String> {
        self.ripples.iter().rev().find(|r| r.touched.contains(id)).map(|r| format!("ripple {}", r.rev))
    }

    /// Maps an item edge of the base revision on `track` through every ripple since, oldest first.
    fn rebase(&self, track: &str, t: Micros, end: bool) -> Micros {
        self.ripples.iter().fold(t, |t, r| if end { r.map.map_end(track, t) } else { r.map.map(track, t) })
    }

    /// Rebases a base view and a file view of one item: each base edge passes through the ripples since the base,
    /// and the file's edge keeps its distance from the base edge (the file's edit is relative to where the item
    /// was). An item the file did not move stays where the ripples put it.
    fn rebase_views(&self, base: &mut Map<String, Value>, file: &mut Map<String, Value>, track: &str) {
        for k in ["startTime", "endTime"] {
            let (Some(b), Some(f)) = (base.get(k).and_then(json_to_micros), file.get(k).and_then(json_to_micros))
            else {
                continue;
            };
            let moved = self.rebase(track, b, k == "endTime");
            base.insert(k.into(), micros_to_json(moved));
            file.insert(k.into(), micros_to_json(moved + (f - b)));
        }
    }

    /// The 3-way rule for one value. Returns `Some(new)` when the target must change.
    fn decide(
        &mut self,
        id: &str,
        field: &str,
        b: Option<Value>,
        f: Option<Value>,
        c: Option<Value>,
    ) -> Option<Option<Value>> {
        if c == b {
            return Some(f);
        }
        if c == f {
            return None;
        }
        let group = self.group(id);
        self.conflicts.push(Conflict {
            id: id.to_string(),
            field: field.to_string(),
            file_value: f.clone(),
            editor_value: c,
            kept: self.prefer,
            message: format!("{id}.{field} was changed both in the file and in the editor"),
            group,
        });
        match self.prefer {
            Prefer::File => Some(f),
            Prefer::Editor => None,
        }
    }

    /// The keyed-entity field merge shared by items and markers (design D3): for each field the file changed from
    /// the base, the 3-way rule against the entity's current view. Returns the field values the target must take.
    fn decide_fields(
        &mut self,
        id: &str,
        changed: Vec<(Path, Option<Value>)>,
        base: &Map<String, Value>,
        current: &Map<String, Value>,
    ) -> Vec<(Path, Option<Value>)> {
        let mut out = Vec::new();
        for (p, f) in changed {
            if let Some(new) = self.decide(id, &path_str(&p), get(base, &p), f, get(current, &p)) {
                out.push((p, new));
            }
        }
        out
    }
}

/// Field-level changes from `b` to `f` for entities without nested known objects (markers).
fn flat_changes(b: &Map<String, Value>, f: &Map<String, Value>) -> Vec<(Path, Option<Value>)> {
    let keys: BTreeSet<&String> = b.keys().chain(f.keys()).collect();
    keys.into_iter().filter(|k| b.get(*k) != f.get(*k)).map(|k| ((k.clone(), None), f.get(k).cloned())).collect()
}

fn file_marker_view(f: &FileMarker) -> Map<String, Value> {
    let mut v = f.fields.clone();
    if !v.contains_key("status") {
        v.insert("status".into(), Value::String(Marker::DEFAULT_STATUS.into()));
    }
    v.insert("at".into(), micros_to_json(f.at));
    v.insert("dur".into(), micros_to_json(f.dur));
    v
}

fn marker_from_view(id: &str, v: &Map<String, Value>) -> Marker {
    let mut m = Marker::point(id, 0);
    for (k, val) in v {
        set_marker_field(&mut m, k, Some(val.clone()));
    }
    m
}

fn set_marker_field(m: &mut Marker, k: &str, v: Option<Value>) {
    match k {
        "at" => m.at = v.as_ref().and_then(json_to_micros).unwrap_or(0),
        "dur" => m.dur = v.as_ref().and_then(json_to_micros).unwrap_or(0),
        "status" => {
            m.status = v.and_then(|v| v.as_str().map(str::to_string)).unwrap_or_else(|| Marker::DEFAULT_STATUS.into())
        }
        _ => match v {
            Some(v) => {
                m.fields.insert(k.to_string(), v);
            }
            None => {
                m.fields.shift_remove(k);
            }
        },
    }
}

/// Merges the file's markers onto the target, marker by marker and field by field (spec: Marker merge).
fn merge_markers(
    ctx: &mut Ctx,
    base: &Document,
    current: &Document,
    file: &FileModel,
    m: &mut Document,
    positions: &mut BTreeMap<String, Pos>,
    seed: &mut u64,
) {
    let taken = |id: &str| {
        base.project.markers.contains_key(id)
            || current.project.markers.contains_key(id)
            || file.markers.iter().any(|f| f.id.as_deref() == Some(id))
    };
    let mut seen = BTreeSet::new();
    let mut new_ids: Vec<String> = Vec::new();
    let mut claimed: BTreeSet<String> = BTreeSet::new();
    for fm in &file.markers {
        let fv = file_marker_view(fm);
        match fm.id.as_ref().filter(|id| base.project.markers.contains_key(*id)) {
            Some(id) => {
                seen.insert(id.clone());
                positions.insert(id.clone(), fm.pos);
                let bv = normal::marker_view(&base.project.markers[id]);
                let ch = flat_changes(&bv, &fv);
                if ch.is_empty() {
                    continue;
                }
                match m.project.markers.get(id).cloned() {
                    None => {
                        ctx.conflicts.push(Conflict {
                            id: id.clone(),
                            field: "marker".into(),
                            file_value: Some(Value::Object(fv.clone())),
                            editor_value: None,
                            kept: ctx.prefer,
                            message: format!("marker {id} was edited in the file but removed in the editor"),
                            group: None,
                        });
                        if ctx.prefer == Prefer::File {
                            m.project.markers.insert(id.clone(), Arc::new(marker_from_view(id, &fv)));
                        }
                    }
                    Some(cm) => {
                        let cv = normal::marker_view(&cm);
                        let mut mk = (*cm).clone();
                        for ((k, _), new) in ctx.decide_fields(id, ch, &bv, &cv) {
                            set_marker_field(&mut mk, &k, new);
                        }
                        if mk != *cm {
                            m.project.markers.insert(id.clone(), Arc::new(mk));
                        }
                    }
                }
            }
            None => {
                // The same file applied twice: an identical marker added since the base is already applied.
                let same = current.project.markers.iter().find(|(cid, cm)| {
                    !base.project.markers.contains_key(*cid) && !claimed.contains(*cid) && normal::marker_view(cm) == fv
                });
                if let Some((cid, _)) = same {
                    claimed.insert(cid.clone());
                    positions.insert(cid.clone(), fm.pos);
                    continue;
                }
                let id = match &fm.id {
                    Some(id) if !current.project.markers.contains_key(id) && !new_ids.contains(id) => id.clone(),
                    _ => fresh_id("mk_", &|x: &str| taken(x) || new_ids.iter().any(|n| n == x), seed),
                };
                positions.insert(id.clone(), fm.pos);
                new_ids.push(id.clone());
                m.project.markers.insert(id.clone(), Arc::new(marker_from_view(&id, &fv)));
            }
        }
    }
    for (id, bm) in &base.project.markers {
        if seen.contains(id) {
            continue;
        }
        if let Some(cm) = current.project.markers.get(id) {
            let changed = normal::marker_view(cm) != normal::marker_view(bm);
            if changed {
                ctx.conflicts.push(Conflict {
                    id: id.clone(),
                    field: "marker".into(),
                    file_value: None,
                    editor_value: Some(cm.to_json()),
                    kept: ctx.prefer,
                    message: format!("marker {id} was removed in the file but changed in the editor"),
                    group: None,
                });
            }
            if !changed || ctx.prefer == Prefer::File {
                m.project.markers.remove(id);
            }
        }
    }
}

/// Inserts ids missing from `list` after their predecessor in `order` (or at the front).
fn insert_after_predecessors(list: &mut Vec<String>, order: &[String], missing: &[String]) {
    for (pos, id) in order.iter().enumerate().filter(|(_, i)| missing.contains(i)) {
        let pred = order[..pos].iter().rev().find(|p| list.contains(p));
        let at = pred.and_then(|p| list.iter().position(|x| x == p)).map_or(0, |i| i + 1);
        list.insert(at, id.clone());
    }
}

/// Merges a file model (printed from `base`) onto `current`.
pub fn merge(base: &Document, current: &Document, file: &FileModel, prefer: Prefer, now_ms: i64) -> Merged {
    merge_rebased(base, current, file, prefer, now_ms, &[])
}

/// [`merge`] after ripple edits: `ripples` are the ripples committed between the base and the current revision,
/// oldest first. The start and end of every item the file changed that also exists in the base pass through their
/// time maps first, so the item lands where the author of the file meant it relative to its neighbours. Items the
/// file did not change and items the file adds keep their times.
pub fn merge_rebased(
    base: &Document,
    current: &Document,
    file: &FileModel,
    prefer: Prefer,
    now_ms: i64,
    ripples: &[Ripple],
) -> Merged {
    let mut ctx = Ctx { prefer, conflicts: Vec::new(), ripples };
    let mut m = current.clone();
    let mut positions = BTreeMap::new();
    let mut seed = (now_ms as u64) ^ 0x9e37_79b9_7f4a_7c15 ^ (current.project.rev as u64);

    // New media registered by path.
    for nm in &file.new_media {
        if !m.project.media.contains_key(&nm.id) {
            let (mj, ej) = new_media_json(nm, now_ms);
            // `new_media_json` builds both from scratch, so they always read back.
            if let (Ok(media), Ok(entry)) = (MediaItem::from_json(&mj, "media"), RegistryEntry::from_json(&ej, "entry"))
            {
                m.project.media.insert(nm.id.clone(), Arc::new(media));
                m.registry.insert(nm.id.clone(), entry);
            }
        }
    }

    // Aspect ratio.
    if let Some(fa) = file.aspect.as_ref().filter(|fa| **fa != base.project.aspect_ratio) {
        let b = Some(Value::String(base.project.aspect_ratio.clone()));
        let c = Some(Value::String(current.project.aspect_ratio.clone()));
        if let Some(Some(Value::String(v))) = ctx.decide("timeline", "aspect", b, Some(Value::String(fa.clone())), c) {
            m.project.aspect_ratio = v;
        }
    }

    // Frame rate: compared as effective values, so an absent `fps` and `fps={30}` are the same.
    let fps_of = |d: &Document| normal::canon(&Value::from(d.fps()));
    let file_fps = file.fps.clone().unwrap_or_else(|| Value::from(schema::DEFAULT_FPS));
    let file_fps = normal::canon(&file_fps);
    if file_fps != fps_of(base)
        && let Some(Some(v)) = ctx.decide("timeline", "fps", Some(fps_of(base)), Some(file_fps), Some(fps_of(current)))
    {
        if schema::project_field("fps").is_some_and(|f| schema::is_default(f, &v)) {
            m.project.extra.shift_remove("fps");
        } else {
            m.project.extra.insert("fps".into(), v);
        }
    }

    // Tracks: ids for new tracks, field merge, removals, then order.
    let taken_track = |id: &str| {
        base.track(id).is_some()
            || current.track(id).is_some()
            || file.tracks.iter().any(|t| t.id.as_deref() == Some(id))
    };
    let mut file_track_ids: Vec<String> = Vec::new();
    for ft in &file.tracks {
        // A new track the editor already holds identically (same file applied twice) keeps that track's id.
        let already = || {
            current.project.tracks.iter().find(|ct| {
                base.track(&ct.id).is_none()
                    && !file_track_ids.contains(&ct.id)
                    && track_view(ct) == file_track_view(ft)
            })
        };
        let id = match &ft.id {
            Some(id) if base.track(id).is_some() => id.clone(),
            Some(id) if current.track(id).is_none() => id.clone(),
            _ => match already() {
                Some(ct) => ct.id.clone(),
                None => fresh_id("t_", &taken_track, &mut seed),
            },
        };
        positions.insert(id.clone(), ft.pos);
        file_track_ids.push(id);
    }
    for (ft, id) in file.tracks.iter().zip(&file_track_ids) {
        let fv = file_track_view(ft);
        match base.track(id) {
            Some(bt) => {
                let bv = track_view(bt);
                let Some(ci) = m.project.tracks.iter().position(|t| &t.id == id) else {
                    // Removed in the editor, edited in the file?
                    if bv != fv {
                        ctx.conflicts.push(Conflict {
                            id: id.clone(),
                            field: "track".into(),
                            file_value: None,
                            editor_value: None,
                            kept: prefer,
                            message: format!("track {id} was edited in the file but removed in the editor"),
                            group: None,
                        });
                        if prefer == Prefer::File {
                            m.project.tracks.push(Track {
                                id: id.clone(),
                                name: ft.name.clone(),
                                order: 0,
                                kind: ft.kind.clone(),
                                fields: ft.fields.clone(),
                            });
                        }
                    }
                    continue;
                };
                let cv = track_view(&m.project.tracks[ci]);
                let keys: BTreeSet<&String> = bv.keys().chain(fv.keys()).collect();
                for k in keys {
                    if bv.get(k) != fv.get(k)
                        && let Some(new) = ctx.decide(id, k, bv.get(k).cloned(), fv.get(k).cloned(), cv.get(k).cloned())
                    {
                        set_track_field(&mut m.project.tracks[ci], k, new);
                    }
                }
            }
            None => {
                if m.track(id).is_none() {
                    m.project.tracks.push(Track {
                        id: id.clone(),
                        name: ft.name.clone(),
                        order: 0,
                        kind: ft.kind.clone(),
                        fields: ft.fields.clone(),
                    });
                }
            }
        }
    }
    for bt in &base.project.tracks {
        if file_track_ids.contains(&bt.id) {
            continue;
        }
        if let Some(ci) = m.project.tracks.iter().position(|t| t.id == bt.id) {
            let changed = track_view(&m.project.tracks[ci]) != track_view(bt);
            if changed {
                ctx.conflicts.push(Conflict {
                    id: bt.id.clone(),
                    field: "track".into(),
                    file_value: None,
                    editor_value: None,
                    kept: prefer,
                    message: format!("track {} was removed in the file but changed in the editor", bt.id),
                    group: None,
                });
            }
            if !changed || prefer == Prefer::File {
                m.project.tracks.remove(ci);
            }
        }
    }
    // Order.
    let present: BTreeSet<String> = m.project.tracks.iter().map(|t| t.id.clone()).collect();
    let b_order: Vec<String> = base.project.tracks.iter().map(|t| t.id.clone()).collect();
    let c_order: Vec<String> = current.project.tracks.iter().map(|t| t.id.clone()).collect();
    let common_bf: Vec<&String> = b_order.iter().filter(|i| file_track_ids.contains(i)).collect();
    let f_common: Vec<&String> = file_track_ids.iter().filter(|i| b_order.contains(i)).collect();
    let common_bc: Vec<&String> = b_order.iter().filter(|i| c_order.contains(i)).collect();
    let c_common: Vec<&String> = c_order.iter().filter(|i| b_order.contains(i)).collect();
    let file_changed = common_bf != f_common;
    let editor_changed = common_bc != c_common;
    if file_changed
        && editor_changed
        && f_common != c_common.iter().filter(|i| file_track_ids.contains(i)).copied().collect::<Vec<_>>()
    {
        ctx.conflicts.push(Conflict {
            id: "timeline".into(),
            field: "track order".into(),
            file_value: Some(file_track_ids.clone().into()),
            editor_value: Some(c_order.clone().into()),
            kept: prefer,
            message: "the track order was changed both in the file and in the editor".into(),
            group: None,
        });
    }
    let mut order: Vec<String>;
    if file_changed && (!editor_changed || prefer == Prefer::File) {
        order = file_track_ids.iter().filter(|i| present.contains(*i)).cloned().collect();
        let missing: Vec<String> =
            c_order.iter().filter(|i| present.contains(*i) && !order.contains(i)).cloned().collect();
        insert_after_predecessors(&mut order, &c_order, &missing);
    } else {
        order = c_order.iter().filter(|i| present.contains(*i)).cloned().collect();
        let missing: Vec<String> =
            file_track_ids.iter().filter(|i| present.contains(*i) && !order.contains(i)).cloned().collect();
        insert_after_predecessors(&mut order, &file_track_ids, &missing);
    }
    for id in &present {
        if !order.contains(id) {
            order.push(id.clone());
        }
    }
    // `order` lists every present track exactly once.
    let rank: std::collections::HashMap<&str, usize> =
        order.iter().enumerate().map(|(i, id)| (id.as_str(), i)).collect();
    m.project.tracks.sort_by_key(|t| rank.get(t.id.as_str()).copied().unwrap_or(usize::MAX));
    for (i, t) in m.project.tracks.iter_mut().enumerate() {
        t.order = i as u32;
    }

    // Items.
    let taken_item = |id: &str| {
        base.project.items.contains_key(id)
            || current.project.items.contains_key(id)
            || file.items.iter().any(|i| i.id.as_deref() == Some(id))
    };
    let mut seen = BTreeSet::new();
    let mut new_ids = Vec::new();
    let mut claimed_existing: BTreeSet<String> = BTreeSet::new();
    for fi in &file.items {
        let track_id = &file_track_ids[fi.track];
        let fv = file_item_view(fi, track_id);
        match fi.id.as_ref().filter(|id| base.project.items.contains_key(*id)) {
            Some(id) => {
                seen.insert(id.clone());
                positions.insert(id.clone(), fi.pos);
                let bi = &base.project.items[id];
                // Compared as the kind the file gives the item (the same kind unless the file changes it).
                let mut bv = item_view_as(bi, &fi.kind);
                let mut ch = changes(&fi.kind, &bv, &fv);
                if ch.is_empty() {
                    continue;
                }
                let mut fv = fv;
                if !ripples.is_empty() {
                    ctx.rebase_views(&mut bv, &mut fv, &bi.track_id);
                    ch = changes(&fi.kind, &bv, &fv);
                }
                match m.project.items.get(id).cloned() {
                    None => {
                        ctx.conflicts.push(Conflict {
                            id: id.clone(),
                            field: "item".into(),
                            file_value: Some(Value::Object(fv.clone())),
                            editor_value: None,
                            kept: prefer,
                            message: format!("item {id} was edited in the file but removed in the editor"),
                            group: ctx.group(id),
                        });
                        if prefer == Prefer::File {
                            let item = Item {
                                id: id.clone(),
                                track_id: track_id.clone(),
                                kind: fi.kind.clone(),
                                start: fi.start,
                                end: fi.end,
                                fields: fi.fields.clone(),
                            };
                            m.project.items.insert(id.clone(), Arc::new(item));
                        }
                    }
                    Some(ci) => {
                        let cv = item_view_as(&ci, &fi.kind);
                        let mut item = (*ci).clone();
                        for (p, new) in ctx.decide_fields(id, ch, &bv, &cv) {
                            set_path(&mut item, &p, new);
                        }
                        if item != *ci {
                            m.project.items.insert(id.clone(), Arc::new(item));
                        }
                    }
                }
            }
            None => {
                // A new item. If the editor already holds an identical item added since the base (the same file
                // applied twice), it is already applied.
                let same = current.project.items.iter().find(|(cid, ci)| {
                    !base.project.items.contains_key(*cid) && !claimed_existing.contains(*cid) && item_view(ci) == fv
                });
                if let Some((cid, _)) = same {
                    claimed_existing.insert(cid.clone());
                    positions.insert(cid.clone(), fi.pos);
                    continue;
                }
                let id = match &fi.id {
                    Some(id) if !current.project.items.contains_key(id) && !new_ids.contains(id) => id.clone(),
                    _ => fresh_id("i_", &|x: &str| taken_item(x) || new_ids.iter().any(|n| n == x), &mut seed),
                };
                positions.insert(id.clone(), fi.pos);
                new_ids.push(id.clone());
                let item = Item {
                    id: id.clone(),
                    track_id: track_id.clone(),
                    kind: fi.kind.clone(),
                    start: fi.start,
                    end: fi.end,
                    fields: fi.fields.clone(),
                };
                m.project.items.insert(id, Arc::new(item));
            }
        }
    }
    let mut removed = Vec::new();
    for (id, bi) in &base.project.items {
        if seen.contains(id) {
            continue;
        }
        if let Some(ci) = current.project.items.get(id) {
            let changed = item_view(ci) != item_view(bi);
            if changed {
                ctx.conflicts.push(Conflict {
                    id: id.clone(),
                    field: "item".into(),
                    file_value: None,
                    editor_value: Some(ci.to_json()),
                    kept: prefer,
                    message: format!("item {id} was removed in the file but changed in the editor"),
                    group: ctx.group(id),
                });
            }
            if !changed || prefer == Prefer::File {
                m.project.items.remove(id);
                removed.push(Removed { id: id.clone(), name: ci.name().to_string() });
            }
        }
    }
    merge_markers(&mut ctx, base, current, file, &mut m, &mut positions, &mut seed);
    Merged { target: m, conflicts: ctx.conflicts, removed, positions, new_ids }
}
