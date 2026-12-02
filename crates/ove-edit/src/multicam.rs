//! Multicam planners (add-timelines-nesting-and-multicam D5, D6): make a multicam group from media, switch the angle
//! (or the audio members) of program items over a range, and read the program cut.
//!
//! A group is a timeline of kind `multicam`; each track is one member (role angle, mic or both, and a label) and the
//! members' item positions are their sync. A program item (`multicam`) shows one angle member at the item's range and
//! in point. A switch splits program items at the range edges and changes one field inside the range, so the diff is
//! small and timing never changes. Pieces a switch splits off carry `seam` (the item they came from); a later switch
//! joins a piece back into its neighbour only when it is that seam and both are equal in every other field, so a
//! switch followed by the opposite switch gives back the original items.

use std::collections::BTreeSet;

use serde::Serialize;
use serde_json::{Map, Value, json};

use ove_core::model::{Document, Item};
use ove_core::ops::Op;
use ove_core::schema::MAIN_TIMELINE;
use ove_core::time::{Micros, micros_to_json, snap_to_frame};

use crate::timelines::{TimelinePlan, finish, fresh_timeline_id};
use crate::{Plan, Refusal};

/// One member of a new group: a media item, its kind (video or audio), whether it has sound, its duration and its
/// label.
#[derive(Debug, Clone)]
pub struct Member {
    pub media: String,
    pub video: bool,
    pub sound: bool,
    pub duration: Micros,
    pub label: String,
}

impl Member {
    /// A member from a media item of the document (`None` when it is not video or audio).
    pub fn of(doc: &Document, media: &str) -> Option<Member> {
        let m = doc.project.media.get(media)?;
        let d = m.data()?;
        let kind = d.get("type").and_then(Value::as_str)?;
        if !matches!(kind, "video" | "audio") {
            return None;
        }
        let video = kind == "video";
        let sound = !video || d.get("hasAudio").and_then(Value::as_bool).unwrap_or(true);
        let duration = d.get("duration").and_then(ove_core::time::json_to_micros).filter(|d| *d > 0)?;
        let label = m
            .fields
            .get("name")
            .and_then(Value::as_str)
            .map(str::to_string)
            .or_else(|| m.file_name().map(|f| f.rsplit_once('.').map_or(f, |(s, _)| s).to_string()))
            .unwrap_or_else(|| media.to_string());
        Some(Member { media: media.into(), video, sound, duration, label })
    }

    pub fn role(&self) -> &'static str {
        match (self.video, self.sound) {
            (true, true) => "both",
            (true, false) => "angle",
            _ => "mic",
        }
    }
}

/// A new multicam group: the timeline, one member track per media item (`<group>_m1`, `_m2`, …) and one item per
/// member at time 0 (`<group>_i1`, …), before sync. With `program`, a program item showing the first angle (and
/// playing the mics, if any) is added at the end of the main timeline on a new top track.
pub fn create_group(doc: &Document, name: &str, members: &[Member], program: bool) -> Result<TimelinePlan, Refusal> {
    if members.len() < 2 {
        return Err(Refusal::new(
            "multicam.members",
            vec![],
            "a multicam group needs at least two video or audio files",
        ));
    }
    if !members.iter().any(|m| m.video) {
        return Err(Refusal::new("multicam.members", vec![], "a multicam group needs at least one video file"));
    }
    let tl = fresh_timeline_id(doc, name);
    let mut ops = vec![Op::AddTimeline {
        timeline: json!({"id": tl, "name": name, "kind": "multicam", "aspectRatio": doc.project.aspect_ratio,
            "fps": doc.fps()}),
    }];
    let taken = |id: &str| doc.track(id).is_some() || doc.item(id).is_some();
    let fresh = |base: String| {
        (1..).map(|k| if k == 1 { base.clone() } else { format!("{base}_{k}") }).find(|x| !taken(x)).unwrap_or_default()
    };
    let mut tracks = Vec::new();
    for (k, m) in members.iter().enumerate() {
        let t = fresh(format!("{tl}_m{}", k + 1));
        let i = fresh(format!("{tl}_i{}", k + 1));
        ops.push(Op::AddTrack {
            track: json!({"id": t, "name": m.label, "order": doc.project.tracks.len() + k,
                "type": if m.video { "video" } else { "audio" }, "timelineId": tl, "role": m.role(), "label": m.label}),
        });
        ops.push(Op::AddItem {
            item: json!({"id": i, "trackId": t, "type": if m.video { "video" } else { "audio" }, "startTime": 0,
                "endTime": micros_to_json(m.duration), "mediaItemId": m.media}),
        });
        tracks.push((t, i, m));
    }
    let mut touched: Vec<String> = tracks.iter().map(|(_, i, _)| i.clone()).collect();
    if program {
        let angle = tracks.iter().find(|(_, _, m)| m.video).map(|(t, _, _)| t.clone()).unwrap_or_default();
        let mics: Vec<&String> = tracks.iter().filter(|(_, _, m)| m.role() == "mic").map(|(t, _, _)| t).collect();
        let len = members.iter().map(|m| m.duration).max().unwrap_or(0);
        let at = doc.duration();
        let ptrack = fresh(format!("{tl}_program"));
        ops.push(Op::AddTrack { track: json!({"id": ptrack, "name": name, "order": 0, "type": "video"}) });
        let pid = fresh(format!("{tl}_p1"));
        let mut item = json!({"id": pid, "trackId": ptrack, "type": "multicam", "startTime": micros_to_json(at),
            "endTime": micros_to_json(at + len), "name": name, "timeline": tl, "angle": angle});
        if !mics.is_empty() {
            item["audio"] = json!(mics);
        }
        ops.push(Op::AddItem { item });
        touched.push(pid);
    }
    let plan = finish(doc, ops, format!("New multicam group {name}"), touched)?;
    Ok(TimelinePlan { plan, timeline: tl, nest: None, warnings: vec![] })
}

/// What a switch changes inside its range.
#[derive(Debug, Clone, Default)]
pub struct Switch {
    /// Program items to switch (default: every multicam item overlapping the range in `timeline`).
    pub items: Vec<String>,
    /// The timeline whose program items switch when `items` is empty (default the main timeline).
    pub timeline: Option<String>,
    pub from: Micros,
    /// End of the range; `None` switches to the end of the program item under `from`.
    pub to: Option<Micros>,
    /// New angle member (track id or label).
    pub angle: Option<String>,
    /// New audio members (track ids or labels).
    pub audio: Option<Vec<String>>,
}

/// A member track of a group by id or label.
fn member(doc: &Document, group: &str, name: &str) -> Option<String> {
    let tracks = doc.timeline_tracks(group);
    tracks
        .iter()
        .find(|t| t.id == name)
        .or_else(|| tracks.iter().find(|t| t.label() == name))
        .or_else(|| {
            name.parse::<usize>()
                .ok()
                .filter(|n| *n >= 1)
                .and_then(|n| tracks.iter().filter(|t| matches!(t.role(), "angle" | "both")).nth(n - 1))
        })
        .map(|t| t.id.clone())
}

/// The time in the group of program time `t` for a program item.
fn group_time(it: &Item, t: Micros) -> Micros {
    t - it.start + it.time_field("trimStart")
}

/// Parts of `[a, b)` (group time) that no item on `track` covers.
fn gaps(doc: &Document, track: &str, a: Micros, b: Micros) -> Vec<(Micros, Micros)> {
    let mut out = Vec::new();
    let mut at = a;
    for it in doc.items_on_track(track) {
        if it.end <= at || it.is_pending() {
            continue;
        }
        if it.start >= b {
            break;
        }
        if it.start > at {
            out.push((at, it.start.min(b)));
        }
        at = at.max(it.end);
        if at >= b {
            break;
        }
    }
    if at < b {
        out.push((at, b));
    }
    out
}

fn secs(us: Micros) -> f64 {
    us as f64 / 1e6
}

/// Fields that make two program pieces the same apart from where they sit.
fn same_but_place(a: &Item, b: &Item) -> bool {
    let strip = |i: &Item| {
        let mut f = i.fields.clone();
        for k in ["trimStart", "trimEnd", "seam"] {
            f.shift_remove(k);
        }
        (i.track_id.clone(), i.kind.clone(), f)
    };
    strip(a) == strip(b)
}

/// Switches the angle and/or audio members of program items over `[from, to)` as one revision. Refused with
/// `multicam.noCoverage` (and the uncovered program times) when the new angle has no media somewhere in the range.
pub fn switch(doc: &Document, req: &Switch) -> Result<Plan, Refusal> {
    if req.angle.is_none() && req.audio.is_none() {
        return Err(Refusal::new("argument.missing", vec![], "give the angle or the audio members to switch to"));
    }
    let timeline = req.timeline.clone().unwrap_or_else(|| MAIN_TIMELINE.into());
    let fps = doc.timeline_fps(&timeline);
    let from = snap_to_frame(req.from.max(0), fps);
    let programs: Vec<&Item> = if req.items.is_empty() {
        let mut v: Vec<&Item> = doc.timeline_items(&timeline).into_iter().filter(|i| i.kind == "multicam").collect();
        v.sort_by(|a, b| (a.start, &a.id).cmp(&(b.start, &b.id)));
        v
    } else {
        let mut v = Vec::new();
        for id in &req.items {
            match doc.item(id) {
                Some(i) if i.kind == "multicam" => v.push(i),
                _ => {
                    return Err(Refusal::new(
                        "multicam.program",
                        vec![id.clone()],
                        format!("{id} is not a multicam program item"),
                    ));
                }
            }
        }
        v
    };
    let to = match req.to {
        Some(t) => snap_to_frame(t, fps),
        None => programs.iter().find(|i| i.start <= from && from < i.end).map(|i| i.end).ok_or_else(|| {
            Refusal::new("multicam.program", vec![], format!("no program item at {:.3}s", secs(from)))
        })?,
    };
    if to <= from {
        return Err(Refusal::new("argument.invalid", vec![], "the range must end after it starts"));
    }
    let hit: Vec<&Item> = programs.into_iter().filter(|i| i.start < to && i.end > from).collect();
    if hit.is_empty() {
        return Err(Refusal::new("multicam.program", vec![], "no program item overlaps the range"));
    }
    let locked = |t: &str| doc.track(t).and_then(|t| t.fields.get("locked")).and_then(Value::as_bool) == Some(true);
    if let Some(l) = hit.iter().find(|i| locked(&i.track_id)) {
        return Err(Refusal::new("item.locked", vec![l.id.clone()], format!("item {} is on a locked track", l.id)));
    }
    // New values and coverage, per program item.
    let mut changes: Vec<(String, Map<String, Value>)> = Vec::new();
    for it in &hit {
        let group = it.fields.get("timeline").and_then(Value::as_str).unwrap_or_default().to_string();
        let mut set = Map::new();
        if let Some(a) = &req.angle {
            let t = member(doc, &group, a).ok_or_else(|| {
                Refusal::new("multicam.angle.exists", vec![it.id.clone()], format!("{group} has no member \"{a}\""))
            })?;
            let (a0, b0) = (group_time(it, from.max(it.start)), group_time(it, to.min(it.end)));
            let holes = gaps(doc, &t, a0, b0);
            if !holes.is_empty() {
                let shift = it.start - it.time_field("trimStart");
                let times: Vec<String> =
                    holes.iter().map(|(a, b)| format!("{:.3}s–{:.3}s", secs(a + shift), secs(b + shift))).collect();
                return Err(Refusal::new(
                    "multicam.noCoverage",
                    vec![it.id.clone()],
                    format!(
                        "angle {} has no footage at {}",
                        doc.track(&t).map_or(t.as_str(), |x| x.label()),
                        times.join(", ")
                    ),
                ));
            }
            set.insert("angle".into(), Value::String(t));
        }
        if let Some(list) = &req.audio {
            let mut ids = Vec::new();
            for a in list {
                ids.push(Value::String(member(doc, &group, a).ok_or_else(|| {
                    Refusal::new("multicam.audio.exists", vec![it.id.clone()], format!("{group} has no member \"{a}\""))
                })?));
            }
            set.insert("audio".into(), Value::Array(ids));
        }
        changes.push((it.id.clone(), set));
    }
    // Split at the range edges, change the inside, then join pieces back at the planner's own seams.
    let mut work = doc.clone();
    let mut touched: BTreeSet<String> = BTreeSet::new();
    let taken = |w: &Document, id: &str| w.item(id).is_some();
    for (id, set) in &changes {
        let mut inside = id.clone();
        let it = work.item(id).cloned().unwrap_or_else(|| unreachable_item(id));
        let root = it.fields.get("seam").and_then(Value::as_str).unwrap_or(&it.id).to_string();
        for cut in [from, to] {
            let cur = work.item(&inside).cloned().unwrap_or_else(|| unreachable_item(&inside));
            if cut <= cur.start || cut >= cur.end {
                continue;
            }
            let right = (2..).map(|k| format!("{root}~{k}")).find(|x| !taken(&work, x)).unwrap_or_default();
            let mut r = cur.clone();
            r.id = right.clone();
            r.start = cut;
            r.fields.insert("trimStart".into(), micros_to_json(cur.time_field("trimStart") + (cut - cur.start)));
            r.fields.insert("seam".into(), Value::String(root.clone()));
            let mut l = cur.clone();
            l.end = cut;
            l.fields.shift_remove("trimEnd");
            put(&mut work, l);
            put(&mut work, r);
            touched.insert(right.clone());
            if cut == from {
                inside = right;
            }
        }
        let mut piece = work.item(&inside).cloned().unwrap_or_else(|| unreachable_item(&inside));
        for (k, v) in set {
            piece.fields.insert(k.clone(), v.clone());
        }
        put(&mut work, piece);
        touched.insert(inside);
    }
    // Joins: walk each touched track in order; merge a piece into its left neighbour when it is that neighbour's
    // seam (or a sibling piece of the same seam) and they are contiguous and equal.
    let tracks: BTreeSet<String> = hit.iter().map(|i| i.track_id.clone()).collect();
    for t in &tracks {
        loop {
            let items: Vec<Item> = work.items_on_track(t).into_iter().cloned().collect();
            let pair = items.windows(2).find_map(|w| {
                let (a, b) = (&w[0], &w[1]);
                let root_a = a.fields.get("seam").and_then(Value::as_str).unwrap_or(&a.id);
                let b_seam = b.fields.get("seam").and_then(Value::as_str);
                let joinable = a.kind == "multicam"
                    && b.kind == "multicam"
                    && b_seam == Some(root_a)
                    && a.end == b.start
                    && b.time_field("trimStart") == a.time_field("trimStart") + (a.end - a.start)
                    && same_but_place(a, b);
                joinable.then(|| (a.clone(), b.clone()))
            });
            let Some((mut a, b)) = pair else { break };
            a.end = b.end;
            match b.fields.get("trimEnd") {
                Some(v) => a.fields.insert("trimEnd".into(), v.clone()),
                None => a.fields.shift_remove("trimEnd"),
            };
            work.project.items.remove(&b.id);
            touched.insert(a.id.clone());
            touched.insert(b.id.clone());
            put(&mut work, a);
        }
    }
    let ops = ove_core::diff::diff_documents(doc, &work);
    let what = match (&req.angle, &req.audio) {
        (Some(a), None) => format!("angle {a}"),
        (None, Some(l)) => format!("audio {}", l.join(", ")),
        (Some(a), Some(l)) => format!("angle {a}, audio {}", l.join(", ")),
        (None, None) => String::new(),
    };
    let summary = format!("Switch to {what} from {:.3}s to {:.3}s", secs(from), secs(to));
    finish(doc, ops, summary, touched.into_iter().collect())
}

fn put(doc: &mut Document, it: Item) {
    doc.project.items.insert(it.id.clone(), std::sync::Arc::new(it));
}

/// An empty item for an id the planner just looked up (never reached: ids come from the document).
fn unreachable_item(id: &str) -> Item {
    Item { id: id.into(), track_id: String::new(), kind: String::new(), start: 0, end: 0, fields: Map::new() }
}

/// One range of the program cut.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CutRange {
    pub item: String,
    pub start: f64,
    pub end: f64,
    pub group: String,
    pub angle: String,
    pub angle_label: String,
    pub audio: Vec<String>,
    pub audio_labels: Vec<String>,
}

/// The program cut of a timeline: every multicam program item in time order with its angle and audio members.
pub fn program_cut(doc: &Document, timeline: &str) -> Vec<CutRange> {
    let mut items: Vec<&Item> = doc.timeline_items(timeline).into_iter().filter(|i| i.kind == "multicam").collect();
    items.sort_by(|a, b| (a.start, &a.track_id, &a.id).cmp(&(b.start, &b.track_id, &b.id)));
    let label = |id: &str| doc.track(id).map_or_else(|| id.to_string(), |t| t.label().to_string());
    items
        .into_iter()
        .map(|i| {
            let angle = i.fields.get("angle").and_then(Value::as_str).unwrap_or_default().to_string();
            let audio: Vec<String> = match i.fields.get("audio").and_then(Value::as_array) {
                Some(a) if !a.is_empty() => a.iter().filter_map(Value::as_str).map(str::to_string).collect(),
                _ => vec![angle.clone()],
            };
            CutRange {
                item: i.id.clone(),
                start: secs(i.start),
                end: secs(i.end),
                group: i.fields.get("timeline").and_then(Value::as_str).unwrap_or_default().to_string(),
                angle_label: label(&angle),
                audio_labels: audio.iter().map(|a| label(a)).collect(),
                angle,
                audio,
            }
        })
        .collect()
}
