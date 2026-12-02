//! Multicam (add-timelines-nesting-and-multicam D5, D6): `create_multicam` makes a group from media and syncs the
//! members by sound (with a confidence per member), `switch_angle` switches the angle or audio members of program
//! items over a range, and `show_multicam` lists the program cut. Each edit is one revision.

use serde_json::{Value, json};

use ove_core::model::Document;
use ove_core::time::secs_to_micros;
use ove_edit::multicam::{self, Member, Switch};

use crate::ctx::{ToolCtx, edit, read, via};
use crate::fail::{Fail, plural};
use crate::receipt::Receipt;
use crate::spec::Kind::{Bool, List, Num, Str};
use crate::spec::{Arg, Args, arg, req};

pub const CREATE_MULTICAM_ABOUT: &str = "Make a multicam group from two or more camera and microphone files, as one revision: one member track per file (role angle, mic or both), synced by their sound to the first file, with a confidence per member; a file that shares no sound stays at 0 and is reported with low confidence. With program (default true), a program item showing the first camera is added at the end of the main timeline. Switch angles with switch_angle.";
pub const CREATE_MULTICAM_ARGS: &[Arg] = &[
    crate::registry::PROJECT,
    req("media", List, "Media ids or names, first the reference"),
    arg("name", Str, "Group name (default Multicam)"),
    arg("program", Bool, "Add a program item to the main timeline (default true)"),
    arg("sync", Bool, "Sync the members by sound (default true)"),
];

pub const SWITCH_ANGLE_ABOUT: &str = "Switch the angle (or the audio members) of multicam program items from `from` to `to` seconds, as one revision: the items are split at the range edges and only the inside changes, so timing and sync stay. Without `to`, the switch runs to the end of the program item at `from`. Refused with multicam.noCoverage and the uncovered times when the angle has no footage in the range.";
pub const SWITCH_ANGLE_ARGS: &[Arg] = &[
    crate::registry::PROJECT,
    req("from", Num, "Start of the range, seconds"),
    arg("to", Num, "End of the range, seconds (default: the end of the program item at `from`)"),
    arg("angle", Str, "Angle member: track id, label, or its number in the group (1, 2, …)"),
    arg("audio", List, "Audio members (track ids or labels)"),
    arg("items", List, "Program items to switch (default every program item in the range)"),
    arg("timeline", Str, "Timeline holding the program items (default the main timeline)"),
];

pub const SHOW_MULTICAM_ABOUT: &str = "The program cut: every multicam program item in time order with its range and its angle and audio members (ids and labels), and the groups with their members.";
pub const SHOW_MULTICAM_ARGS: &[Arg] =
    &[crate::registry::PROJECT, arg("timeline", Str, "Timeline holding the program items (default the main timeline)")];

fn refused(r: ove_edit::Refusal) -> Fail {
    Fail::new(r.code.clone(), r.message.clone()).details(json!({"culprits": r.culprits}))
}

fn secs(a: &Args, k: &str) -> Result<Option<i64>, Fail> {
    match a.f64(k) {
        None => Ok(None),
        Some(s) => secs_to_micros(s)
            .filter(|us| *us >= 0)
            .map(Some)
            .ok_or_else(|| Fail::new("argument.invalid", format!("`{k}` must be a non-negative number of seconds"))),
    }
}

/// The groups of a document with their members.
fn groups(doc: &Document) -> Vec<Value> {
    doc.timelines_in_order()
        .into_iter()
        .filter(|t| t.is_multicam())
        .map(|t| {
            let members: Vec<Value> = doc
                .timeline_tracks(&t.id)
                .iter()
                .map(|m| json!({"track": m.id, "label": m.label(), "role": m.role()}))
                .collect();
            json!({"timeline": t.id, "name": doc.timeline_name(&t.id), "members": members})
        })
        .collect()
}

pub fn show_multicam(ctx: &mut dyn ToolCtx, a: &Args) -> Result<Receipt, Fail> {
    let timeline = a.str("timeline").unwrap_or(ove_core::schema::MAIN_TIMELINE).to_string();
    let bundle = ctx.bundle(a.project())?;
    read(ctx, &bundle, |p| {
        let d = p.doc();
        let cut = multicam::program_cut(d, &timeline);
        let mut text = format!("{} (rev {})", plural(cut.len(), "program range"), p.rev());
        for c in &cut {
            text.push_str(&format!(
                "\n{:.3}s–{:.3}s\t{}\tangle {}\taudio {}\t({})",
                c.start,
                c.end,
                c.group,
                c.angle_label,
                c.audio_labels.join(", "),
                c.item
            ));
        }
        Ok(Receipt::new(json!({"rev": p.rev(), "cut": cut, "groups": groups(d)}), text))
    })
}

pub fn switch_angle(ctx: &mut dyn ToolCtx, a: &Args) -> Result<Receipt, Fail> {
    let req = Switch {
        items: a.strings("items"),
        timeline: a.str("timeline").map(str::to_string),
        from: secs(a, "from")?.ok_or_else(|| Fail::new("argument.missing", "switch_angle needs `from`"))?,
        to: secs(a, "to")?,
        angle: a.str("angle").map(str::to_string),
        audio: a.value("audio").map(|_| a.strings("audio")),
    };
    let bundle = ctx.bundle(a.project())?;
    edit(ctx, &bundle, |w| {
        let plan = multicam::switch(w.doc(), &req).map_err(refused)?;
        let rev = w.apply(plan.ops.clone(), plan.summary.clone())?;
        let cut = multicam::program_cut(w.doc(), req.timeline.as_deref().unwrap_or(ove_core::schema::MAIN_TIMELINE));
        let text = format!("rev {rev}: {}{}", plan.summary, via(w));
        Ok(Receipt::new(json!({"rev": rev, "summary": plan.summary, "touched": plan.touched, "cut": cut}), text))
    })
}

pub fn create_multicam(ctx: &mut dyn ToolCtx, a: &Args) -> Result<Receipt, Fail> {
    let names = crate::tools::audio::names(a, "media")?;
    let name = a.str("name").unwrap_or("Multicam").to_string();
    let program = a.value("program").is_none_or(|v| v.as_bool() != Some(false));
    let sync = a.value("sync").is_none_or(|v| v.as_bool() != Some(false));
    let bundle = ctx.bundle(a.project())?;
    edit(ctx, &bundle, |w| {
        let doc = w.doc().clone();
        let mut members = Vec::new();
        for n in &names {
            let id = crate::tools::media::find_media(&doc, w.bundle(), n)?;
            members.push(Member::of(&doc, &id).ok_or_else(|| {
                Fail::new("multicam.members", format!("{n} is not a video or audio file with a known duration"))
            })?);
        }
        let group = multicam::create_group(&doc, &name, &members, program).map_err(refused)?;
        let made = &group.plan.result;
        let items: Vec<String> = made
            .timeline_tracks(&group.timeline)
            .iter()
            .filter_map(|t| made.items_on_track(&t.id).first().map(|i| i.id.clone()))
            .collect();
        let mut ops = group.plan.ops.clone();
        let mut report: Vec<Value> = items
            .iter()
            .map(|i| json!({"item": i, "track": made.item(i).map(|x| x.track_id.clone()), "status": "reference", "confidence": 1.0}))
            .collect();
        if sync {
            let (sync_ops, results) = sync_members(made, w.bundle(), &items)?;
            ops.extend(sync_ops);
            for r in results {
                if let Some(e) = report.iter_mut().find(|e| e["item"] == r["item"]) {
                    for k in ["status", "confidence", "offsetSeconds", "method", "reason", "start"] {
                        if let Some(v) = r.get(k) {
                            e[k] = v.clone();
                        }
                    }
                    if e["status"] != "placed" {
                        e["lowConfidence"] = json!(true);
                    }
                }
            }
        }
        let rev = w.apply(ops, group.plan.summary.clone())?;
        let mut text = format!("rev {rev}: {}{}", group.plan.summary, via(w));
        for e in &report {
            text.push_str(&format!(
                "\n{}\t{}\tconfidence {:.2}{}",
                e["track"].as_str().unwrap_or_default(),
                e["status"].as_str().unwrap_or_default(),
                e["confidence"].as_f64().unwrap_or_default(),
                if e["lowConfidence"] == true { "\tnot synced: left at 0" } else { "" },
            ));
        }
        Ok(Receipt::new(
            json!({"rev": rev, "timeline": group.timeline, "members": report, "groups": groups(w.doc())}),
            text,
        ))
    })
}

/// Syncs the members to the first one by sound (add-audio-intelligence): the ops and one result per target.
#[cfg(feature = "media")]
fn sync_members(
    doc: &Document,
    bundle: &std::path::Path,
    items: &[String],
) -> Result<(Vec<ove_core::ops::Op>, Vec<Value>), Fail> {
    use ove_analyze::sync::SyncParams;
    use ove_analyze::sync_place::{self, Mode};
    let Some((reference, targets)) = items.split_first() else { return Ok((vec![], vec![])) };
    let mut media = crate::tools::audio_intel::bundle_audio(doc, bundle);
    let plan = sync_place::plan(doc, reference, targets, Mode::Auto, &SyncParams::default(), &mut media)
        .map_err(|e| Fail::new(e.code(), e.to_string()))?;
    let results = plan.targets.iter().map(|t| serde_json::to_value(t).unwrap_or(Value::Null)).collect();
    Ok((plan.ops, results))
}

#[cfg(not(feature = "media"))]
fn sync_members(_: &Document, _: &std::path::Path, _: &[String]) -> Result<(Vec<ove_core::ops::Op>, Vec<Value>), Fail> {
    Err(Fail::new(
        "media.unavailable",
        "this build of ove cannot read media to sync the members; build it with `--features media`, or pass sync: false",
    ))
}
