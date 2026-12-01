//! Timelines in a project (add-timelines-nesting-and-multicam D1, D2): lookups, the view of one timeline as a
//! document of its own, and splicing an edited view back so that nothing outside that timeline changes.
//!
//! A view holds only the timeline's tracks (renumbered from 0, without `timelineId`) and their items, takes the
//! timeline's aspect ratio and frame rate as the project's, and keeps media, registry and the timeline map. The main
//! timeline's view also keeps the markers. A project with only the main timeline is its own view.

use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;

use serde_json::Value;

use crate::model::{Document, Item, Timeline, Track};
use crate::schema::{self, MAIN_TIMELINE};
use crate::time::Micros;

impl Document {
    /// True when the project has only the main timeline with its default name and kind (nothing to write).
    pub fn has_only_plain_main(&self) -> bool {
        let t = &self.project.timelines;
        t.len() == 1 && t.get(MAIN_TIMELINE).is_some_and(|m| **m == Timeline::main())
    }

    /// True when the project has a single timeline, so every track and item belongs to the main timeline.
    pub fn has_one_timeline(&self) -> bool {
        self.project.timelines.len() <= 1
    }

    pub fn timeline(&self, id: &str) -> Option<&Timeline> {
        self.project.timelines.get(id).map(|a| a.as_ref())
    }

    /// Timelines in display order: the main timeline first, then by id.
    pub fn timelines_in_order(&self) -> Vec<&Timeline> {
        let mut v: Vec<&Timeline> = self.project.timelines.values().map(|a| a.as_ref()).collect();
        v.sort_by(|a, b| (!a.is_main(), &a.id).cmp(&(!b.is_main(), &b.id)));
        v
    }

    /// A timeline's display name (`Main` for an unnamed main timeline, else the id when unnamed).
    pub fn timeline_name(&self, id: &str) -> String {
        match self.timeline(id) {
            Some(t) if !t.name.is_empty() => t.name.clone(),
            Some(t) if t.is_main() => schema::MAIN_TIMELINE_NAME.into(),
            _ => id.to_string(),
        }
    }

    /// A timeline's aspect ratio: its own, else the project's (always the project's for the main timeline).
    pub fn timeline_aspect(&self, id: &str) -> String {
        if id != MAIN_TIMELINE
            && let Some(a) = self.timeline(id).and_then(|t| t.fields.get("aspectRatio")).and_then(Value::as_str)
        {
            return a.to_string();
        }
        self.project.aspect_ratio.clone()
    }

    /// A timeline's frame rate: its own, else the project's (always the project's for the main timeline).
    pub fn timeline_fps(&self, id: &str) -> f64 {
        if id != MAIN_TIMELINE
            && let Some(f) = self
                .timeline(id)
                .and_then(|t| t.fields.get("fps"))
                .and_then(Value::as_f64)
                .filter(|f| f.is_finite() && (1.0..=240.0).contains(f))
        {
            return f;
        }
        self.fps()
    }

    /// The timeline a track belongs to (`None` when the track does not exist).
    pub fn track_timeline(&self, track_id: &str) -> Option<&str> {
        self.track(track_id).map(Track::timeline_id)
    }

    /// The timeline an item belongs to, through its track.
    pub fn item_timeline(&self, item_id: &str) -> Option<&str> {
        self.item(item_id).and_then(|i| self.track_timeline(&i.track_id))
    }

    /// A timeline's tracks, top first.
    pub fn timeline_tracks(&self, id: &str) -> Vec<&Track> {
        self.project.tracks.iter().filter(|t| t.timeline_id() == id).collect()
    }

    /// A timeline's items in no particular order.
    pub fn timeline_items(&self, id: &str) -> Vec<&Item> {
        if self.has_one_timeline() {
            return if id == MAIN_TIMELINE {
                self.project.items.values().map(|a| a.as_ref()).collect()
            } else {
                vec![]
            };
        }
        let tracks: BTreeSet<&str> = self.timeline_tracks(id).iter().map(|t| t.id.as_str()).collect();
        self.project.items.values().map(|a| a.as_ref()).filter(|i| tracks.contains(i.track_id.as_str())).collect()
    }

    /// Duration of a timeline: the latest end of its items.
    pub fn timeline_duration(&self, id: &str) -> Micros {
        if self.has_one_timeline() {
            return if id == MAIN_TIMELINE { self.project.items.values().map(|i| i.end).max().unwrap_or(0) } else { 0 };
        }
        self.timeline_items(id).iter().map(|i| i.end).max().unwrap_or(0)
    }

    /// The view of one timeline as a document of its own (see the module documentation). An unknown timeline gives
    /// a view with no tracks.
    pub fn timeline_view(&self, id: &str) -> Document {
        if id == MAIN_TIMELINE && self.has_one_timeline() {
            return self.clone();
        }
        let mut v = self.clone();
        let tracks: Vec<Track> = self
            .project
            .tracks
            .iter()
            .filter(|t| t.timeline_id() == id)
            .enumerate()
            .map(|(n, t)| {
                let mut t = t.clone();
                t.order = n as u32;
                t.fields.shift_remove("timelineId");
                t
            })
            .collect();
        let ids: BTreeSet<&str> = tracks.iter().map(|t| t.id.as_str()).collect();
        v.project.items = self
            .project
            .items
            .iter()
            .filter(|(_, i)| ids.contains(i.track_id.as_str()))
            .map(|(k, i)| (k.clone(), i.clone()))
            .collect();
        v.project.tracks = tracks;
        if id != MAIN_TIMELINE {
            v.project.markers = imbl::OrdMap::new();
            v.project.aspect_ratio = self.timeline_aspect(id);
            let fps = self.timeline_fps(id);
            if fps == schema::DEFAULT_FPS {
                v.project.extra.shift_remove("fps");
            } else {
                v.project.extra.insert("fps".into(), fps_value(fps));
            }
        }
        v
    }

    /// Ids in `view` (an edited view of timeline `id`) that belong to another timeline of this document: items and
    /// tracks. Splicing such a view would move them, so callers resolve them first.
    pub fn foreign_ids(&self, id: &str, view: &Document) -> (Vec<String>, Vec<String>) {
        let items =
            view.project.items.keys().filter(|k| self.item_timeline(k).is_some_and(|t| t != id)).cloned().collect();
        let tracks = view
            .project
            .tracks
            .iter()
            .filter(|t| self.track_timeline(&t.id).is_some_and(|tl| tl != id))
            .map(|t| t.id.clone())
            .collect();
        (items, tracks)
    }

    /// This document with timeline `id`'s tracks, items, aspect ratio and frame rate (and, for the main timeline,
    /// markers and project fields) replaced by those of `view`; media and registry entries come from `view` (a view
    /// only adds them). Other timelines' tracks keep their relative order and their items are untouched. Ids in
    /// `view` that belong to another timeline (see [`Document::foreign_ids`]) must be resolved first.
    pub fn splice_timeline(&self, id: &str, view: &Document) -> Document {
        if id == MAIN_TIMELINE && self.has_one_timeline() {
            let mut out = view.clone();
            out.project.timelines = self.project.timelines.clone();
            return out;
        }
        let mut out = self.clone();
        let p = &mut out.project;
        // Tracks.
        let old_ids: Vec<&str> = self.timeline_tracks(id).iter().map(|t| t.id.as_str()).collect();
        let new_ids: Vec<&str> = view.project.tracks.iter().map(|t| t.id.as_str()).collect();
        let restore = |t: &Track| {
            let mut t = t.clone();
            t.fields.shift_remove("timelineId");
            match self.track(&t.id).and_then(|c| c.fields.get("timelineId")) {
                Some(v) => {
                    t.fields.insert("timelineId".into(), v.clone());
                }
                None if id != MAIN_TIMELINE => {
                    t.fields.insert("timelineId".into(), id.into());
                }
                None => {}
            }
            t
        };
        if old_ids == new_ids {
            let by_id: BTreeMap<&str, &Track> = view.project.tracks.iter().map(|t| (t.id.as_str(), t)).collect();
            for t in p.tracks.iter_mut() {
                if t.timeline_id() == id
                    && let Some(n) = by_id.get(t.id.as_str())
                {
                    let order = t.order;
                    *t = restore(n);
                    t.order = order;
                }
            }
        } else {
            let first = self.project.tracks.iter().position(|t| t.timeline_id() == id);
            let before = first.map_or(self.project.tracks.len(), |f| {
                self.project.tracks[..f].iter().filter(|t| t.timeline_id() != id).count()
            });
            let mut rest: Vec<Track> = self.project.tracks.iter().filter(|t| t.timeline_id() != id).cloned().collect();
            let block: Vec<Track> = view.project.tracks.iter().map(restore).collect();
            let at = before.min(rest.len());
            rest.splice(at..at, block);
            for (n, t) in rest.iter_mut().enumerate() {
                t.order = n as u32;
            }
            p.tracks = rest;
        }
        // Items.
        let old: BTreeSet<&str> = old_ids.iter().copied().collect();
        let gone: Vec<String> =
            p.items.iter().filter(|(_, i)| old.contains(i.track_id.as_str())).map(|(k, _)| k.clone()).collect();
        for k in gone {
            p.items.remove(&k);
        }
        for (k, i) in &view.project.items {
            p.items.insert(k.clone(), i.clone());
        }
        // Media the view added.
        p.media = view.project.media.clone();
        out.registry = view.registry.clone();
        // Aspect ratio and frame rate.
        if id == MAIN_TIMELINE {
            out.project.aspect_ratio = view.project.aspect_ratio.clone();
            out.project.extra = view.project.extra.clone();
            out.project.markers = view.project.markers.clone();
        } else if let Some(t) = self.timeline(id) {
            let mut t = t.clone();
            if view.project.aspect_ratio != self.timeline_aspect(id) {
                t.fields.insert("aspectRatio".into(), view.project.aspect_ratio.clone().into());
            }
            if (view.fps() - self.timeline_fps(id)).abs() > 1e-9 {
                t.fields.insert("fps".into(), fps_value(view.fps()));
            }
            out.project.timelines.insert(id.to_string(), Arc::new(t));
        }
        out
    }
}

/// A frame rate as JSON: an integer when whole.
fn fps_value(f: f64) -> Value {
    if f.fract() == 0.0 { Value::from(f as i64) } else { Value::from(f) }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ops::{Op, apply_batch};
    use serde_json::json;

    fn two_timelines() -> Document {
        let d = Document::new("p", "P", 1);
        let ops = vec![
            Op::AddTimeline { timeline: json!({"id": "tl_b", "name": "B", "aspectRatio": "9:16"}) },
            Op::AddTrack { track: json!({"id": "v1", "name": "V1", "order": 0, "type": "video"}) },
            Op::AddTrack {
                track: json!({"id": "b1", "name": "B1", "order": 1, "type": "video", "timelineId": "tl_b"}),
            },
            Op::AddTrack { track: json!({"id": "v2", "name": "V2", "order": 2, "type": "video"}) },
            Op::AddItem { item: json!({"id": "a", "trackId": "v1", "type": "text", "startTime": 0, "endTime": 2}) },
            Op::AddItem { item: json!({"id": "b", "trackId": "b1", "type": "text", "startTime": 1, "endTime": 5}) },
        ];
        apply_batch(&d, &ops).unwrap().doc
    }

    #[test]
    fn views_hold_one_timeline() {
        let d = two_timelines();
        let main = d.timeline_view(MAIN_TIMELINE);
        assert_eq!(main.project.tracks.iter().map(|t| t.id.as_str()).collect::<Vec<_>>(), ["v1", "v2"]);
        assert_eq!(main.project.items.len(), 1);
        let b = d.timeline_view("tl_b");
        assert_eq!(b.project.tracks.len(), 1);
        assert_eq!(b.project.tracks[0].order, 0);
        assert!(!b.project.tracks[0].fields.contains_key("timelineId"));
        assert_eq!(b.project.aspect_ratio, "9:16");
        assert_eq!(d.duration(), 2_000_000);
        assert_eq!(d.timeline_duration("tl_b"), 5_000_000);
    }

    #[test]
    fn splicing_an_unchanged_view_changes_nothing() {
        let d = two_timelines();
        for id in [MAIN_TIMELINE, "tl_b"] {
            assert_eq!(d.splice_timeline(id, &d.timeline_view(id)), d, "{id}");
        }
    }

    #[test]
    fn splicing_keeps_other_timelines() {
        let d = two_timelines();
        let mut v = d.timeline_view("tl_b");
        v.project.items.clear();
        v.project.tracks.insert(
            0,
            Track { id: "b0".into(), name: "B0".into(), order: 0, kind: "audio".into(), fields: Default::default() },
        );
        let s = d.splice_timeline("tl_b", &v);
        assert!(s.item("a").is_some());
        assert!(s.item("b").is_none());
        assert_eq!(s.track_timeline("b0"), Some("tl_b"));
        assert_eq!(s.timeline_view(MAIN_TIMELINE), d.timeline_view(MAIN_TIMELINE));
        assert!(crate::invariants::check_document(&s).iter().all(|i| i.severity != schema::Severity::Error));
    }
}
