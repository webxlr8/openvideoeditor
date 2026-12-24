//! Chat through an agent installed on this computer, over the Agent Client Protocol (add-local-agents-and-onboarding
//! design D5). The chat panel, its records, turn summaries, Show and Undo this turn are the same as for the built-in
//! assistant; only who answers differs.
//!
//! - One agent session per chat, started on the chat's first turn. Its only MCP server is `ove mcp` pinned to the
//!   open project with a chat turn id (`--turn`, made by [`ove_control::new_chat_turn`]), under a name of its own
//!   (`ove-chat-…`), so a server the person registered with the agent (Connect's `openvideoeditor`) is never one
//!   the chat grants. Such a session edits only through the app; the control link admits an edit that carries the
//!   id only while that chat's turn runs, on its own project, and attributes the revision to the turn, in one step
//!   ([`LocalAgents::with_turn`]; design D6 layer 3).
//! - A turn that does not end normally (Stop, a limit, an error) ends its session, so a tool call still in flight
//!   can never be admitted into the next turn: the next turn starts a new session with a new id, and gets the
//!   conversation so far as context. A session left idle for [`IDLE`], or when the person chooses another
//!   assistant, ends too.
//! - The harmless-agent rules of the client (no file system, no terminal, permissions only for the app's tools, an
//!   empty working folder, a time limit, Stop, the agent's own switches) are in [`ove_agents::acp`].
//! - Subscription agents report no cost: such a turn shows "uses your <agent> plan" where a price would be, or, when
//!   the agent finds an API key in its environment, says the turn is billed to that key.

use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use ove_agent::{ChatStore, Mention, Record};
use ove_agents::acp::{self, AcpError, Allow, Event, McpServer, Session, Stop};
use serde_json::json;
use tauri::{AppHandle, Manager};
use tauri_specta::Event as _;

use crate::assistant::{AgentUiEvent, DownloadProgress};
use crate::worker::relock;

/// An agent session nobody chatted with for this long ends.
pub const IDLE: Duration = Duration::from_secs(10 * 60);

/// A turn's link to the edits that arrive from its MCP server (keyed by the session's turn id).
struct TurnLink {
    bundle: PathBuf,
    running: bool,
    revs: Vec<i64>,
}

struct Live {
    agent_id: String,
    bundle: PathBuf,
    token: String,
    allow: Allow,
    session: Session,
    /// The Claude sign-in it was started with (`ove_agents::profile`): another choice needs another session.
    profile: Option<PathBuf>,
    turns: usize,
    last_used: Instant,
}

/// The local-agent sessions of the app.
#[derive(Default)]
pub struct LocalAgents {
    /// Idle sessions, by chat id.
    sessions: Mutex<HashMap<String, Live>>,
    links: Mutex<HashMap<String, TurnLink>>,
    /// The sessions running turns hold (taken out of `sessions`), by chat id: ended on the app's exit.
    running: Mutex<HashMap<String, ove_agents::Killer>>,
    /// Agents whose last start failed for sign-in (by id), until a session starts.
    needs_sign_in: Mutex<HashSet<String>>,
}

impl LocalAgents {
    /// Applies an edit that carries `token`, if the token's turn is running on `bundle`: `f` applies it and returns
    /// its value and the revision it made, which is attributed to the turn. Checking, applying and attributing happen
    /// under one lock, so the turn cannot end in between.
    pub fn with_turn<T>(
        &self,
        token: &str,
        bundle: &Path,
        f: impl FnOnce() -> Result<(T, Option<i64>), ove_control::Refusal>,
    ) -> Result<T, ove_control::Refusal> {
        let mut links = relock(&self.links);
        let link = match links.get_mut(token) {
            Some(l) if l.running && same_bundle(&l.bundle, bundle) => l,
            Some(l) if l.running => {
                return Err(ove_control::Refusal::new(
                    "turn.otherProject",
                    "this assistant session works on another project",
                ));
            }
            Some(_) => {
                return Err(ove_control::Refusal::new(
                    "turn.notRunning",
                    "the assistant's turn has ended; edits are made during a turn only",
                ));
            }
            None => return Err(ove_control::Refusal::new("turn.unknown", "not an assistant session of this app")),
        };
        let (value, rev) = f()?;
        if let Some(r) = rev {
            link.revs.push(r);
        }
        Ok(value)
    }

    pub fn needs_sign_in(&self, agent_id: &str) -> bool {
        relock(&self.needs_sign_in).contains(agent_id)
    }

    /// Records what the agent's own status command said about signing in (see `agents::agent_sign_in`).
    pub fn set_needs_sign_in(&self, agent_id: &str, needs: bool) {
        let mut s = relock(&self.needs_sign_in);
        if needs {
            s.insert(agent_id.to_string());
        } else {
            s.remove(agent_id);
        }
    }

    /// Ends the sessions nobody chatted with for `idle` (all idle ones with zero).
    pub fn close_idle(&self, idle: Duration) {
        let ended: Vec<Live> = {
            let mut s = relock(&self.sessions);
            let old: Vec<String> =
                s.iter().filter(|(_, l)| l.last_used.elapsed() >= idle).map(|(k, _)| k.clone()).collect();
            old.iter().filter_map(|k| s.remove(k)).collect()
        };
        for mut live in ended {
            relock(&self.links).remove(&live.token);
            live.session.close();
            tracing::info!(agent = %live.agent_id, "an idle local agent session ended");
        }
    }

    /// Ends every agent process, those of running turns included (the app's exit).
    pub fn close_all(&self) {
        for (_, k) in relock(&self.running).drain() {
            k.kill();
        }
        let all: Vec<Live> = relock(&self.sessions).drain().map(|(_, l)| l).collect();
        for mut live in all {
            live.session.close();
        }
        relock(&self.links).clear();
    }
}

/// Ends idle sessions every minute (see [`IDLE`]).
pub fn start_reaper(app: &AppHandle) {
    let app = app.clone();
    let _ = std::thread::Builder::new().name("local-agent-idle".into()).spawn(move || {
        // Reads the login shell's search path now, off the UI thread, so finding node and the agents is quick later.
        let _ = ove_agents::Env::from_process();
        loop {
            std::thread::sleep(Duration::from_secs(60));
            if let Some(agents) = app.try_state::<LocalAgents>() {
                agents.close_idle(IDLE);
            }
        }
    });
}

/// Ends a running turn's link when dropped, a panic included: no edit is admitted for it afterwards, and the app's
/// exit no longer needs to end its session.
struct TurnGuard<'a> {
    agents: &'a LocalAgents,
    chat: String,
    token: Option<String>,
}

impl TurnGuard<'_> {
    /// Ends the turn: no more edits for it. Returns the revisions it made.
    fn end(&mut self) -> Vec<i64> {
        relock(&self.agents.running).remove(&self.chat);
        let Some(token) = self.token.take() else { return Vec::new() };
        relock(&self.agents.links)
            .get_mut(&token)
            .map(|l| {
                l.running = false;
                std::mem::take(&mut l.revs)
            })
            .unwrap_or_default()
    }
}

impl Drop for TurnGuard<'_> {
    fn drop(&mut self) {
        self.end();
    }
}

fn same_bundle(a: &Path, b: &Path) -> bool {
    ove_tools::bundle::same_bundle(a, b)
}

/// Test hook: start stand-in programs instead of agents (`OVE_AGENT_OVERRIDE` = a list of
/// `{"id": "claude", "program": "…", "args": […]}`, or one such object), only in debug builds or with
/// `OVE_DEV_ENDPOINTS=1`, like the other development endpoints. Used by the app end-to-end suite.
pub fn override_launch(id: &str) -> Option<acp::Launch> {
    if !(cfg!(debug_assertions) || std::env::var("OVE_DEV_ENDPOINTS").is_ok_and(|v| v == "1")) {
        return None;
    }
    let v: serde_json::Value = serde_json::from_str(&std::env::var("OVE_AGENT_OVERRIDE").ok()?).ok()?;
    let list = if v.is_array() { v.as_array().cloned().unwrap_or_default() } else { vec![v] };
    let o = list.into_iter().find(|o| o["id"].as_str() == Some(id))?;
    Some(acp::Launch {
        program: PathBuf::from(o["program"].as_str().unwrap_or_default()),
        args: o["args"]
            .as_array()
            .map(|a| a.iter().filter_map(|x| x.as_str().map(str::to_string)).collect())
            .unwrap_or_default(),
        ..acp::Launch::default()
    })
}

fn launch_for(spec: &ove_agents::AgentSpec) -> Result<acp::Launch, String> {
    if let Some(l) = override_launch(spec.id) {
        return Ok(l);
    }
    let env = ove_agents::Env::from_process();
    let found = ove_agents::detect(spec, &env, &ove_agents::Limits::default());
    let program = found.path.map(PathBuf::from);
    ove_agents::launch(spec, program.as_deref(), &env).ok_or_else(|| match program {
        None => format!("{} is not installed on this computer.", spec.name),
        Some(_) => format!("{}.", ove_agents::adapter::needs_node(spec)),
    })
}

/// The tools the chat's server offers (`ove mcp --project … --turn <chat turn>`, [`ove_tools::in_chat`]): the only
/// ones a permission request is granted for.
pub fn app_tools() -> Vec<String> {
    ove_tools::TOOLS.iter().filter(|t| ove_tools::in_chat(t)).map(|t| t.name.to_string()).collect()
}

/// The API key variable in the app's environment (which the agent inherits) that makes `spec` bill an API account
/// instead of the person's plan, if any.
pub fn api_key_env(spec: &ove_agents::AgentSpec) -> Option<String> {
    ove_agents::api_key_in_env(spec, |k| std::env::var(k).ok()).map(str::to_string)
}

/// What a turn needs to know.
pub struct TurnInput {
    pub chat_id: String,
    pub agent_id: String,
    pub text: String,
    /// What the message mentioned, resolved when it was sent.
    pub mentions: Vec<Mention>,
    pub bundle: PathBuf,
    pub max_tool_calls: usize,
    pub max_duration: Duration,
    pub cancel: Arc<AtomicBool>,
}

fn emit(app: &AppHandle, e: AgentUiEvent) {
    let _ = e.emit(app);
}

/// The earlier conversation of a chat, for an agent session that starts after it (the agent did not see it).
fn earlier(records: &[Record]) -> Option<String> {
    let mut lines = Vec::new();
    for r in records {
        match r {
            Record::User { text, .. } => lines.push(format!("Person: {text}")),
            Record::Assistant { blocks, .. } => {
                for b in blocks {
                    if let Some(t) = b["text"].as_str().filter(|t| !t.trim().is_empty()) {
                        lines.push(format!("Assistant: {t}"));
                    }
                }
            }
            _ => {}
        }
    }
    if lines.is_empty() {
        return None;
    }
    let mut text = String::new();
    for l in lines.iter().rev() {
        if text.len() + l.len() > 8000 {
            break;
        }
        text = format!("{l}\n{text}");
    }
    Some(text)
}

/// The message as the agent gets it: what it mentions (the printed lines, media rows and skills, as text), then the
/// words. Pictures are not attached; the agent can look with its own tools.
fn prompt_text(text: &str, mentions: &[Mention]) -> String {
    if mentions.is_empty() {
        return text.to_string();
    }
    let mut out = String::from("The person mentions:\n");
    for m in mentions {
        let rev = m.rev.map(|r| format!(" (rev {r})")).unwrap_or_default();
        out.push_str(&format!("- {} {}{rev}:\n{}\n", m.kind, m.label, m.excerpt.trim_end()));
    }
    out.push_str(&format!("\n{text}"));
    out
}

/// What the chat shows while an agent starts.
fn starting(spec: &ove_agents::AgentSpec) -> String {
    format!("Starting {}…", spec.name)
}

/// What the chat shows while an agent's connector downloads (the UI words it from the progress).
fn downloading(spec: &ove_agents::AgentSpec) -> String {
    format!("Downloading {}'s connector (one time)…", spec.name)
}

/// Downloads the chat's npm connector for `spec` when npm does not have it yet, as a step of its own before the
/// agent starts: the chat shows its progress, and the start's time limit does not include it. Stop ends it.
fn download_connector(app: &AppHandle, spec: &ove_agents::AgentSpec, cancel: &AtomicBool) -> Result<(), AcpError> {
    if override_launch(spec.id).is_some() {
        return Ok(());
    }
    let env = ove_agents::Env::from_process();
    if ove_agents::adapter::needs_download(spec, &env) != Some(true) {
        return Ok(());
    }
    tracing::info!(agent = spec.id, "downloading the agent's connector before its first start");
    let mut report = |p: ove_agents::adapter::Progress| {
        emit(
            app,
            AgentUiEvent::Status { message: downloading(spec), progress: Some(DownloadProgress::new(spec.name, p)) },
        );
    };
    ove_agents::adapter::download(spec, &env, cancel, &mut report)?;
    emit(app, AgentUiEvent::Status { message: starting(spec), progress: None });
    Ok(())
}

/// Asks Claude's own status command first: signed out, the chat says so at once instead of after a download and a
/// start. Not Codex's: it says "not logged in" to people who use a provider of their own, which works.
fn check_sign_in(spec: &ove_agents::AgentSpec) -> Result<(), AcpError> {
    if spec.id != "claude" || override_launch(spec.id).is_some() || api_key_env(spec).is_some() {
        return Ok(());
    }
    let program = ove_agents::find_program(spec.programs, &ove_agents::Env::from_process());
    match program.and_then(|p| ove_agents::signed_in(spec, &p)) {
        Some(false) => Err(AcpError::SignIn { message: "its status command says it is signed out".into() }),
        _ => Ok(()),
    }
}

/// Runs one turn in the chat's agent session (starting the session first when needed). Appends the turn to the
/// chat log and reports it through `agentUiEvent`, like the built-in assistant.
pub fn run_turn(app: &AppHandle, t: TurnInput) {
    let started = Instant::now();
    let agents = app.state::<LocalAgents>();
    let store = ChatStore::for_bundle(&t.bundle);
    let Some(spec) = ove_agents::agent(&t.agent_id) else {
        emit(
            app,
            AgentUiEvent::Error { code: "agent.unknown".into(), message: "That assistant is not supported.".into() },
        );
        return;
    };
    let turn_id = ove_agent::agent::new_turn_id();
    let now = ove_core::Clock::now_ms(&ove_core::SystemClock);
    let history = store.records(&t.chat_id);
    let _ = store.append(&t.chat_id, &Record::User { id: turn_id.clone(), text: t.text.clone(), time: now });
    if !t.mentions.is_empty() {
        let _ = store.append(&t.chat_id, &Record::Mentions { turn: turn_id.clone(), mentions: t.mentions.clone() });
    }
    store.touch(&t.chat_id, spec.name);
    emit(app, AgentUiEvent::TurnStarted { chat_id: t.chat_id.clone() });
    let billing = api_key_env(spec);
    let done = Done { app, store: &store, t: &t, spec, turn_id: &turn_id, started, api_key_env: billing };

    // The chat's session: reused while it is the same agent and project, else (re)started. It is taken out of the map
    // for the turn, so the map is never locked while the agent works.
    let previous = relock(&agents.sessions).remove(&t.chat_id);
    let mut live = match previous {
        Some(l)
            if l.agent_id == t.agent_id
                && l.profile == ove_agents::profile::chosen()
                && same_bundle(&l.bundle, &t.bundle)
                && l.last_used.elapsed() < IDLE =>
        {
            l
        }
        other => {
            if let Some(mut old) = other {
                relock(&agents.links).remove(&old.token);
                old.session.close();
            }
            emit(app, AgentUiEvent::Status { message: starting(spec), progress: None });
            let started = check_sign_in(spec)
                .and_then(|()| download_connector(app, spec, &t.cancel))
                .and_then(|()| start_session(spec, &t.bundle, &t.cancel));
            match started {
                Ok(live) => {
                    relock(&agents.needs_sign_in).remove(spec.id);
                    live
                }
                Err(AcpError::Cancelled) => {
                    done.finish("", None, true);
                    return;
                }
                Err(e) => {
                    if matches!(e, AcpError::SignIn { .. }) {
                        relock(&agents.needs_sign_in).insert(spec.id.to_string());
                    }
                    done.finish("", Some(failure(spec, &e)), false);
                    return;
                }
            }
        }
    };
    let token = live.token.clone();
    relock(&agents.running).insert(t.chat_id.clone(), live.session.killer());
    relock(&agents.links).insert(token.clone(), TurnLink { bundle: t.bundle.clone(), running: true, revs: Vec::new() });
    let mut guard = TurnGuard { agents: &agents, chat: t.chat_id.clone(), token: Some(token.clone()) };

    let mut prompt = prompt_text(&t.text, &t.mentions);
    if live.turns == 0
        && let Some(e) = earlier(&history)
    {
        prompt = format!("Earlier in this conversation:\n{e}\nNow: {prompt}");
    }
    live.turns += 1;

    let mut text = String::new();
    let mut tools = 0usize;
    let mut over_limit = false;
    let cancel = t.cancel.clone();
    let allow = live.allow.clone();
    let result = live.session.prompt(&prompt, t.max_duration, &cancel, &mut |e| match e {
        Event::Text(s) => {
            text.push_str(&s);
            emit(app, AgentUiEvent::TextDelta { text: s });
        }
        Event::Thought(s) => emit(app, AgentUiEvent::ThinkingDelta { text: s }),
        Event::ToolStarted { id, title, .. } => {
            tools += 1;
            if tools > t.max_tool_calls && !over_limit {
                // Layer 6: the turn's step cap, as for the built-in assistant.
                over_limit = true;
                cancel.store(true, Ordering::SeqCst);
            }
            let label = tool_label(&allow, &title);
            let _ = store.append(&t.chat_id, &Record::AgentTool { id: id.clone(), title: label.clone(), ok: None });
            emit(app, AgentUiEvent::ToolCall { id, name: title, label });
        }
        Event::ToolStatus { id, status } if status == "completed" || status == "failed" => {
            let ok = status == "completed";
            let _ = store.append(&t.chat_id, &Record::AgentTool { id: id.clone(), title: String::new(), ok: Some(ok) });
            emit(app, AgentUiEvent::ToolResult { id, ok, summary: if ok { String::new() } else { "failed".into() } });
        }
        Event::ToolStatus { .. } | Event::Plan(_) => {}
        Event::Refused { what } => {
            let id = format!("refused-{}", ove_agent::agent::new_turn_id());
            let label = format!("Not allowed: {what}");
            let _ =
                store.append(&t.chat_id, &Record::AgentTool { id: id.clone(), title: label.clone(), ok: Some(false) });
            emit(app, AgentUiEvent::ToolCall { id: id.clone(), name: "refused".into(), label });
            emit(app, AgentUiEvent::ToolResult { id, ok: false, summary: "refused".into() });
        }
    });

    // The turn is over: no more edits for it.
    let revs = guard.end();
    // Only a turn that ended normally keeps its session: after Stop, a limit or an error a tool call may still be on
    // its way, and with a new session (and turn id) it can never count for the next turn.
    let keep = matches!(result, Ok(Stop::Reason(_))) && !over_limit;
    let failed = match &result {
        Err(e) => {
            if matches!(e, AcpError::SignIn { .. }) {
                relock(&agents.needs_sign_in).insert(spec.id.to_string());
            }
            if let AcpError::Agent(m) = e {
                text.truncate(without_error(&text, m).len());
            }
            Some(failure(spec, e))
        }
        Ok(_) => None,
    };
    if keep {
        live.last_used = Instant::now();
        relock(&agents.sessions).insert(t.chat_id.clone(), live);
    } else {
        relock(&agents.links).remove(&token);
        live.session.close();
    }
    if !revs.is_empty() {
        let _ = store.append(&t.chat_id, &Record::Revisions { turn: turn_id.clone(), revs });
    }
    let stopped = matches!(result, Ok(Stop::Cancelled));
    let note = if over_limit {
        Some(format!("Stopped after {} tool calls (Max requests per turn in Settings → Assistant).", t.max_tool_calls))
    } else {
        failed
    };
    done.finish(&text, note, stopped);
}

/// The agent's answer without the error it ends in: some (Codex at its usage limit) say it as text and as the turn's
/// error, and the chat shows the error itself.
fn without_error<'a>(text: &'a str, error: &str) -> &'a str {
    match text.trim_end().strip_suffix(error.trim()) {
        Some(rest) if !error.trim().is_empty() => rest.trim_end(),
        _ => text,
    }
}

/// The chip text for an agent's tool call: the app's own tools read as the built-in assistant words them.
fn tool_label(allow: &Allow, title: &str) -> String {
    match allow.tool_in_title(title) {
        Some(tool) => ove_agent::tools::label(tool, &json!({})),
        // Claude's own step of finding which of its tools to use.
        None if title == "ToolSearch" => "Looking up its tools".into(),
        None => title.to_string(),
    }
}

fn failure(spec: &ove_agents::AgentSpec, e: &AcpError) -> String {
    match e {
        AcpError::SignIn { message } => {
            // The agent's own text ("Could not resolve authentication method. Expected one of apiKey, …") goes to the
            // log; the person gets what to do.
            tracing::warn!(agent = spec.id, detail = %message, "the agent needs its person to sign in");
            format!(
                "{} needs you to sign in. Open Terminal, run `{}` and sign in there, then send your message again.",
                spec.name,
                spec.programs.first().copied().unwrap_or(spec.id)
            )
        }
        AcpError::Start(m) => format!("{} could not be started: {m}", spec.name),
        // The agent's own sentence ("You've hit your usage limit…"), as it said it.
        AcpError::Agent(m) => format!("{}: {m}", spec.name),
        other => format!("{}: {other}", spec.name),
    }
}

/// What every turn ends with: its records and `TurnDone`.
struct Done<'a> {
    app: &'a AppHandle,
    store: &'a ChatStore,
    t: &'a TurnInput,
    spec: &'a ove_agents::AgentSpec,
    turn_id: &'a str,
    started: Instant,
    api_key_env: Option<String>,
}

impl Done<'_> {
    fn finish(&self, text: &str, note: Option<String>, stopped: bool) {
        let (store, t, spec) = (self.store, self.t, self.spec);
        let duration_ms = self.started.elapsed().as_millis() as u64;
        if !text.trim().is_empty() {
            let _ = store.append(
                &t.chat_id,
                &Record::Assistant {
                    message_id: format!("{}_a", self.turn_id),
                    model: spec.name.into(),
                    blocks: vec![json!({"type": "text", "text": text})],
                },
            );
        }
        let is_error = note.is_some() && text.trim().is_empty() && !stopped;
        let _ = store.append(
            &t.chat_id,
            &Record::Result {
                is_error,
                duration_ms,
                cost_usd: 0.0,
                text: if is_error { note.clone().unwrap_or_default() } else { String::new() },
                thread_usage: ove_agent::Usage::default(),
                time: ove_core::Clock::now_ms(&ove_core::SystemClock),
                note: if is_error { None } else { note.clone() },
                plan: Some(spec.name.into()),
                api_key_env: self.api_key_env.clone(),
            },
        );
        store.touch(&t.chat_id, spec.name);
        if is_error && let Some(n) = &note {
            emit(self.app, AgentUiEvent::Error { code: "agent.failed".into(), message: n.clone() });
        }
        emit(
            self.app,
            AgentUiEvent::TurnDone {
                chat_id: t.chat_id.clone(),
                stopped,
                duration_ms: duration_ms as f64,
                input_tokens: 0.0,
                output_tokens: 0.0,
                cache_read_tokens: 0.0,
                cost_usd: 0.0,
                note,
                plan: Some(spec.name.into()),
                api_key_env: self.api_key_env.clone(),
            },
        );
    }
}

fn start_session(spec: &ove_agents::AgentSpec, bundle: &Path, cancel: &AtomicBool) -> Result<Live, AcpError> {
    let profile = ove_agents::profile::chosen();
    let launch = launch_for(spec).map_err(AcpError::Start)?;
    let library = ove_store::library::resolve_library(None).map_err(|e| AcpError::Start(e.to_string()))?;
    let token = ove_control::new_chat_turn();
    // The session's own server name, never the one the person may have registered with the agent.
    let name = ove_control::new_chat_turn();
    let name = format!("ove-chat-{}", &name[ove_control::CHAT_TURN_PREFIX.len()..][..8]);
    let server = McpServer {
        name: name.clone(),
        command: crate::agents::ove_program(&ove_agents::Env::from_process()),
        args: vec![
            "--library".into(),
            library.display().to_string(),
            "mcp".into(),
            "--project".into(),
            bundle.display().to_string(),
            "--turn".into(),
            token.clone(),
        ],
    };
    let allow = Allow { server: name, tools: app_tools() };
    // The connector was downloaded first ([`download_connector`]); when npm's cache could not be read, starting may
    // still download it, so the start gets more time than a step.
    let start = || Session::start(&launch, &server, allow.clone(), Duration::from_secs(180), cancel);
    let session = match start() {
        Err(AcpError::Exited { stderr }) => match acp::start_problem(&stderr) {
            // A half-written download of the connector in npm's cache (`_npx/<hash>` without its package.json, usually
            // left by a full disk) fails every later start: remove that one folder and start again, once.
            Some(acp::StartProblem::BrokenNpxCache(dir)) if dir.is_dir() && !dir.join("package.json").exists() => {
                tracing::warn!(folder = %dir.display(), "removing an incomplete npx download and starting the agent again");
                std::fs::remove_dir_all(&dir).map_err(|e| {
                    AcpError::Start(format!(
                        "the incomplete connector download {} could not be removed: {e}",
                        dir.display()
                    ))
                })?;
                start()?
            }
            _ => return Err(AcpError::Exited { stderr }),
        },
        r => r?,
    };
    tracing::info!(agent = spec.id, session = %session.session_id, name = %session.agent_name, mode = ?session.mode, "local agent session started");
    Ok(Live {
        agent_id: spec.id.into(),
        bundle: bundle.to_path_buf(),
        token,
        allow,
        session,
        profile,
        turns: 0,
        last_used: Instant::now(),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_error_the_agent_also_wrote_is_shown_once() {
        let limit = "You've hit your usage limit.";
        assert_eq!(without_error(&format!("A warning.\n\n{limit}\n"), limit), "A warning.");
        assert_eq!(without_error(limit, limit), "", "nothing else was said: the turn is an error");
        assert_eq!(without_error("Done.", limit), "Done.");
        assert_eq!(without_error("Done. ", ""), "Done. ");
    }

    #[test]
    fn a_sign_in_failure_says_what_to_do_without_the_agents_internals() {
        let spec = ove_agents::agent("claude").unwrap();
        let text =
            failure(spec, &AcpError::SignIn { message: "Internal error: could not resolve authentication".into() });
        assert_eq!(
            text,
            "Claude needs you to sign in. Open Terminal, run `claude` and sign in there, then send your message again."
        );
    }

    fn ok_edit(rev: i64) -> impl FnOnce() -> Result<((), Option<i64>), ove_control::Refusal> {
        move || Ok(((), Some(rev)))
    }

    #[test]
    fn edits_are_admitted_only_for_a_running_turn_on_its_project() {
        let a = LocalAgents::default();
        let d = tempfile::tempdir().unwrap();
        let (p, q) = (d.path().join("A.ove"), d.path().join("B.ove"));
        std::fs::create_dir_all(&p).unwrap();
        std::fs::create_dir_all(&q).unwrap();
        assert_eq!(a.with_turn("t", &p, ok_edit(1)).unwrap_err().code, "turn.unknown");
        relock(&a.links).insert("t".into(), TurnLink { bundle: p.clone(), running: true, revs: vec![] });
        a.with_turn("t", &p, ok_edit(7)).unwrap();
        assert_eq!(a.with_turn("t", &q, ok_edit(8)).unwrap_err().code, "turn.otherProject");
        // A refused edit is not attributed.
        let refused = a.with_turn("t", &p, || Err::<((), Option<i64>), _>(ove_control::Refusal::new("x", "y")));
        assert!(refused.is_err());
        let mut g = TurnGuard { agents: &a, chat: "c".into(), token: Some("t".into()) };
        assert_eq!(g.end(), vec![7]);
        assert_eq!(a.with_turn("t", &p, ok_edit(9)).unwrap_err().code, "turn.notRunning");
    }

    #[test]
    fn a_turn_that_panics_admits_no_more_edits() {
        let a = LocalAgents::default();
        let d = tempfile::tempdir().unwrap();
        relock(&a.links).insert("t".into(), TurnLink { bundle: d.path().into(), running: true, revs: vec![] });
        let r = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            let _g = TurnGuard { agents: &a, chat: "c".into(), token: Some("t".into()) };
            panic!("in the turn");
        }));
        assert!(r.is_err());
        assert_eq!(a.with_turn("t", d.path(), ok_edit(1)).unwrap_err().code, "turn.notRunning");
    }

    #[test]
    fn tool_titles_read_like_the_built_in_assistants() {
        let allow = Allow { server: "ove-chat-1a2b3c4d".into(), tools: app_tools() };
        for t in [
            "mcp__ove-chat-1a2b3c4d__print_timeline",
            "ove-chat-1a2b3c4d: print_timeline",
            "ove-chat-1a2b3c4d_print_timeline",
            "mcp.ove-chat-1a2b3c4d.print_timeline",
        ] {
            assert_eq!(tool_label(&allow, t), "Reading the timeline", "{t}");
        }
        assert_eq!(tool_label(&allow, "ToolSearch"), "Looking up its tools");
        assert_eq!(tool_label(&allow, "Something else"), "Something else");
        // Another server's tool, or one the chat's server does not offer, keeps the agent's own title.
        assert_eq!(tool_label(&allow, "openvideoeditor: print_timeline"), "openvideoeditor: print_timeline");
        assert_eq!(tool_label(&allow, "mcp__ove-chat-1a2b3c4d__add_media"), "mcp__ove-chat-1a2b3c4d__add_media");
    }

    #[test]
    fn only_the_pinned_servers_tools_are_granted() {
        let tools = app_tools();
        for t in ["print_timeline", "apply_timeline", "look", "app_context"] {
            assert!(tools.iter().any(|x| x == t), "{t} is one of the app's tools: {tools:?}");
        }
        for t in ["list_projects", "add_media", "export_video", "open_project", "save_version"] {
            assert!(!tools.iter().any(|x| x == t), "{t} is not offered to an agent in the chat");
        }
    }

    #[test]
    fn mentions_go_before_the_words_as_text() {
        let m = Mention {
            kind: "item".into(),
            ids: vec!["a".into()],
            rev: Some(4),
            label: "Title".into(),
            excerpt: "<text id=\"a\" />\n".into(),
            range: None,
            more: 0,
            image: None,
        };
        let p = prompt_text("Make it red", &[m]);
        assert!(p.starts_with("The person mentions:\n- item Title (rev 4):\n<text id=\"a\" />\n"), "{p}");
        assert!(p.ends_with("\nMake it red"), "{p}");
        assert_eq!(prompt_text("Hi", &[]), "Hi");
    }

    #[test]
    fn earlier_conversation_is_kept_short_and_recent() {
        let mut recs = vec![];
        for i in 0..500 {
            recs.push(Record::User { id: format!("u{i}"), text: format!("message {i} {}", "x".repeat(40)), time: i });
        }
        let e = earlier(&recs).unwrap();
        assert!(e.len() <= 8100, "{}", e.len());
        assert!(e.contains("message 499"), "the most recent is kept");
        assert!(!e.contains("message 0 "), "the oldest is dropped");
        assert!(earlier(&[]).is_none());
    }

    #[test]
    fn only_chat_turn_ids_are_admitted_by_the_chat() {
        assert!(ove_control::new_chat_turn().starts_with(ove_control::CHAT_TURN_PREFIX));
        assert_ne!(ove_control::new_chat_turn(), ove_control::new_chat_turn());
    }
}

#[cfg(test)]
mod wave_tests {
    use super::*;

    #[test]
    fn an_agents_own_error_reads_as_its_sentence() {
        let spec = ove_agents::agent("codex").unwrap();
        let text = failure(spec, &AcpError::Agent("You've hit your usage limit. Try again later.".into()));
        assert_eq!(text, "Codex: You've hit your usage limit. Try again later.");
    }

    #[test]
    fn without_node_the_chat_says_where_to_get_it() {
        let spec = ove_agents::agent("claude").unwrap();
        let text = failure(spec, &AcpError::Start(ove_agents::adapter::needs_node(spec)));
        assert!(text.contains("Node.js") && text.contains("https://nodejs.org"), "{text}");
    }

    #[test]
    fn sign_in_answers_are_remembered_and_cleared() {
        let a = LocalAgents::default();
        a.set_needs_sign_in("claude", true);
        assert!(a.needs_sign_in("claude"));
        a.set_needs_sign_in("claude", false);
        assert!(!a.needs_sign_in("claude"));
    }

    #[test]
    fn download_progress_goes_to_the_chat_as_a_status() {
        let p =
            DownloadProgress::new("Claude", ove_agents::adapter::Progress { done_bytes: 42, total_bytes: Some(440) });
        let e = AgentUiEvent::Status { message: "m".into(), progress: Some(p) };
        let v = serde_json::to_value(&e).unwrap();
        assert_eq!(v["kind"], "status");
        assert_eq!(v["progress"]["doneBytes"], 42.0);
        assert_eq!(v["progress"]["totalBytes"], 440.0);
        assert_eq!(v["progress"]["agent"], "Claude");
        let plain = serde_json::to_value(AgentUiEvent::Status { message: "m".into(), progress: None }).unwrap();
        assert!(plain.get("progress").is_none(), "no progress field when nothing downloads: {plain}");
    }
}
