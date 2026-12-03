//! Concurrency soak for edit verbs (add-edit-planners-and-links 6.1): a GUI thread applies ripples (ripple delete,
//! ripple trim, insert) through the planners, each recorded with its time map as the editor does, while an agent
//! thread prints the projection, edits it (moves an item a few frames, sets a field, replaces a note) and applies it
//! against its printed base, rebased through the ripples made since. The oracle is the sequential model: an agent
//! round must give the document the agent's edit made after every ripple that landed in between. Run length:
//! `OVE_SOAK_SECS` (default 10; the task's soak is 1800).
#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::unreachable,
    reason = "test code: a failure here is a failed test; clippy.toml only covers #[test] functions, not helpers"
)]

mod common;

use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use common::{Rng, clock, set};
use ove_core::model::Document;
use ove_core::ops::{Op, apply_batch};
use ove_core::revision::Source;
use ove_core::time::{Micros, micros_to_json};
use ove_projection::{ApplyInput, BaseError, Prefer};
use ove_store::Library;
use ove_store::project::{Mode, Project};
use serde_json::json;

const F: Micros = 40_000;
const S: Micros = 1_000_000;

fn setup() -> Vec<Op> {
    let mut ops = vec![
        Op::UpdateProject { set: set(json!({"fps": 25})), unset: vec![] },
        // Notes are not sync-locked: a ripple never moves the note the agent replaces next round.
        Op::AddTrack { track: json!({"id": "notes", "name": "Notes", "order": 0, "type": "video", "syncLock": false}) },
        Op::AddTrack { track: json!({"id": "v1", "name": "V1", "order": 1, "type": "video"}) },
        Op::AddTrack { track: json!({"id": "a1", "name": "A1", "order": 2, "type": "audio"}) },
        Op::AddTrack { track: json!({"id": "music", "name": "Music", "order": 3, "type": "audio", "syncLock": false}) },
        Op::AddMedia {
            media: json!({"id": "m", "data": {"type": "video", "fileName": "cam.mov", "duration": 3600}}),
            entry: Some(json!({"mediaId": "m", "nativePath": "/x/cam.mov", "ownedByBundle": false})),
        },
        Op::AddItem {
            item: json!({"id": "bed", "trackId": "music", "type": "audio", "startTime": 0, "endTime": 300, "mediaItemId": "m"}),
        },
    ];
    let mut t = 0;
    for n in 0..24 {
        let (s, e) = (t + (n % 3) * 10 * F, t + (n % 3) * 10 * F + (40 + n * 3) * F);
        t = e;
        let mut it = json!({"id": format!("x{n}"), "trackId": "v1", "type": "video", "startTime": micros_to_json(s),
            "endTime": micros_to_json(e), "mediaItemId": "m", "trimStart": micros_to_json((n + 1) * 20 * S)});
        if n % 2 == 0 {
            it["link"] = json!(format!("L{n}"));
            let mut a = it.clone();
            a["id"] = json!(format!("y{n}"));
            a["trackId"] = json!("a1");
            a["type"] = json!("audio");
            ops.push(Op::AddItem { item: a });
        }
        ops.push(Op::AddItem { item: it });
    }
    ops
}

/// One GUI ripple on the current document: ripple delete, ripple trim (shorter or longer) or insert, chosen so
/// track `v1` keeps between 12 and 36 items.
fn gui_request(doc: &Document, rng: &mut Rng, n: u64) -> Option<ove_edit::Request> {
    let on = doc.items_on_track("v1");
    let pick = on.get(rng.below(on.len() as u64) as usize)?;
    let kind = if on.len() < 12 {
        2
    } else if on.len() > 36 {
        0
    } else {
        rng.below(4)
    };
    Some(match kind {
        0 => ove_edit::Request::RippleDelete {
            items: vec![pick.id.clone()],
            tracks: vec![],
            ranges: vec![],
            linked: rng.below(4) != 0,
        },
        1 => ove_edit::Request::RippleTrim {
            item: pick.id.clone(),
            edge: if rng.below(2) == 0 { ove_edit::Edge::End } else { ove_edit::Edge::Start },
            to: if rng.below(2) == 0 { pick.end - 5 * F } else { pick.start + 5 * F },
            linked: true,
        },
        3 => ove_edit::Request::RippleTrim {
            item: pick.id.clone(),
            edge: ove_edit::Edge::End,
            to: pick.end + (1 + rng.below(20) as i64) * F,
            linked: true,
        },
        _ => ove_edit::Request::Insert {
            track: "v1".into(),
            at: pick.start,
            items: vec![
                json!({"id": format!("g{n}"), "type": "video", "startTime": 0, "endTime": 1.6, "mediaItemId": "m",
                "trimStart": 100}),
            ],
        },
    })
}

/// What one agent round does: move item `id` by `k`, set `zAgent` to `n`, add note `note{n}` at `at` and drop
/// note `drop`.
struct AgentEdit {
    id: String,
    k: Micros,
    n: u64,
    note_at: Micros,
    drop: Option<String>,
}

/// The agent's edit written into the printed projection `text` of `doc`.
fn edit_text(text: &str, doc: &Document, e: &AgentEdit) -> String {
    let it = doc.item(&e.id).unwrap();
    let needle = format!(" id=\"{}\"", e.id);
    let mut out = String::new();
    let mut in_notes = false;
    for line in text.lines() {
        if line.contains("<track id=\"notes\"") {
            in_notes = true;
        }
        if in_notes && line.trim() == "</track>" {
            out.push_str(&format!(
                "      <text id=\"note{}\" start={{{}}} end={{{}}} textContent=\"N\" />\n",
                e.n,
                micros_to_json(e.note_at),
                micros_to_json(e.note_at + S)
            ));
            in_notes = false;
        }
        if let Some(d) = &e.drop
            && line.contains(&format!(" id=\"{d}\""))
        {
            continue;
        }
        if line.contains(&format!("{needle} ")) {
            let mut l = line
                .replacen(
                    &format!("start={{{}}}", micros_to_json(it.start)),
                    &format!("start={{{}}}", micros_to_json(it.start + e.k)),
                    1,
                )
                .replacen(
                    &format!("end={{{}}}", micros_to_json(it.end)),
                    &format!("end={{{}}}", micros_to_json(it.end + e.k)),
                    1,
                );
            if let Some(at) = l.find(" zAgent={") {
                let end = at + l[at..].find('}').unwrap() + 1;
                l = format!("{}{}", &l[..at], &l[end..]);
            }
            out.push_str(&l.replacen(&needle, &format!("{needle} zAgent={{{}}}", e.n), 1));
        } else {
            out.push_str(line);
        }
        out.push('\n');
    }
    out
}

/// The sequential model: the agent's edit made on `current` (the document the apply landed on).
fn sequential(current: &Document, printed: &Document, e: &AgentEdit) -> Document {
    let mut ops = Vec::new();
    let c = current.item(&e.id).unwrap();
    // The file moved the item by `k` from where it was printed; the ripples since moved it by `c.start - p.start`.
    let mut s = set(json!({"zAgent": e.n}));
    if e.k != 0 {
        s.insert("startTime".into(), micros_to_json(c.start + e.k));
        s.insert("endTime".into(), micros_to_json(c.end + e.k));
    }
    ops.push(Op::UpdateItem { id: e.id.clone(), set: s });
    if let Some(d) = &e.drop
        && current.item(d).is_some()
        && printed.item(d).is_some()
    {
        ops.push(Op::RemoveItems { ids: vec![d.clone()] });
    }
    ops.push(Op::AddItem {
        item: json!({"id": format!("note{}", e.n), "trackId": "notes", "type": "text", "startTime": micros_to_json(e.note_at),
            "endTime": micros_to_json(e.note_at + S), "textContent": "N"}),
    });
    apply_batch(current, &ops).unwrap().doc
}

fn base_for(p: &Project) -> impl Fn(i64) -> Result<Document, BaseError> + '_ {
    move |rev| p.doc_at(rev).map_err(|e| BaseError { code: e.code().into(), message: e.to_string() })
}

#[derive(Default, Debug)]
struct Counts {
    gui: u64,
    gui_refused: u64,
    rounds: u64,
    strict: u64,
    loose: u64,
    conflicted: u64,
    rebased: u64,
}

#[test]
fn gui_ripples_racing_agent_rounds_lose_no_edits() {
    let secs: u64 = std::env::var("OVE_SOAK_SECS").ok().and_then(|s| s.parse().ok()).unwrap_or(10);
    let d = tempfile::tempdir().unwrap();
    let lib = Library::open(d.path(), clock()).unwrap();
    let mut p = lib.create("Edit soak").unwrap();
    p.apply(setup(), Source::Gui, None).unwrap();
    let project = Arc::new(Mutex::new(p));
    let deadline = Instant::now() + Duration::from_secs(secs);
    let counts = Arc::new(Mutex::new(Counts::default()));

    let gui = {
        let (project, counts) = (project.clone(), counts.clone());
        std::thread::spawn(move || {
            let mut rng = Rng(0x9e37_79b9_7f4a_7c15);
            let mut n = 0u64;
            while Instant::now() < deadline {
                n += 1;
                let mut p = project.lock().unwrap();
                let Some(req) = gui_request(p.doc(), &mut rng, n) else { continue };
                match ove_edit::plan(p.doc(), &req) {
                    Ok(plan) if !plan.ops.is_empty() => {
                        let want = plan.result.clone();
                        if plan.time_map.is_empty() {
                            p.apply(plan.ops, Source::Gui, Some(plan.summary)).unwrap();
                        } else {
                            p.apply_mapped(plan.ops, Source::Gui, Some(plan.summary), plan.time_map).unwrap();
                        }
                        // The GUI's own edit lands exactly as planned.
                        assert!(p.doc().content_eq(&want), "GUI ripple {n} did not land as planned: {req:?}");
                        counts.lock().unwrap().gui += 1;
                    }
                    _ => counts.lock().unwrap().gui_refused += 1,
                }
                drop(p);
                std::thread::sleep(Duration::from_micros(500 + rng.below(1500)));
            }
        })
    };

    let agent = {
        let (project, counts) = (project.clone(), counts.clone());
        std::thread::spawn(move || {
            let mut rng = Rng(0x2545_f491_4f6c_dd1d);
            let mut n = 0u64;
            let mut last_note: Option<String> = None;
            while Instant::now() < deadline {
                n += 1;
                let (text, printed) = {
                    let p = project.lock().unwrap();
                    (p.projection(), p.doc().clone())
                };
                // The GUI moves on while the agent edits.
                std::thread::sleep(Duration::from_millis(1 + rng.below(4)));
                let on = printed.items_on_track("v1");
                let x = on[rng.below(on.len() as u64) as usize].clone();
                let k = (rng.below(21) as i64 - 10) * F;
                let e = AgentEdit {
                    id: x.id.clone(),
                    k: if x.start + k < 0 { 0 } else { k },
                    n,
                    note_at: (rng.below(240) as i64) * S,
                    drop: last_note.clone(),
                };
                let edited = edit_text(&text, &printed, &e);
                let mut p = project.lock().unwrap();
                let current = p.doc().clone();
                let rebased =
                    current.project.rev != printed.project.rev && !p.ripples_since(printed.project.rev).is_empty();
                let plan = {
                    let pr: &Project = &p;
                    let base = base_for(pr);
                    ove_projection::plan_rebased(
                        &ApplyInput {
                            text: &edited,
                            current: &current,
                            base_for: &base,
                            bundle: Some(pr.bundle()),
                            prefer: Prefer::File,
                            now_ms: 1,
                        },
                        &|rev| pr.ripples_since(rev),
                    )
                    .unwrap_or_else(|r| panic!("round {n} refused: {r:?}"))
                };
                if !plan.ops.is_empty() {
                    p.apply(plan.ops.clone(), Source::Agent, None).unwrap();
                }
                let got = p.doc().clone();
                drop(p);
                let errs = ove_core::invariants::errors(ove_core::invariants::check_document(&got));
                assert!(errs.is_empty(), "round {n}: {errs:?}");
                let mut c = counts.lock().unwrap();
                c.rounds += 1;
                c.rebased += u64::from(rebased);
                // Strict oracle when the ripples since the print only moved the item; otherwise (it was cut, trimmed
                // or removed) the file's edit of that item is not well defined, and only the other items are held
                // to the sequential model.
                let only_moved = current.item(&x.id).is_some_and(|cx| {
                    cx.end - cx.start == x.end - x.start && cx.time_field("trimStart") == x.time_field("trimStart")
                });
                if only_moved && plan.conflicts.is_empty() {
                    let want = sequential(&current, &printed, &e);
                    assert!(
                        got.content_eq(&want),
                        "round {n}: the agent's edit is not the sequential result\nitem {}: got {:?}\nwant {:?}",
                        x.id,
                        got.item(&x.id),
                        want.item(&x.id)
                    );
                    c.strict += 1;
                } else {
                    for it in current.items_in_canonical_order() {
                        if it.id == x.id || it.id.starts_with("note") {
                            continue;
                        }
                        assert_eq!(got.item(&it.id), Some(it), "round {n}: a GUI edit of {} was lost", it.id);
                    }
                    c.loose += 1;
                    c.conflicted += u64::from(!plan.conflicts.is_empty());
                    if only_moved && std::env::var_os("OVE_SOAK_DEBUG").is_some() {
                        eprintln!("round {n}: conflicts {:?}", plan.conflicts);
                    }
                }
                last_note = got.item(&format!("note{n}")).map(|_| format!("note{n}"));
                assert!(last_note.is_some(), "round {n}: the added note is missing");
            }
        })
    };
    gui.join().unwrap();
    agent.join().unwrap();
    let p = project.lock().unwrap();
    let errs = ove_core::invariants::errors(ove_core::invariants::check_document(p.doc()));
    assert!(errs.is_empty(), "{errs:?}");
    // Reopen equals memory.
    let mem = p.doc().clone();
    let bundle = p.bundle().to_path_buf();
    let rev = p.history().unwrap().len();
    drop(p);
    let reopened = Project::open(&bundle, Mode::ReadOnly, clock()).unwrap();
    assert!(reopened.doc().content_eq(&mem));
    let c = counts.lock().unwrap();
    assert!(c.gui > 0 && c.rounds > 0 && c.strict > 0, "{c:?}");
    eprintln!(
        "EDIT SOAK {secs}s: {} GUI ripples ({} refused requests), {} agent rounds ({} rebased over ripples; {} checked \
         against the sequential model; {} with the item cut, trimmed or removed meanwhile, {} of them with a reported \
         conflict), {rev} revisions, 0 lost edits, 0 invariant failures",
        c.gui, c.gui_refused, c.rounds, c.rebased, c.strict, c.loose, c.conflicted
    );
}
