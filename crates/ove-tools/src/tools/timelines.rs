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

pub const FORK_VERSION_ABOUT: &str = "Fork a named version into a new timeline, as one revision: the version's main timeline (or `source`) is copied with new ids, remembering where each came from. Edit the fork like any timeline, then bring its changes back with port_version.";
pub const FORK_VERSION_ARGS: &[Arg] = &[
    crate::registry::PROJECT,
    req("name", Str, "Version name"),
    arg("title", Str, "Name of the new timeline (default: the version name)"),
    arg("source", Str, "Timeline of the version to fork (default the main timeline)"),
];

pub const PORT_VERSION_ABOUT: &str = "Port a fork's changes back onto the timeline it was forked from, as one revision, with the three-way merge (base: the version it was forked from). Edits made to the source since then are kept; conflicts follow `prefer` (file: the fork wins, the default; editor: the source wins) and are listed. A fork with no edits changes nothing.";
pub const PORT_VERSION_ARGS: &[Arg] = &[
    crate::registry::PROJECT,
    req("timeline", Str, "The fork's timeline id"),
    arg("prefer", Str, "file (the fork wins conflicts, default) or editor (the source wins)"),
];

fn projection_refusal(r: ove_projection::Refusal) -> Fail {
    Fail::new(r.code.clone(), r.to_string()).details(json!({"diagnostics": r.diagnostics}))
}

pub fn fork_version(ctx: &mut dyn ToolCtx, a: &Args) -> Result<Receipt, Fail> {
    let name = a.req_str("name")?.to_string();
    let title = a.str("title").unwrap_or(&name).to_string();
    let source = a.str("source").unwrap_or(ove_core::schema::MAIN_TIMELINE).to_string();
    let bundle = ctx.bundle(a.project())?;
    edit(ctx, &bundle, |w| {
        let v = ove_store::versions::find(w.bundle(), &name)?;
        let vdoc = ove_store::versions::doc(w.bundle(), &v)?;
        let id = timelines::fresh_timeline_id(w.doc(), &title);
        let ops = ove_projection::fork::fork_ops(w.doc(), &vdoc, &name, v.rev, &source, &id, &title)
            .map_err(projection_refusal)?;
        let summary = format!("Fork version \"{name}\" as timeline {title}");
        let rev = w.apply(ops, summary.clone())?;
        let text = format!("rev {rev}: {summary} ({id}){}", via(w));
        Ok(Receipt::new(json!({"rev": rev, "timeline": id, "details": timeline_json(w.doc(), &id)}), text))
    })
}

pub fn port_version(ctx: &mut dyn ToolCtx, a: &Args) -> Result<Receipt, Fail> {
    let fork = a.req_str("timeline")?.to_string();
    let prefer = match a.str("prefer") {
        None | Some("file") => ove_projection::Prefer::File,
        Some("editor") => ove_projection::Prefer::Editor,
        Some(o) => return Err(Fail::new("argument.invalid", format!("`prefer` is file or editor, not {o}"))),
    };
    let bundle = ctx.bundle(a.project())?;
    edit(ctx, &bundle, |w| {
        let doc = w.doc().clone();
        let (source, rev, version, _) = ove_projection::fork::forked_from(&doc, &fork)
            .ok_or_else(|| Fail::new("fork.missing", format!("timeline {fork} is not a fork of a named version")))?;
        let v = ove_store::versions::find(w.bundle(), &version)?;
        let vdoc = ove_store::versions::doc(w.bundle(), &v)?;
        let text = ove_projection::fork::port_text(&doc, &fork).map_err(projection_refusal)?;
        let base_for = |r: i64| {
            if r == rev {
                Ok(vdoc.clone())
            } else {
                Err(ove_projection::BaseError { code: "rev.pruned".into(), message: format!("no version at rev {r}") })
            }
        };
        let plan = ove_projection::plan(&ove_projection::ApplyInput {
            text: &text,
            current: &doc,
            base_for: &base_for,
            bundle: Some(w.bundle()),
            prefer,
            now_ms: crate::fail::now_ms(),
        })
        .map_err(projection_refusal)?;
        let mut v = crate::tools::timeline::plan_json(&plan);
        v["timeline"] = json!(source);
        if plan.ops.is_empty() {
            v["rev"] = json!(w.rev());
            v["changed"] = json!(false);
            return Ok(Receipt::new(v, format!("no changes to port from {fork} (rev {})", w.rev())));
        }
        let summary =
            format!("Port {} to {}: {}", doc.timeline_name(&fork), doc.timeline_name(&source), plan.summary());
        let rev = w.apply(plan.ops.clone(), summary)?;
        v["rev"] = json!(rev);
        v["changed"] = json!(true);
        Ok(Receipt::new(v, format!("rev {rev}: {}{}", crate::tools::timeline::plan_text(&plan), via(w))))
    })
}
