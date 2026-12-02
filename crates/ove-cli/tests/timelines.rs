//! add-timelines-nesting-and-multicam 1.2, 1.3 and 2.3: `ove timeline …`, `ove source print|apply --timeline` with a
//! scoped apply through the bundle's `timelines/<id>.tsx`, and the documented examples in docs/cli/timelines.md with
//! their exit codes.
#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    reason = "test code: a failure here is a failed test; clippy.toml only covers #[test] functions, not helpers"
)]

use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::Arc;

use ove_core::ops::Op;
use ove_core::revision::Source;
use serde_json::{Value, json};

fn ove(lib: &Path, args: &[&str]) -> std::process::Output {
    Command::new(env!("CARGO_BIN_EXE_ove"))
        .arg("--library")
        .arg(lib)
        .args(args)
        .env_remove("OVE_LIBRARY")
        .output()
        .unwrap()
}

fn ok(o: &std::process::Output) -> Value {
    assert!(o.status.success(), "{} / {}", String::from_utf8_lossy(&o.stdout), String::from_utf8_lossy(&o.stderr));
    serde_json::from_slice(&o.stdout).unwrap_or(Value::Null)
}

/// A library with project "Demo": text items i_a (0–10 s) and i_b (10–20 s) on track t_main.
fn setup() -> (tempfile::TempDir, PathBuf, PathBuf) {
    let d = tempfile::tempdir().unwrap();
    let lib = d.path().join("lib");
    let library = ove_store::Library::open(&lib, Arc::new(ove_core::SystemClock)).unwrap();
    let mut p = library.create("Demo").unwrap();
    p.apply(
        vec![
            Op::AddTrack { track: json!({"id": "t_main", "name": "Main", "order": 0, "type": "video"}) },
            Op::AddItem {
                item: json!({"id": "i_a", "trackId": "t_main", "type": "text", "startTime": 0, "endTime": 10, "textContent": "A"}),
            },
            Op::AddItem {
                item: json!({"id": "i_b", "trackId": "t_main", "type": "text", "startTime": 10, "endTime": 20, "textContent": "B"}),
            },
        ],
        Source::Cli,
        None,
    )
    .unwrap();
    let bundle = p.bundle().to_path_buf();
    p.close().unwrap();
    (d, lib, bundle)
}

fn doc(bundle: &Path) -> ove_core::Document {
    let text = std::fs::read_to_string(bundle.join("project.json")).unwrap();
    ove_core::migrate::open_json(&text).unwrap().doc().unwrap().clone()
}

#[test]
fn a_second_timeline_has_its_own_file_and_a_scoped_apply() {
    let (_d, lib, bundle) = setup();
    let t = ok(&ove(&lib, &["--json", "timeline", "new", "Demo", "Vertical", "--aspect", "9:16"]));
    assert_eq!(t["timeline"], "tl_vertical");
    let file = bundle.join("timelines/tl_vertical.tsx");
    let text = std::fs::read_to_string(&file).unwrap();
    assert!(text.contains("<timeline id=\"tl_vertical\" name=\"Vertical\" aspect=\"9:16\">"), "{text}");
    // Add a track and an item to the vertical timeline through its file.
    let edited = text.replace(
        "  </timeline>",
        "    <track name=\"V\" kind=\"video\">\n      <text start={0} end={5} textContent=\"Hi\" />\n    </track>\n  </timeline>",
    );
    std::fs::write(&file, edited).unwrap();
    let r = ok(&ove(&lib, &["--json", "source", "apply", "Demo", "--timeline", "tl_vertical"]));
    assert_eq!(r["added"], 1, "{r}");
    let d = doc(&bundle);
    assert_eq!(d.timeline_items("tl_vertical").len(), 1);
    assert_eq!(d.timeline_items("tl_main").len(), 2, "the main timeline is untouched");
    // An apply of the vertical file with everything removed leaves the main timeline alone.
    let printed = ok(&ove(&lib, &["--json", "source", "print", "Demo", "--timeline", "tl_vertical"]));
    let empty: String = printed["text"]
        .as_str()
        .unwrap()
        .lines()
        .filter(|l| !l.trim_start().starts_with("<text"))
        .map(|l| format!("{l}\n"))
        .collect();
    std::fs::write(&file, empty).unwrap();
    ok(&ove(&lib, &["--json", "source", "apply", "Demo", "--timeline", "tl_vertical"]));
    let d = doc(&bundle);
    assert!(d.timeline_items("tl_vertical").is_empty());
    assert_eq!(d.timeline_items("tl_main").len(), 2);
    // The main file is unchanged for existing callers and the --timeline check catches a mix-up.
    let main = std::fs::read_to_string(bundle.join("timeline.tsx")).unwrap();
    assert!(main.contains("<timeline aspect=\"16:9\">"));
    let main_path = bundle.join("timeline.tsx").display().to_string();
    let o = ove(&lib, &["--json", "source", "apply", "Demo", &main_path, "--timeline", "tl_vertical"]);
    assert!(!o.status.success());
    let said = format!("{}{}", String::from_utf8_lossy(&o.stdout), String::from_utf8_lossy(&o.stderr));
    assert!(said.contains("timeline.mismatch"), "{said}");
    // Removing the timeline removes its file.
    ok(&ove(&lib, &["--json", "timeline", "rm", "Demo", "tl_vertical"]));
    assert!(!file.exists());
}

#[test]
fn nest_and_flatten_keep_ids_and_are_one_undo_step_each() {
    let (_d, lib, bundle) = setup();
    let n = ok(&ove(&lib, &["--json", "timeline", "nest", "Demo", "i_a", "--name", "Intro"]));
    let nest = n["nest"].as_str().unwrap().to_string();
    let d = doc(&bundle);
    assert_eq!(d.item_timeline("i_a"), Some("tl_intro"));
    assert!(bundle.join("timelines/tl_intro.tsx").exists());
    let main = std::fs::read_to_string(bundle.join("timeline.tsx")).unwrap();
    assert!(main.contains(&format!("<nest id=\"{nest}\"")), "{main}");
    ok(&ove(&lib, &["--json", "undo", "Demo"]));
    assert_eq!(doc(&bundle).item_timeline("i_a"), Some("tl_main"));
    let n = ok(&ove(&lib, &["--json", "timeline", "nest", "Demo", "i_a", "--name", "Intro"]));
    let nest = n["nest"].as_str().unwrap().to_string();
    let f = ok(&ove(&lib, &["--json", "timeline", "flatten", "Demo", &nest]));
    assert!(f["warnings"].as_array().unwrap().is_empty(), "{f}");
    let d = doc(&bundle);
    assert_eq!(d.item("i_a").unwrap().track_id, "t_main");
    assert!(d.timeline("tl_intro").is_none());
}

#[test]
fn a_version_forks_into_a_timeline_and_ports_back() {
    let (_d, lib, bundle) = setup();
    ok(&ove(&lib, &["--json", "version", "save", "Demo", "v1"]));
    let f = ok(&ove(&lib, &["--json", "version", "fork", "Demo", "v1", "--as-timeline", "--title", "Alt cut"]));
    let fork = f["timeline"].as_str().unwrap().to_string();
    let history = |lib: &Path| ok(&ove(lib, &["--json", "history", "Demo"]))["revisions"].as_array().unwrap().len();
    let before = history(&lib);
    // A port with no fork edits creates no revision.
    let p = ok(&ove(&lib, &["--json", "version", "port", "Demo", &fork]));
    assert_eq!(p["changed"], false, "{p}");
    assert_eq!(history(&lib), before);
    // Edit the fork through its file: move i_b's copy to 12 s; port brings the move to i_b.
    let file = bundle.join(format!("timelines/{fork}.tsx"));
    let text = std::fs::read_to_string(&file).unwrap();
    let edited = text.replace("start={10} end={20}", "start={12} end={22}");
    assert_ne!(edited, text);
    std::fs::write(&file, edited).unwrap();
    ok(&ove(&lib, &["--json", "source", "apply", "Demo", "--timeline", &fork]));
    let p = ok(&ove(&lib, &["--json", "version", "port", "Demo", &fork]));
    assert_eq!(p["changed"], true, "{p}");
    assert_eq!(doc(&bundle).item("i_b").unwrap().start, 12_000_000);
    // Forking needs --as-timeline.
    assert!(!ove(&lib, &["version", "fork", "Demo", "v1"]).status.success());
}

/// Runs every `ove …  # exit N` line of the ```sh block in docs/cli/timelines.md.
#[test]
fn documented_examples_run_with_documented_exit_codes() {
    let (_d, lib, _) = setup();
    let doc =
        std::fs::read_to_string(Path::new(env!("CARGO_MANIFEST_DIR")).join("../../docs/cli/timelines.md")).unwrap();
    let mut in_sh = false;
    let mut ran = 0;
    for line in doc.lines() {
        if line.starts_with("```") {
            in_sh = line == "```sh";
            continue;
        }
        if !in_sh || !line.starts_with("ove ") {
            continue;
        }
        let (cmd, comment) = line.split_once('#').unwrap();
        let want: i32 = comment.trim().strip_prefix("exit ").unwrap().parse().unwrap();
        let args = shell_words(cmd);
        let out = ove(&lib, &args.iter().skip(1).map(String::as_str).collect::<Vec<_>>());
        assert_eq!(
            out.status.code(),
            Some(want),
            "`{}`\n{}{}",
            cmd.trim(),
            String::from_utf8_lossy(&out.stdout),
            String::from_utf8_lossy(&out.stderr)
        );
        ran += 1;
    }
    assert!(ran >= 9);
}

/// Splits a command line on spaces, keeping "double-quoted" words together.
fn shell_words(s: &str) -> Vec<String> {
    let mut out = Vec::new();
    let mut cur = String::new();
    let mut quoted = false;
    for ch in s.trim().chars() {
        match ch {
            '"' => quoted = !quoted,
            ' ' if !quoted => {
                if !cur.is_empty() {
                    out.push(std::mem::take(&mut cur));
                }
            }
            c => cur.push(c),
        }
    }
    if !cur.is_empty() {
        out.push(cur);
    }
    out
}
