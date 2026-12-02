//! Timelines in the editor (add-timelines-nesting-and-multicam tasks 2.4 and 3.4): the timelines and multicam
//! members the tab bar and the angle grid show, and the commands behind nest, flatten, new timeline and angle
//! switching. Each command is one revision through the document pipeline. Opening and switching tabs is view state
//! kept in the editor, never in the document.

use ove_core::Document;
use ove_core::model::{Item, Track};
use ove_edit::multicam::{Switch, switch};
use ove_edit::timelines;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use specta::Type;
use tauri::AppHandle;

use crate::error::{AppError, AppResult, ErrorCode};
use crate::projects::{ProjectView, edit, serial};

/// A timeline as the tab bar shows it.
#[derive(Debug, Clone, Serialize, Deserialize, Type, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct TimelineView {
    pub id: String,
    pub name: String,
    /// edit or multicam.
    pub kind: String,
    pub aspect_ratio: String,
    pub fps: f64,
    pub duration_seconds: f64,
}

/// A multicam member track: its role (angle, mic or both), its label and its number among the angles (1, 2, …).
#[derive(Debug, Clone, Serialize, Deserialize, Type, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct MemberView {
    pub role: String,
    pub label: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[specta(optional)]
    pub angle_number: Option<u32>,
}

/// The timelines of a document, main first, or `None` when it has only the main timeline.
pub fn views(d: &Document) -> Option<Vec<TimelineView>> {
    if d.has_one_timeline() {
        return None;
    }
    Some(
        d.timelines_in_order()
            .into_iter()
            .map(|t| TimelineView {
                id: t.id.clone(),
                name: d.timeline_name(&t.id),
                kind: t.kind.clone(),
                aspect_ratio: d.timeline_aspect(&t.id),
                fps: d.timeline_fps(&t.id),
                duration_seconds: d.timeline_duration(&t.id) as f64 / 1e6,
            })
            .collect(),
    )
}

/// The member view of a track of a multicam group.
pub fn member_view(d: &Document, t: &Track) -> Option<MemberView> {
    if !d.timeline(t.timeline_id()).is_some_and(|tl| tl.is_multicam()) {
        return None;
    }
    let angle_number = matches!(t.role(), "angle" | "both").then(|| {
        d.timeline_tracks(t.timeline_id())
            .iter()
            .filter(|m| matches!(m.role(), "angle" | "both"))
            .position(|m| m.id == t.id)
            .map_or(0, |n| n as u32 + 1)
    });
    Some(MemberView { role: t.role().to_string(), label: t.label().to_string(), angle_number })
}

/// The timeline a nest or multicam item shows.
pub fn nested_of(i: &Item) -> Option<String> {
    matches!(i.kind.as_str(), "nest" | "multicam")
        .then(|| i.fields.get("timeline").and_then(Value::as_str).map(str::to_string))
        .flatten()
}

fn open_doc(state: &crate::AppState) -> AppResult<Document> {
    let g = crate::projects::lock(&state.projects.open)?;
    let p = g.as_ref().ok_or_else(|| AppError::new(ErrorCode::InvalidArgument, "No project is open."))?;
    Ok(p.doc().clone())
}

fn refused(r: ove_edit::Refusal) -> AppError {
    AppError::new(ErrorCode::InvalidArgument, r.message)
}

/// Nests the items into a new timeline (one revision).
#[tauri::command]
#[specta::specta]
pub async fn timeline_nest(app: AppHandle, items: Vec<String>, name: Option<String>) -> AppResult<ProjectView> {
    serial(&app, "timeline_nest", move |app, state| {
        let doc = open_doc(state)?;
        let p = timelines::nest(&doc, &items, name.as_deref()).map_err(refused)?;
        edit(app, state, p.plan.ops, &p.plan.summary)
    })
    .await
}

/// Flattens a nest item (one revision).
#[tauri::command]
#[specta::specta]
pub async fn timeline_flatten(app: AppHandle, item: String) -> AppResult<ProjectView> {
    serial(&app, "timeline_flatten", move |app, state| {
        let doc = open_doc(state)?;
        let p = timelines::flatten(&doc, &item).map_err(refused)?;
        edit(app, state, p.plan.ops, &p.plan.summary)
    })
    .await
}

/// Adds an empty timeline (one revision).
#[tauri::command]
#[specta::specta]
pub async fn timeline_new(app: AppHandle, name: String, aspect: Option<String>) -> AppResult<ProjectView> {
    serial(&app, "timeline_new", move |app, state| {
        let doc = open_doc(state)?;
        let p = timelines::new_timeline(&doc, &name, aspect.as_deref(), None, "edit").map_err(refused)?;
        edit(app, state, p.plan.ops, &p.plan.summary)
    })
    .await
}

/// Switches the program items of `timeline` to an angle (track id, label or number) from `from` seconds to `to`
/// (default: the end of the program item at `from`), as one revision.
#[tauri::command]
#[specta::specta]
pub async fn multicam_switch(
    app: AppHandle,
    angle: String,
    from: f64,
    to: Option<f64>,
    timeline: Option<String>,
) -> AppResult<ProjectView> {
    serial(&app, "multicam_switch", move |app, state| {
        let doc = open_doc(state)?;
        let us = |s: f64| {
            ove_core::time::secs_to_micros(s)
                .filter(|v| *v >= 0)
                .ok_or_else(|| AppError::new(ErrorCode::InvalidArgument, "times must be non-negative seconds"))
        };
        let req =
            Switch { from: us(from)?, to: to.map(us).transpose()?, angle: Some(angle), timeline, ..Switch::default() };
        let p = switch(&doc, &req).map_err(refused)?;
        edit(app, state, p.ops, &p.summary)
    })
    .await
}

#[cfg(test)]
mod tests {
    use super::*;
    use ove_core::ops::{Op, apply_batch};
    use serde_json::json;

    #[test]
    fn views_name_timelines_and_number_angles() {
        let d = Document::new("p", "P", 1);
        assert!(views(&d).is_none(), "one timeline: no tab list");
        let ops = vec![
            Op::AddTimeline { timeline: json!({"id": "tl_cam", "name": "Cams", "kind": "multicam"}) },
            Op::AddTrack {
                track: json!({"id": "a", "name": "A", "order": 0, "type": "video", "timelineId": "tl_cam", "role": "both"}),
            },
            Op::AddTrack {
                track: json!({"id": "m", "name": "M", "order": 1, "type": "audio", "timelineId": "tl_cam", "role": "mic"}),
            },
            Op::AddTrack {
                track: json!({"id": "b", "name": "B", "order": 2, "type": "video", "timelineId": "tl_cam", "label": "Close"}),
            },
        ];
        let d = apply_batch(&d, &ops).unwrap().doc;
        let v = views(&d).unwrap();
        assert_eq!(v.iter().map(|t| t.id.as_str()).collect::<Vec<_>>(), ["tl_main", "tl_cam"]);
        let b = member_view(&d, d.track("b").unwrap()).unwrap();
        assert_eq!((b.label.as_str(), b.angle_number), ("Close", Some(2)));
        assert_eq!(member_view(&d, d.track("m").unwrap()).unwrap().angle_number, None);
    }
}
