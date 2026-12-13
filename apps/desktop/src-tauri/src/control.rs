//! The control link (roadmap change 8): the `ove` command line and MCP server reach the running app through a
//! loopback port published in the library folder (`ove-control`). The app answers what it shows (`context`), opens
//! projects, drives the transport, and applies edits to the open project — the CLI cannot take the write lock while
//! the app holds it, so it sends its ops here and they become revisions of the app's session.

use std::path::Path;
use std::sync::Mutex;

use ove_core::ops::Op;
use ove_core::revision::{Actor, ActorKind, Source};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use specta::Type;
use tauri::{AppHandle, Manager, State};
use tauri_specta::Event;

use crate::AppState;
use crate::error::AppResult;
use crate::projects::{ProjectView, lock};
use crate::transport::TransportCommand;
use crate::worker::relock;

/// What the UI shows that only it knows: the selection and the viewer mode.
#[derive(Debug, Clone, Default, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct UiState {
    pub selection: Vec<String>,
    /// `timeline` or `source`.
    pub viewer: String,
}

#[derive(Default)]
pub struct Control {
    ui: Mutex<UiState>,
    server: Mutex<Option<ove_control::Server>>,
}

/// A project was opened from the command line: the UI switches to the editor.
#[derive(Debug, Clone, Serialize, Deserialize, Type, Event)]
pub struct RemoteOpened(pub ProjectView);

/// The UI reports its selection and viewer mode (for `ove app context`).
#[tauri::command]
#[specta::specta]
pub fn report_ui_state(control: State<'_, Control>, ui: UiState) -> AppResult<()> {
    *relock(&control.ui) = ui;
    Ok(())
}

fn refusal(code: &str, message: impl Into<String>) -> ove_control::Refusal {
    ove_control::Refusal::new(code, message)
}

fn same_bundle(a: &Path, b: &Path) -> bool {
    let c = |p: &Path| dunce::canonicalize(p).unwrap_or_else(|_| p.to_path_buf());
    c(a) == c(b)
}

pub fn context(app: &AppHandle) -> Value {
    let state = app.state::<AppState>();
    let project = lock(&state.projects.open).ok().and_then(|g| {
        g.as_ref().map(|p| {
            json!({"id": p.doc().project.id, "name": p.doc().project.name, "bundle": p.bundle(), "rev": p.rev(),
                   "aspectRatio": p.doc().project.aspect_ratio, "durationSeconds": p.doc().duration() as f64 / 1e6})
        })
    });
    let pb = relock(&state.engine.shared.state).clone();
    let fps = if pb.frame_rate > 0.0 { pb.frame_rate } else { 30.0 };
    let ui = relock(&app.state::<Control>().ui).clone();
    json!({
        "app": {"version": env!("CARGO_PKG_VERSION")},
        "project": project,
        "playback": {"seconds": pb.frame as f64 / fps, "frame": pb.frame, "frameRate": fps, "playing": pb.playing, "hasMedia": pb.has_media},
        "selection": ui.selection,
        "viewer": if ui.viewer.is_empty() { "timeline".to_string() } else { ui.viewer },
        // Background mode (add-workspace-modes-and-background-access): whether a window is open, whether the app keeps
        // running without one, and whether the person paused agent access.
        "window": app.get_webview_window("main").is_some(),
        "backgroundMode": crate::keep_running::enabled(app),
        "agentAccessPaused": crate::keep_running::is_paused(app),
    })
}

fn transport(app: &AppHandle, cmd: TransportCommand) -> Result<Value, ove_control::Refusal> {
    let state = app.state::<AppState>();
    state.engine.send(crate::engine::EngineMsg::Transport(cmd)).map_err(|e| refusal("app.engine", e.message))?;
    Ok(json!({}))
}

/// The open project, checked against the bundle and revision the caller computed its change from.
/// The open project, when it is the one the request names (and at the revision it expects).
fn check_open<'a>(
    p: Option<&'a mut ove_store::project::Project>,
    params: &Value,
) -> Result<&'a mut ove_store::project::Project, ove_control::Refusal> {
    let p = p.ok_or_else(|| refusal("app.noProject", "the app has no project open"))?;
    let bundle = params.get("bundle").and_then(Value::as_str).unwrap_or_default();
    if !same_bundle(Path::new(bundle), p.bundle()) {
        return Err(refusal("app.otherProject", format!("the app has {} open", p.doc().project.name)));
    }
    if let Some(r) = params.get("expectRev").and_then(Value::as_i64)
        && r != p.rev()
    {
        return Err(refusal("rev.changed", "the project changed in the app; recompute and try again"));
    }
    Ok(p)
}

/// The revision source of a change sent over the control link. Only the command line and its MCP server use the
/// link, so only `cli` and `mcp` are accepted (`cli` when absent): a caller cannot pass its change off as the
/// editor's (`gui`), the in-app assistant's (`agent`, which the assistant's own undo acts on) or a history step.
fn socket_source(params: &Value) -> Result<Source, ove_control::Refusal> {
    let Some(v) = params.get("source").filter(|v| !v.is_null()) else { return Ok(Source::Cli) };
    match serde_json::from_value::<Source>(v.clone()) {
        Ok(s @ (Source::Cli | Source::Mcp)) => Ok(s),
        _ => Err(refusal("source.invalid", format!("changes over the control link come from cli or mcp, not {v}"))),
    }
}

/// The actor of a change sent over the control link: as with the source, only the command line and its MCP server
/// use the link, so only the kinds `cli` and `mcp` are accepted (none when absent). Session, turn and client name
/// are the caller's own labels.
fn socket_actor(params: &Value) -> Result<Option<Actor>, ove_control::Refusal> {
    let Some(v) = params.get("actor").filter(|v| !v.is_null()) else { return Ok(None) };
    match serde_json::from_value::<Actor>(v.clone()) {
        Ok(a) if matches!(a.kind, ActorKind::Cli | ActorKind::Mcp) => Ok(Some(a)),
        _ => {
            Err(refusal("actor.invalid", format!("changes over the control link come from cli or mcp actors, not {v}")))
        }
    }
}

/// An edit from an agent session of the in-app chat carries the chat's turn id (`ove mcp --turn`, with
/// [`ove_control::CHAT_TURN_PREFIX`]): it is applied only while that chat's turn runs, on its own project, and the
/// revision is attributed to the turn, all under one lock (`LocalAgents::with_turn`). Other turn ids are the
/// caller's own labels: `f` just runs. `f` applies the edit and returns its value and the new revision.
fn in_turn<T>(
    app: &AppHandle,
    actor: Option<&Actor>,
    bundle: &Path,
    f: impl FnOnce() -> Result<(T, Option<i64>), ove_control::Refusal>,
) -> Result<T, ove_control::Refusal> {
    let Some(t) = actor.and_then(|a| a.turn.as_deref()).filter(|t| t.starts_with(ove_control::CHAT_TURN_PREFIX)) else {
        return f().map(|(v, _)| v);
    };
    let agents = app
        .try_state::<crate::local_agent::LocalAgents>()
        .ok_or_else(|| refusal("turn.unknown", "not an assistant session of this app"))?;
    agents.with_turn(t, bundle, f)
}

/// A failed open: another process holding the project is `project.locked` and names the holder.
fn open_refusal(message: &str) -> ove_control::Refusal {
    if message.starts_with("project is open in") {
        refusal("project.locked", message)
    } else {
        refusal("project.open", message)
    }
}

/// The `rate` of a `rate` request: one of the supported playback rates, else a refusal that lists them.
fn rate_param(params: &Value) -> Result<f64, ove_control::Refusal> {
    let rate = params.get("rate").and_then(Value::as_f64).ok_or_else(|| refusal("argument.missing", "rate"))?;
    ove_playback::supported_rate(rate).map_err(|e| refusal("rate.unsupported", e))
}

fn handle(app: &AppHandle, method: &str, params: Value) -> Result<Value, ove_control::Refusal> {
    // The person paused agent access (tray or editor): changes are refused until they resume; reads go on.
    if crate::keep_running::is_paused(app) && crate::keep_running::is_write(method, &params) {
        return Err(crate::keep_running::paused_refusal());
    }
    match method {
        "context" => Ok(context(app)),
        "open" => {
            let bundle =
                params.get("bundle").and_then(Value::as_str).ok_or_else(|| refusal("argument.missing", "bundle"))?;
            // `background: true`: open without bringing a window forward (with no window, the project opens headless).
            let background = params.get("background").and_then(Value::as_bool).unwrap_or(false);
            // Takes its turn with the editor's own project commands.
            let v = tauri::async_runtime::block_on(crate::projects::open_project(app.clone(), bundle.to_string()))
                .map_err(|e| open_refusal(&e.message))?;
            let name = v.name.clone();
            let _ = RemoteOpened(v).emit(app);
            if !background {
                if let Some(w) = app.get_webview_window("main") {
                    let _ = w.unminimize();
                    let _ = w.set_focus();
                } else {
                    // Background mode closed the window: open it again, as the tray's Open does (back in the Dock on
                    // macOS). Windows are made on the main thread.
                    let handle = app.clone();
                    let _ = app.run_on_main_thread(move || crate::keep_running::open_window(&handle));
                }
            }
            if background {
                crate::keep_running::agent_edited(app, &name);
            }
            Ok(context(app))
        }
        "seek" => {
            let s = params.get("seconds").and_then(Value::as_f64).filter(|s| s.is_finite() && *s >= 0.0);
            let s = s.ok_or_else(|| refusal("argument.invalid", "seconds"))?;
            let fps = relock(&app.state::<AppState>().engine.shared.state).frame_rate;
            let frame = (s * if fps > 0.0 { fps } else { 30.0 }).round() as u32;
            transport(app, TransportCommand::SeekFrame { frame })
        }
        "play" => transport(app, TransportCommand::Play),
        "pause" => transport(app, TransportCommand::Pause),
        // Playback rate for agents (add-viewer-interaction-and-text-fills): unsupported rates are refused with the
        // supported ones.
        "rate" => transport(app, TransportCommand::SetRate { rate: rate_param(&params)? }),
        // An agent asks to spend: the person answers a price card (the answer goes only to this caller).
        "confirm_spend" => crate::spend::confirm_spend(app, params),
        // An over-budget request waits for the person: the window shows it (extend-ai-generation-actions D5).
        "generation_waiting" => crate::ai_actions::waiting_notice(app, params),
        // Background tasks: `ove tasks` and the agent tools list_tasks, wait_tasks and cancel_task.
        "tasks" => crate::background::tasks_method(&app.state::<AppState>().tasks, &params),
        // An external agent says what it reads (the live activity display).
        "notify" => crate::activity::notify(app, params),
        // A command line built without speech recognition asks the app to transcribe (add-transcript-editing 5.6);
        // the transcript is cached in the project, where the caller reads it.
        "transcribe" => ove_tools::tools::transcript::transcribe_for_link(&params)
            .map_err(|f| ove_control::Refusal::new(f.code, f.message)),
        "apply" => {
            let ops: Vec<Op> = serde_json::from_value(params.get("ops").cloned().unwrap_or(Value::Null))
                .map_err(|e| refusal("ops.invalid", e.to_string()))?;
            let source = socket_source(&params)?;
            let actor = socket_actor(&params)?;
            let summary = params.get("summary").and_then(Value::as_str).map(str::to_string);
            let state = app.state::<AppState>();
            let mut g = lock(&state.projects.open).map_err(|e| refusal("app.busy", e.message))?;
            let p = check_open(g.as_mut(), &params)?;
            let bundle = p.bundle().to_path_buf();
            let who = actor.clone();
            in_turn(app, who.as_ref(), &bundle, || {
                let before = p.rev();
                p.apply_as(ops, source, summary, actor).map_err(|e| refusal(e.code(), e.to_string()))?;
                Ok(((), (p.rev() != before).then(|| p.rev())))
            })?;
            crate::projects::emit_agent_change(app, p);
            crate::keep_running::agent_edited(app, &p.doc().project.name);
            Ok(json!({"rev": p.rev()}))
        }
        "restore" => {
            let rev = params.get("rev").and_then(Value::as_i64).ok_or_else(|| refusal("argument.missing", "rev"))?;
            let state = app.state::<AppState>();
            let mut g = lock(&state.projects.open).map_err(|e| refusal("app.busy", e.message))?;
            let p = check_open(g.as_mut(), &params)?;
            let c = p.restore_as(rev, Source::Undo).map_err(|e| refusal(e.code(), e.to_string()))?;
            crate::projects::emit_agent_change(app, p);
            Ok(match c {
                Some(c) => json!({"rev": c.record.rev, "summary": c.record.summary}),
                None => json!({"rev": null}),
            })
        }
        "undo" => {
            // Selective undo of the caller's revisions (agents' `undo_timeline` / `undo_my_changes`).
            let revs: Vec<i64> = serde_json::from_value(params.get("revs").cloned().unwrap_or(Value::Null))
                .map_err(|e| refusal("argument.invalid", format!("revs: {e}")))?;
            // The caller's own revisions that are not reverted (older callers send none).
            let ours: Vec<i64> = match params.get("ours") {
                Some(v) if !v.is_null() => {
                    serde_json::from_value(v.clone()).map_err(|e| refusal("argument.invalid", format!("ours: {e}")))?
                }
                _ => Vec::new(),
            };
            let actor = socket_actor(&params)?;
            let summary = params.get("summary").and_then(Value::as_str).unwrap_or("undo").to_string();
            let state = app.state::<AppState>();
            let mut g = lock(&state.projects.open).map_err(|e| refusal("app.busy", e.message))?;
            let p = check_open(g.as_mut(), &params)?;
            let bundle = p.bundle().to_path_buf();
            let who = actor.clone();
            let rev = in_turn(app, who.as_ref(), &bundle, || {
                let rev = ove_tools::ctx::undo_on(p, &revs, &ours, summary, actor)
                    .map_err(|f| refusal(&f.code, f.message))?;
                Ok((rev, Some(rev)))
            })?;
            crate::projects::emit_agent_change(app, p);
            Ok(json!({"rev": rev}))
        }
        // The end-to-end suite only (debug build, OVE_E2E_DIALOGS): the tray menu, which WebDriver cannot click.
        "debug.tray" if crate::keep_running::test_hooks_enabled() => {
            let id = params.get("id").and_then(Value::as_str).unwrap_or("state");
            if id != "state" {
                crate::keep_running::on_menu(app, id);
            }
            Ok(crate::keep_running::debug_state(app))
        }
        other => Err(refusal("method.unknown", format!("unknown method {other}"))),
    }
}

/// Starts the control link for the app's library. Failure only disables the link (logged).
pub fn start(app: &AppHandle) {
    app.manage(Control::default());
    // Off the main thread: writing the endpoint into a library on an external or network volume can wait for macOS to
    // ask the person for access, and on the main thread that wait held the window back (no window, only the prompt).
    let app = app.clone();
    let spawned = std::thread::Builder::new().name("control-start".into()).spawn(move || {
        let root = match ove_store::library::resolve_library(None) {
            Ok(r) => r,
            Err(e) => {
                tracing::warn!(error = %e, "no library; the command line cannot reach the app");
                return;
            }
        };
        let h = app.clone();
        match ove_control::serve(&root, env!("CARGO_PKG_VERSION"), std::sync::Arc::new(move |m, p| handle(&h, m, p))) {
            Ok(s) => {
                *relock(&app.state::<Control>().server) = Some(s);
            }
            Err(e) => tracing::warn!(error = %e, "control link could not start"),
        }
    });
    if let Err(e) = spawned {
        tracing::warn!(error = %e, "control link could not start");
    }
}

/// Stops the link and removes the endpoint file.
pub fn stop(app: &AppHandle) {
    if let Some(c) = app.try_state::<Control>() {
        relock(&c.server).take();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_unsupported_rate_is_refused_with_the_supported_ones() {
        assert_eq!(rate_param(&json!({"rate": 1.5})).unwrap(), 1.5);
        let r = rate_param(&json!({"rate": 7})).unwrap_err();
        assert_eq!(r.code, "rate.unsupported");
        assert!(r.message.contains("supported rates: 0.5, 1, 1.25, 1.5, 2"), "{}", r.message);
        assert_eq!(rate_param(&json!({})).unwrap_err().code, "argument.missing");
    }

    #[test]
    fn socket_changes_are_cli_or_mcp_only() {
        assert_eq!(socket_source(&json!({})).unwrap(), Source::Cli);
        assert_eq!(socket_source(&json!({"source": null})).unwrap(), Source::Cli);
        assert_eq!(socket_source(&json!({"source": "cli"})).unwrap(), Source::Cli);
        assert_eq!(socket_source(&json!({"source": "mcp"})).unwrap(), Source::Mcp);
        for spoofed in ["gui", "agent", "undo", "redo", "restore", "migration", "nonsense"] {
            let e = socket_source(&json!({"source": spoofed})).unwrap_err();
            assert_eq!(e.code, "source.invalid", "{spoofed}");
        }
        assert!(socket_source(&json!({"source": 3})).is_err());
    }

    #[test]
    fn socket_actors_are_cli_or_mcp_only() {
        assert_eq!(socket_actor(&json!({})).unwrap(), None);
        let a = socket_actor(&json!({"actor": {"kind": "mcp", "session": "s", "client": "c"}})).unwrap().unwrap();
        assert_eq!((a.kind, a.session.as_deref(), a.client.as_deref()), (ActorKind::Mcp, Some("s"), Some("c")));
        for spoofed in ["user", "assistant", "template", "generation"] {
            assert_eq!(socket_actor(&json!({"actor": {"kind": spoofed}})).unwrap_err().code, "actor.invalid");
        }
    }
}
