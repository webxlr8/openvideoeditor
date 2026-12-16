//! Background access from the command line (add-workspace-modes-and-background-access tasks 3.2, 3.3 and 3.5): open a
//! project with no window (`ove app open --background`), edit it, reopen it with the window, the lock-held refusal,
//! the paused refusal, and `ove app start` when the app already runs. The app is a stand-in serving the control link
//! the way the desktop does (its own side is tested in apps/desktop/src-tauri: control.rs, keep_running.rs).
#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    reason = "test code: a failure here is a failed test; clippy.toml only covers #[test] functions, not helpers"
)]

use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::{Arc, Mutex};

use ove_core::ops::Op;
use ove_core::revision::Source;
use ove_store::project::{Mode, Project};
use serde_json::{Value, json};

fn ove(lib: &Path, args: &[&str]) -> std::process::Output {
    Command::new(env!("CARGO_BIN_EXE_ove"))
        .arg("--library")
        .arg(lib)
        .args(args)
        .env_remove("OVE_LIBRARY")
        .env("OVE_APP_BIN", lib.join("no-such-app"))
        .output()
        .unwrap()
}

fn setup() -> (tempfile::TempDir, PathBuf) {
    let d = tempfile::tempdir().unwrap();
    let lib = d.path().join("lib");
    let library = ove_store::Library::open(&lib, Arc::new(ove_core::SystemClock)).unwrap();
    let mut p = library.create("Demo").unwrap();
    let ops: Vec<Op> = serde_json::from_value(json!([
        {"op": "addTrack", "track": {"id": "main", "name": "Main", "order": 0, "type": "video"}},
        {"op": "addItem", "item": {"id": "b", "trackId": "main", "type": "text", "startTime": 2, "endTime": 4, "textContent": "Hi", "name": "Title"}}
    ]))
    .unwrap();
    p.apply(ops, Source::Gui, None).unwrap();
    p.flush_projection();
    p.close().unwrap();
    (d, lib)
}

/// What the stand-in app is doing.
#[derive(Default)]
struct App {
    open: Option<Project>,
    window: bool,
    paused: bool,
    /// The `background` flag of each `open`.
    opens: Vec<bool>,
}

/// Methods that change something are refused while agent access is paused (as `keep_running::is_write`).
const WRITES: &[&str] = &["open", "apply", "restore", "undo", "seek", "play", "pause", "rate"];

fn fake_app(lib: &Path, window: bool) -> (ove_control::Server, Arc<Mutex<App>>) {
    let app = Arc::new(Mutex::new(App { window, ..Default::default() }));
    let state = app.clone();
    let server = ove_control::serve(
        lib,
        "test",
        Arc::new(move |method, params| {
            let mut a = state.lock().unwrap();
            if a.paused && WRITES.contains(&method) {
                return Err(ove_control::Refusal::new("agent.paused", "Agent access is paused in OpenVideoEditor"));
            }
            match method {
                "context" => Ok(json!({
                    "project": a.open.as_ref().map(|p| json!({"bundle": p.bundle(), "name": p.doc().project.name, "rev": p.rev()})),
                    "window": a.window, "backgroundMode": true, "agentAccessPaused": a.paused,
                })),
                "open" => {
                    let bundle = PathBuf::from(params["bundle"].as_str().unwrap());
                    let background = params["background"].as_bool().unwrap_or(false);
                    a.opens.push(background);
                    let same = a.open.as_ref().is_some_and(|p| p.bundle() == bundle);
                    if !same {
                        let p = Project::open(&bundle, Mode::Write, Arc::new(ove_core::SystemClock))
                            .map_err(|e| ove_control::Refusal::new(e.code(), e.to_string()))?;
                        a.open = Some(p);
                    }
                    if !background {
                        a.window = true;
                    }
                    Ok(json!({"window": a.window}))
                }
                "apply" => {
                    let p = a.open.as_mut().ok_or_else(|| ove_control::Refusal::new("app.noProject", "none"))?;
                    if params["expectRev"].as_i64().is_some_and(|r| r != p.rev()) {
                        return Err(ove_control::Refusal::new("rev.changed", "the project changed; recompute"));
                    }
                    let ops: Vec<Op> = serde_json::from_value(params["ops"].clone()).unwrap();
                    let source: Source = serde_json::from_value(params["source"].clone()).unwrap();
                    p.apply(ops, source, params["summary"].as_str().map(str::to_string))
                        .map_err(|e| ove_control::Refusal::new(e.code(), e.to_string()))?;
                    Ok(json!({"rev": p.rev()}))
                }
                _ => Err(ove_control::Refusal::new("method.unknown", method)),
            }
        }),
    )
    .unwrap();
    (server, app)
}

fn json_out(o: &std::process::Output) -> Value {
    assert!(o.status.success(), "{}", String::from_utf8_lossy(&o.stderr));
    serde_json::from_slice(&o.stdout).unwrap()
}

fn rename(lib: &Path, to: &str) -> std::process::Output {
    ove(lib, &["project", "rename", "Demo", to, "--json"])
}

#[test]
fn open_in_the_background_edit_then_reopen_with_the_window() {
    let (_d, lib) = setup();
    let (_server, app) = fake_app(&lib, false);

    // `ove app open Demo --background`: no window comes forward.
    json_out(&ove(&lib, &["app", "open", "Demo", "--background", "--json"]));
    assert_eq!(app.lock().unwrap().opens, [true]);
    assert!(!app.lock().unwrap().window);

    // An edit goes through the app as a revision of its session.
    let out = ove(&lib, &["project", "rename", "Demo", "Demo cut"]);
    assert!(String::from_utf8_lossy(&out.stdout).contains("in the app"), "{}", String::from_utf8_lossy(&out.stderr));
    let v = json_out(&ove(&lib, &["app", "context", "--json"]));
    assert_eq!((v["project"]["name"].as_str(), v["window"].as_bool()), (Some("Demo cut"), Some(false)));

    // The person opens it with the window: the edit is there and in the history.
    let bundle = lib.join("Demo.ove");
    json_out(&ove(&lib, &["app", "open", bundle.to_str().unwrap(), "--json"]));
    let a = app.lock().unwrap();
    assert_eq!(a.opens, [true, false]);
    assert!(a.window);
    let p = a.open.as_ref().unwrap();
    assert_eq!(p.doc().project.name, "Demo cut");
    assert_eq!(p.history().unwrap().last().unwrap().source, Source::Cli);
}

#[test]
fn a_project_another_process_holds_is_refused_naming_the_holder() {
    let (_d, lib) = setup();
    let bundle = lib.join("Demo.ove");
    let (_server, _app) = fake_app(&lib, false);
    let _held = Project::open(&bundle, Mode::Write, Arc::new(ove_core::SystemClock)).unwrap();
    let out = ove(&lib, &["app", "open", "Demo", "--background", "--json"]);
    assert_eq!(out.status.code(), Some(1));
    let e: Value = serde_json::from_slice(&out.stderr).unwrap();
    assert_eq!(e["error"]["code"], "project.locked");
    assert!(e["error"]["message"].as_str().unwrap().contains("project is open in"), "{e}");
}

#[test]
fn paused_agent_access_refuses_changes_until_resumed() {
    let (_d, lib) = setup();
    let (_server, app) = fake_app(&lib, false);
    json_out(&ove(&lib, &["app", "open", "Demo", "--background", "--json"]));
    app.lock().unwrap().paused = true;
    let rev = app.lock().unwrap().open.as_ref().unwrap().rev();

    let out = rename(&lib, "Paused");
    assert_eq!(out.status.code(), Some(1));
    let e: Value = serde_json::from_slice(&out.stderr).unwrap();
    assert_eq!(e["error"]["code"], "agent.paused");
    assert_eq!(app.lock().unwrap().open.as_ref().unwrap().rev(), rev, "the document is unchanged");
    // Reads go on.
    let v = json_out(&ove(&lib, &["app", "context", "--json"]));
    assert_eq!(v["agentAccessPaused"], true);

    app.lock().unwrap().paused = false;
    json_out(&rename(&lib, "Resumed"));
    assert_eq!(app.lock().unwrap().open.as_ref().unwrap().doc().project.name, "Resumed");
}

/// The examples of docs/cli/app.md, "Background mode".
#[test]
fn app_start_reports_a_running_app_and_a_missing_one() {
    let (_d, lib) = setup();
    // Not running and no app program next to `ove`: a clear refusal, nothing started.
    let out = ove(&lib, &["app", "start", "--background", "--json"]);
    assert_eq!(out.status.code(), Some(1));
    let e: Value = serde_json::from_slice(&out.stderr).unwrap();
    assert_eq!(e["error"]["code"], "app.notFound");

    let (_server, _app) = fake_app(&lib, false);
    let v = json_out(&ove(&lib, &["app", "start", "--background", "--json"]));
    assert_eq!((v["started"].as_bool(), v["window"].as_bool()), (Some(false), Some(false)));
    let out = ove(&lib, &["app", "start", "--background"]);
    assert!(String::from_utf8_lossy(&out.stdout).contains("already running in the background"));
}

/// One `ove mcp` call: starts the server, initialises, calls `tool` with `args`, returns the call's result.
fn mcp_call(lib: &Path, tool: &str, args: Value) -> Value {
    use std::io::{BufRead, BufReader, Write};
    let mut child = Command::new(env!("CARGO_BIN_EXE_ove"))
        .arg("--library")
        .arg(lib)
        .arg("mcp")
        .env_remove("OVE_LIBRARY")
        .env("OVE_APP_BIN", lib.join("no-such-app"))
        .env("OVE_MCP_HOLD_MS", "0")
        .stdin(std::process::Stdio::piped())
        .stdout(std::process::Stdio::piped())
        .stderr(std::process::Stdio::null())
        .spawn()
        .unwrap();
    let mut out = BufReader::new(child.stdout.take().unwrap());
    let mut result = Value::Null;
    for (id, (method, params)) in [
        ("initialize", json!({"protocolVersion": "2025-06-18", "clientInfo": {"name": "bg-test"}})),
        ("tools/call", json!({"name": tool, "arguments": args})),
    ]
    .into_iter()
    .enumerate()
    {
        let stdin = child.stdin.as_mut().unwrap();
        writeln!(stdin, "{}", json!({"jsonrpc": "2.0", "id": id, "method": method, "params": params})).unwrap();
        stdin.flush().unwrap();
        let mut reply = String::new();
        out.read_line(&mut reply).unwrap();
        result = serde_json::from_str::<Value>(&reply).unwrap()["result"].clone();
    }
    let _ = child.kill();
    let _ = child.wait();
    result
}

#[test]
fn an_agent_call_without_a_project_works_on_the_one_open_in_the_app() {
    let (_d, lib) = setup();
    let (_server, _app) = fake_app(&lib, false);
    // Nothing open in the app: the call must name a project.
    let r = mcp_call(&lib, "print_timeline", json!({}));
    assert_eq!(r["isError"], true, "{r}");
    assert!(r.to_string().contains("argument.missing"), "{r}");
    // With Demo open in the app (window closed, as in background mode), the same call works on it, as the tools'
    // description says ("optional when the session has a project: the open one in the app").
    json_out(&ove(&lib, &["app", "open", "Demo", "--background", "--json"]));
    let r = mcp_call(&lib, "print_timeline", json!({}));
    assert_eq!(r["isError"], false, "{r}");
    assert!(r.to_string().contains("Title"), "{r}");
}
