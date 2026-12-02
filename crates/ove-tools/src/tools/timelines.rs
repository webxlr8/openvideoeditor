//! Timelines (add-timelines-nesting-and-multicam): `list_timelines`, `new_timeline`, `rename_timeline`,
//! `remove_timeline`, `nest_items` and `flatten_nest`. Each edit is one revision. Other timelines print to
//! `timelines/<id>.tsx`: read and edit them with `print_timeline` and `apply_timeline` and their `timeline` argument.

use serde_json::{Value, json};

use ove_core::model::Document;
use ove_edit::timelines::{self, TimelinePlan};

use crate::ctx::{ToolCtx, edit, read, via};
use crate::fail::{Fail, plural};
use crate::receipt::Receipt;
use crate::spec::Kind::{List, Num, Str};
use crate::spec::{Arg, Args, arg, req};

pub const LIST_TIMELINES_ABOUT: &str = "List the project's timelines: id, name, kind (edit or multicam), aspect ratio, frame rate, duration, tracks and items, its projection file (timeline.tsx for the main timeline tl_main, timelines/<id>.tsx for the others) and the nest or multicam items that show it.";
pub const LIST_TIMELINES_ARGS: &[Arg] = &[crate::registry::PROJECT];

pub const NEW_TIMELINE_ABOUT: &str = "Add an empty timeline as one revision. Aspect ratio and frame rate default to the project's. Edit it with print_timeline and apply_timeline and their `timeline` argument.";
pub const NEW_TIMELINE_ARGS: &[Arg] = &[
    crate::registry::PROJECT,
    req("name", Str, "Timeline name"),
    arg("aspect", Str, "16:9, 4:3, 3:4, 9:16, 1:1 or 4:5 (default the project's)"),
    arg("fps", Num, "Frame rate (default the project's)"),
];

pub const RENAME_TIMELINE_ABOUT: &str = "Rename a timeline as one revision.";
pub const RENAME_TIMELINE_ARGS: &[Arg] =
    &[crate::registry::PROJECT, req("timeline", Str, "Timeline id"), req("name", Str, "New name")];

pub const REMOVE_TIMELINE_ABOUT: &str = "Remove a timeline with its tracks and items as one revision. Refused for the main timeline and for a timeline a nest or multicam item shows (timeline.inUse lists them).";
pub const REMOVE_TIMELINE_ARGS: &[Arg] = &[crate::registry::PROJECT, req("timeline", Str, "Timeline id")];

pub const NEST_ITEMS_ABOUT: &str = "Nest items: move them (with their link partners) into a new timeline and put one nest item in their place, as one revision. Item ids do not change, so markers and references stay valid. Refused (nest.overlap) when other items overlap the selection's range on every one of its tracks.";
pub const NEST_ITEMS_ARGS: &[Arg] = &[
    crate::registry::PROJECT,
    req("items", List, "Ids of the items to nest (all in one timeline)"),
    arg("name", Str, "Name of the new timeline (default Nest N)"),
];

pub const FLATTEN_NEST_ABOUT: &str = "Flatten a nest: put its timeline's items back in place of the nest item, with times mapped and clipped to the nest's range, as one revision. Item ids are kept when no other nest shows that timeline (it is then removed); otherwise copies are made. Warnings name the nest's looks (grade, effects, transform, …) that were not kept.";
pub const FLATTEN_NEST_ARGS: &[Arg] = &[crate::registry::PROJECT, req("item", Str, "Id of the nest item")];

fn refused(r: ove_edit::Refusal) -> Fail {
    Fail::new(r.code.clone(), r.message.clone()).details(json!({"culprits": r.culprits}))
}

/// One timeline as the tools return it.
pub fn timeline_json(doc: &Document, id: &str) -> Value {
    let t = doc.timeline(id);
    let users: Vec<String> = timelines::users_of(doc, id).iter().map(|i| i.id.clone()).collect();
    json!({
        "id": id,
        "name": doc.timeline_name(id),
        "kind": t.map(|t| t.kind.as_str()).unwrap_or("edit"),
        "aspect": doc.timeline_aspect(id),
        "fps": doc.timeline_fps(id),
        "duration": doc.timeline_duration(id) as f64 / 1e6,
        "tracks": doc.timeline_tracks(id).len(),
        "items": doc.timeline_items(id).len(),
        "file": ove_projection::file_for(id),
        "usedBy": users,
    })
}

pub fn list_timelines(ctx: &mut dyn ToolCtx, a: &Args) -> Result<Receipt, Fail> {
    let bundle = ctx.bundle(a.project())?;
    read(ctx, &bundle, |p| {
        let d = p.doc();
        let list: Vec<Value> = d.timelines_in_order().iter().map(|t| timeline_json(d, &t.id)).collect();
        let mut text = format!("{} (rev {})", plural(list.len(), "timeline"), p.rev());
        for t in &list {
            text.push_str(&format!(
                "\n{}\t\"{}\"\t{}\t{} {}fps\t{:.3}s\t{} tracks, {} items\t{}",
                t["id"].as_str().unwrap_or_default(),
                t["name"].as_str().unwrap_or_default(),
                t["kind"].as_str().unwrap_or_default(),
                t["aspect"].as_str().unwrap_or_default(),
                t["fps"],
                t["duration"].as_f64().unwrap_or_default(),
                t["tracks"],
                t["items"],
                t["file"].as_str().unwrap_or_default(),
            ));
            if let Some(u) = t["usedBy"].as_array().filter(|u| !u.is_empty()) {
                let ids: Vec<&str> = u.iter().filter_map(Value::as_str).collect();
                text.push_str(&format!("\tused by {}", ids.join(", ")));
            }
        }
        Ok(Receipt::new(json!({"rev": p.rev(), "timelines": list}), text))
    })
}

/// Applies a timeline plan and returns its receipt.
fn commit(
    ctx: &mut dyn ToolCtx,
    a: &Args,
    f: impl Fn(&Document) -> Result<TimelinePlan, Fail>,
) -> Result<Receipt, Fail> {
    let bundle = ctx.bundle(a.project())?;
    edit(ctx, &bundle, |w| {
        let tp = f(w.doc())?;
        let rev = w.apply(tp.plan.ops.clone(), tp.plan.summary.clone())?;
        let doc = w.doc();
        let mut v = json!({"rev": rev, "timeline": tp.timeline, "summary": tp.plan.summary, "warnings": tp.warnings});
        if let Some(n) = &tp.nest {
            v["nest"] = json!(n);
        }
        if doc.timeline(&tp.timeline).is_some() {
            v["details"] = timeline_json(doc, &tp.timeline);
        }
        let mut text = format!("rev {rev}: {}{}", tp.plan.summary, via(w));
        for warn in &tp.warnings {
            text.push_str(&format!("\nwarning: {warn}"));
        }
        Ok(Receipt::new(v, text))
    })
}

pub fn new_timeline(ctx: &mut dyn ToolCtx, a: &Args) -> Result<Receipt, Fail> {
    let name = a.req_str("name")?.to_string();
    let aspect = a.str("aspect").map(str::to_string);
    let fps = a.f64("fps");
    commit(ctx, a, |d| timelines::new_timeline(d, &name, aspect.as_deref(), fps, "edit").map_err(refused))
}

pub fn rename_timeline(ctx: &mut dyn ToolCtx, a: &Args) -> Result<Receipt, Fail> {
    let id = a.req_str("timeline")?.to_string();
    let name = a.req_str("name")?.to_string();
    commit(ctx, a, |d| {
        let plan = timelines::rename_timeline(d, &id, &name).map_err(refused)?;
        Ok(TimelinePlan { plan, timeline: id.clone(), nest: None, warnings: vec![] })
    })
}

pub fn remove_timeline(ctx: &mut dyn ToolCtx, a: &Args) -> Result<Receipt, Fail> {
    let id = a.req_str("timeline")?.to_string();
    commit(ctx, a, |d| {
        let plan = timelines::remove_timeline(d, &id).map_err(refused)?;
        Ok(TimelinePlan { plan, timeline: id.clone(), nest: None, warnings: vec![] })
    })
}

pub fn nest_items(ctx: &mut dyn ToolCtx, a: &Args) -> Result<Receipt, Fail> {
    let items = a.strings("items");
    let name = a.str("name").map(str::to_string);
    commit(ctx, a, |d| timelines::nest(d, &items, name.as_deref()).map_err(refused))
}

pub fn flatten_nest(ctx: &mut dyn ToolCtx, a: &Args) -> Result<Receipt, Fail> {
    let item = a.req_str("item")?.to_string();
    commit(ctx, a, |d| timelines::flatten(d, &item).map_err(refused))
}
