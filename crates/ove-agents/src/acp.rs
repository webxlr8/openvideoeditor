//! The app's side of the Agent Client Protocol: it starts an installed agent as a subprocess and talks JSON-RPC 2.0
//! with it, one message per line on the agent's stdin and stdout (<https://agentclientprotocol.com>, protocol
//! version 1).
//!
//! The client is where the harmless-agent rules that do not depend on the agent are enforced
//! (add-local-agents-and-onboarding design D6):
//! - layer 1: the agent's own switches where it takes them ([`Launch::session_meta`]), and the agent's most
//!   restrictive permission mode that still asks (`default`, `read-only`), set right after the session starts;
//! - layer 2: the file-system and terminal capabilities are not offered; an agent that calls them anyway gets
//!   "method not found", and a permission request is granted (once, never "always") only for one of the app's own
//!   MCP tools on the session's own server, identified exactly ([`Allow::permits`]);
//! - layer 4: the agent runs in an empty folder made for the session, removed afterwards;
//! - layer 6: a turn has a time limit, and Stop sends `session/cancel` and, past a grace period, ends the agent's
//!   whole process tree ([`crate::tree`]).
//!
//! Every refusal is reported as [`Event::Refused`] and logged.

use std::collections::{HashMap, VecDeque};
use std::io::{BufRead, BufReader, Read, Write};
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{self, Receiver, RecvTimeoutError, SyncSender, TrySendError};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use serde_json::{Value, json};

use crate::tree::{self, Killer};

/// The protocol version this client speaks.
pub const PROTOCOL_VERSION: u64 = 1;

/// The `ove mcp` server the session gets (an absolute program path and its arguments).
#[derive(Debug, Clone)]
pub struct McpServer {
    pub name: String,
    pub command: PathBuf,
    pub args: Vec<String>,
}

/// How to start the agent.
#[derive(Debug, Clone, Default)]
pub struct Launch {
    pub program: PathBuf,
    pub args: Vec<String>,
    /// Extra environment for the agent (added to the app's own).
    pub env: Vec<(String, String)>,
    /// `_meta` for `session/new`: the agent's own options, where it takes them through the protocol (Claude's
    /// adapter: `claudeCode.options`).
    pub session_meta: Option<Value>,
}

/// What happens during a turn, in order.
#[derive(Debug, Clone, PartialEq)]
pub enum Event {
    /// Part of the agent's answer.
    Text(String),
    /// Part of the agent's reasoning, when it shares it.
    Thought(String),
    /// The agent started a tool call.
    ToolStarted { id: String, title: String, kind: String },
    /// A tool call changed status (`pending`, `in_progress`, `completed`, `failed`).
    ToolStatus { id: String, status: String },
    /// The agent's plan (each entry's text).
    Plan(Vec<String>),
    /// Something the agent asked for and was not allowed; `what` says what, for the person and the log.
    Refused { what: String },
    /// The agent asks to use an integration's tool: the person answers through `reply` (add-integrations-marketplace
    /// D8). The session waits for the answer.
    Ask(Ask),
}

/// A question for the person: may the agent call this integration's tool?
#[derive(Debug, Clone)]
pub struct Ask {
    pub integration: String,
    pub name: String,
    pub tool: String,
    /// The call's arguments, shown on the card (design "Security review" 3).
    pub arguments: Value,
    pub hosts: Vec<String>,
    /// The tool asks on every call (`asksAlways`): no "for this chat".
    pub every_call: bool,
    pub reviewed: bool,
    /// `true`: allowed (for this chat unless `every_call`); `false`: refused.
    pub reply: std::sync::mpsc::Sender<bool>,
}

impl PartialEq for Ask {
    fn eq(&self, other: &Ask) -> bool {
        (&self.integration, &self.tool, &self.arguments) == (&other.integration, &other.tool, &other.arguments)
    }
}

/// How long the session waits for the person to answer an [`Ask`]; no answer refuses.
pub const ASK_WAIT: Duration = Duration::from_secs(600);

/// The person's answer to an [`Ask`]: no answer within [`ASK_WAIT`], Stop, or the card going away refuses.
fn wait_for_answer(rx: &std::sync::mpsc::Receiver<bool>, cancel: &AtomicBool) -> bool {
    let until = Instant::now() + ASK_WAIT;
    loop {
        match rx.recv_timeout(Duration::from_millis(100)) {
            Ok(yes) => return yes,
            Err(RecvTimeoutError::Disconnected) => return false,
            Err(RecvTimeoutError::Timeout) if cancel.load(Ordering::SeqCst) || Instant::now() >= until => return false,
            Err(RecvTimeoutError::Timeout) => {}
        }
    }
}

/// Why a session or turn failed.
#[derive(Debug, Clone, PartialEq, thiserror::Error)]
pub enum AcpError {
    #[error("the agent could not be started: {0}")]
    Start(String),
    /// The agent needs its person to sign in first (`-32000`, or a start that failed for that reason).
    #[error("{message}")]
    SignIn { message: String },
    #[error("{}", exited_message(.stderr))]
    Exited { stderr: String },
    #[error("the agent did not answer within {0} s")]
    Timeout(u64),
    #[error("the agent reported an error: {0}")]
    Agent(String),
    #[error("the agent speaks protocol version {0}, this app version {PROTOCOL_VERSION}")]
    Version(u64),
    /// Stop was pressed while the agent was starting.
    #[error("stopped")]
    Cancelled,
}

/// Why an agent that ended at start failed, when its error output shows a known cause: `npx` downloading its adapter
/// is where most first starts fail, and npm's own text (log paths, error codes) means nothing to the person.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum StartProblem {
    /// npm's cache holds a half-written download (`_npx/<hash>` without its package.json), usually after the disk
    /// filled up; the folder is the one to remove.
    BrokenNpxCache(std::path::PathBuf),
    /// The disk is full.
    DiskFull,
    /// The npm registry could not be reached.
    Offline,
}

/// The known cause in an agent's error output, if any.
pub fn start_problem(stderr: &str) -> Option<StartProblem> {
    let low = stderr.to_ascii_lowercase();
    if low.contains("enospc") || low.contains("no space left") {
        return Some(StartProblem::DiskFull);
    }
    if ["enotfound", "eai_again", "etimedout", "econnrefused", "econnreset", "network request", "getaddrinfo"]
        .iter()
        .any(|k| low.contains(k))
    {
        return Some(StartProblem::Offline);
    }
    if low.contains("enoent") && low.contains("package.json") {
        // npm names the file: `…/_npx/<hash>/package.json`, in quotes or after `path`.
        for word in stderr.split(|c: char| c.is_whitespace() || c == '\'' || c == '"') {
            // Windows paths too, wherever the test runs (`/` works as a separator on Windows).
            let word = word.trim_end_matches([',', '.']).replace('\\', "/");
            let p = std::path::Path::new(&word);
            if p.file_name().is_some_and(|n| n == "package.json")
                && let Some(dir) = p.parent()
                && dir.parent().and_then(|d| d.file_name()).is_some_and(|n| n == "_npx")
            {
                return Some(StartProblem::BrokenNpxCache(dir.to_path_buf()));
            }
        }
    }
    None
}

/// What the person reads when the agent ended: a plain sentence for a known cause, else the end of its own output.
fn exited_message(stderr: &str) -> String {
    match start_problem(stderr) {
        Some(StartProblem::DiskFull) => {
            "the disk is full, so the agent's connector could not be downloaded or started: free some space and \
             try again"
                .into()
        }
        Some(StartProblem::Offline) => {
            "the agent's connector could not be downloaded: there is no connection to the npm registry (check the \
             internet connection; it is downloaded once, the first time)"
                .into()
        }
        Some(StartProblem::BrokenNpxCache(_)) => {
            "the agent's connector download was incomplete (often after the disk filled up): try again to download \
             it fresh"
                .into()
        }
        None => format!("the agent stopped unexpectedly{}", stderr_tail(stderr)),
    }
}

fn stderr_tail(s: &str) -> String {
    let t: String =
        s.trim().lines().rev().take(3).collect::<Vec<_>>().into_iter().rev().collect::<Vec<_>>().join(" / ");
    if t.is_empty() { String::new() } else { format!(": {}", t.chars().take(400).collect::<String>()) }
}

/// How a turn ended.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Stop {
    /// `end_turn`, `max_tokens`, `max_turn_requests`, `refusal` or another value the agent reported.
    Reason(String),
    /// The turn was cancelled (Stop pressed); the agent may have been ended for not stopping in time.
    Cancelled,
}

/// Which tool calls may be granted: the tools `tools` of the MCP server named `server` (the session's own name,
/// different from any server the person registered with the agent).
#[derive(Debug, Clone, Default)]
pub struct Allow {
    pub server: String,
    pub tools: Vec<String>,
    /// Integrations' servers in the session: their declared tools run only after the person allows them (never by
    /// title, only by the agent's structured tool name).
    pub integrations: Vec<IntegrationAllow>,
}

/// `tool` of integration `i`: allowed when it declared it, refused otherwise.
fn declared(i: &IntegrationAllow, tool: String) -> Option<Result<(&IntegrationAllow, String), String>> {
    Some(if i.tools.contains(&tool) { Ok((i, tool)) } else { Err(format!("{}'s undeclared tool {tool}", i.name)) })
}

/// An integration's server in a chat session (add-integrations-marketplace D8).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct IntegrationAllow {
    /// The session's name for its server (`ove-int-<id>-<8 hex>`).
    pub server: String,
    pub id: String,
    pub name: String,
    pub tools: Vec<String>,
    pub asks_always: Vec<String>,
    /// The person chose not to be asked (never for `asks_always` tools).
    pub dont_ask: bool,
    /// Reviewed by the registry's maintainers: only then may the card offer "Don't ask".
    pub reviewed: bool,
    pub hosts: Vec<String>,
}

impl Allow {
    fn tool(&self, name: &str) -> Option<&str> {
        self.tools.iter().find(|t| t.as_str() == name).map(String::as_str)
    }

    /// The app tool `title` names, when it is exactly one of the forms agents give an MCP server's tool:
    /// `mcp__<server>__<tool>` (Claude Code), `<server>: <tool>` (Claude's adapter), `mcp.<server>.<tool>` (Codex's
    /// adapter), `<server>_<tool>` (OpenCode), `<server>__<tool>`, `<server>/<tool>`, `<server>.<tool>`.
    pub fn tool_in_title(&self, title: &str) -> Option<&str> {
        let s = &self.server;
        let title = title.trim();
        [
            format!("mcp__{s}__"),
            format!("mcp.{s}."),
            format!("{s}: "),
            format!("{s}:"),
            format!("{s}__"),
            format!("{s}/"),
            format!("{s}."),
            format!("{s}_"),
        ]
        .iter()
        .find_map(|p| title.strip_prefix(p.as_str()).and_then(|t| self.tool(t)))
    }

    /// The integration server and declared tool a permission request names, by the agent's structured tool name only:
    /// Claude's `_meta.claudeCode.toolName` (`mcp__<server>__<tool>`) or Codex's `rawInput` server and tool. `Err`
    /// holds an undeclared tool of an integration's server (refused).
    ///
    /// As in [`Allow::permits`], a `toolName` decides alone: a call that names another tool (`Bash`, another server's)
    /// is never an integration's, whatever its input says. `rawInput` counts only when no call has a `toolName`, and
    /// never for a command (`execute`), since a command's input is the model's to fill.
    pub fn integration_call(
        &self,
        tool_call: &Value,
        earlier: Option<&Value>,
    ) -> Option<Result<(&IntegrationAllow, String), String>> {
        let calls = [Some(tool_call), earlier];
        if let Some(name) =
            calls.iter().flatten().find_map(|c| c.pointer("/_meta/claudeCode/toolName").and_then(Value::as_str))
        {
            let (i, tool) = self
                .integrations
                .iter()
                .find_map(|i| name.strip_prefix(&format!("mcp__{}__", i.server)).map(|t| (i, t.to_string())))?;
            return declared(i, tool);
        }
        if calls.iter().flatten().any(|c| c.get("kind").and_then(Value::as_str) == Some("execute")) {
            return None;
        }
        for c in calls.iter().flatten() {
            let Some(input) = c.get("rawInput") else { continue };
            let (Some(server), Some(tool)) =
                (input.get("server").and_then(Value::as_str), input.get("tool").and_then(Value::as_str))
            else {
                continue;
            };
            let i = self.integrations.iter().find(|i| i.server == server)?;
            return declared(i, tool.to_string());
        }
        None
    }

    /// True when a permission request is for one of the app's own tools on the session's server. `earlier` is the
    /// tool call the request refers to (by `toolCallId`), as the agent announced it.
    ///
    /// The structured name wins over the title: Claude's adapter sends `_meta.claudeCode.toolName`
    /// (`mcp__<server>__<tool>`; none for its built-in tools), Codex's sends the server and tool in `rawInput`. A
    /// title is used only when neither is there, must be exactly one of [`Allow::tool_in_title`]'s forms, and never
    /// for a command (`execute`). Deleting, moving and fetching are never the app's tools.
    pub fn permits(&self, tool_call: &Value, earlier: Option<&Value>) -> bool {
        let kind = tool_call.get("kind").and_then(Value::as_str).unwrap_or("");
        if matches!(kind, "delete" | "move" | "fetch") {
            return false;
        }
        let calls = [Some(tool_call), earlier];
        let calls = calls.iter().flatten();
        for c in calls.clone() {
            if let Some(name) = c.pointer("/_meta/claudeCode/toolName").and_then(Value::as_str) {
                let server_ok = c
                    .pointer("/_meta/claudeCode/mcpServer/name")
                    .and_then(Value::as_str)
                    .is_none_or(|n| n == self.server);
                let tool = name.strip_prefix(&format!("mcp__{}__", self.server));
                return server_ok && tool.is_some_and(|t| self.tool(t).is_some());
            }
        }
        for c in calls.clone() {
            let input = c.get("rawInput");
            let server = input.and_then(|i| i.get("server")).and_then(Value::as_str);
            let tool = input.and_then(|i| i.get("tool")).and_then(Value::as_str);
            if let (Some(server), Some(tool)) = (server, tool) {
                return server == self.server && self.tool(tool).is_some();
            }
        }
        if kind == "execute" {
            return false;
        }
        calls.filter_map(|c| c.get("title").and_then(Value::as_str)).any(|t| self.tool_in_title(t).is_some())
    }
}

enum Incoming {
    Message(Value),
    Closed,
}

/// A running agent with one session.
/// Reads an integration's "Don't ask" now, by id.
type DontAskCheck = Box<dyn Fn(&str) -> bool + Send>;

pub struct Session {
    child: Child,
    killer: Killer,
    /// Lines for the agent's stdin, written by a thread (a stuck agent never blocks the turn).
    out: SyncSender<Vec<u8>>,
    out_broken: Arc<AtomicBool>,
    rx: Receiver<Incoming>,
    /// Messages read while waiting for something else, handled next.
    queue: VecDeque<Value>,
    stderr: Arc<Mutex<String>>,
    next_id: i64,
    pub session_id: String,
    pub agent_name: String,
    /// The permission mode the session runs in, when the agent has modes.
    pub mode: Option<String>,
    allow: Allow,
    /// Integration tools the person allowed for this chat: (server, tool).
    allowed_for_chat: std::collections::HashSet<(String, String)>,
    /// Whether an integration's "Don't ask" is still on (by id), read at each call: turning it off in Settings applies
    /// to running chats at once. `None`: the value the chat started with stands.
    dont_ask_now: Option<DontAskCheck>,
    /// Tool calls the agent announced, by id (a permission request may refer to one).
    tool_calls: HashMap<String, Value>,
    /// The session's working folder (empty; removed with the session).
    cwd: Option<tempfile::TempDir>,
}

/// How long an agent may take to stop after `session/cancel`.
const CANCEL_GRACE: Duration = Duration::from_secs(10);

/// Kept from the agent's stderr, for error messages.
const STDERR_KEEP: usize = 16 * 1024;
/// Longest stderr line kept (the rest of the line is dropped).
const STDERR_LINE: usize = 4 * 1024;
/// Longest message read from the agent; a longer line is dropped and logged.
const MESSAGE_MAX: usize = 8 * 1024 * 1024;
/// Messages read ahead of the turn (the reader waits beyond this).
const READ_AHEAD: usize = 1024;
/// Lines waiting for the agent's stdin; more means the agent stopped reading.
const WRITE_AHEAD: usize = 256;

/// Permission modes that ask before a tool runs, most restrictive first: Claude's `default`, Codex's `read-only`.
const ASKING_MODES: &[&str] = &["default", "read-only"];

/// Reads one line of at most `max` bytes into `buf` (without the newline). Returns `None` at the end of the
/// stream, else whether the line was longer than `max` (its rest is skipped). Invalid UTF-8 is the caller's to
/// replace; reading goes on.
fn read_line_capped(r: &mut impl BufRead, buf: &mut Vec<u8>, max: usize) -> std::io::Result<Option<bool>> {
    buf.clear();
    let mut over = false;
    let mut any = false;
    loop {
        let chunk = r.fill_buf()?;
        if chunk.is_empty() {
            return Ok(any.then_some(over));
        }
        any = true;
        let (take, done) = match chunk.iter().position(|b| *b == b'\n') {
            Some(i) => (i, true),
            None => (chunk.len(), false),
        };
        let room = max.saturating_sub(buf.len());
        if take > room {
            over = true;
        }
        buf.extend_from_slice(&chunk[..take.min(room)]);
        r.consume(if done { take + 1 } else { take });
        if done {
            return Ok(Some(over));
        }
    }
}

fn spawn(launch: &Launch, cwd: &Path) -> Result<Child, AcpError> {
    let mut cmd = Command::new(&launch.program);
    cmd.args(&launch.args).current_dir(cwd).stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::piped());
    if let Some(path) = crate::Env::from_process().child_path(&launch.program) {
        cmd.env("PATH", path);
    }
    for (k, v) in &launch.env {
        cmd.env(k, v);
    }
    tree::prepare(&mut cmd);
    cmd.spawn().map_err(|e| AcpError::Start(format!("{}: {e}", launch.program.display())))
}

fn thread(name: &str, f: impl FnOnce() + Send + 'static) -> Result<(), AcpError> {
    std::thread::Builder::new()
        .name(name.into())
        .spawn(f)
        .map(|_| ())
        .map_err(|e| AcpError::Start(format!("{name} thread: {e}")))
}

impl Session {
    /// Reads an integration's "Don't ask" at each call (see the field): it applies only while it was on when the chat
    /// started and still is, so it can be turned off for running chats but never turned on behind the person's back.
    pub fn set_dont_ask_check(&mut self, f: impl Fn(&str) -> bool + Send + 'static) {
        self.dont_ask_now = Some(Box::new(f));
    }

    /// Starts the agent, initialises the protocol and opens a session in a new empty folder with `server` as its
    /// only MCP server, then puts the session in a permission mode that asks. `limit` bounds each step of the
    /// start; setting `cancel` ends the start ([`AcpError::Cancelled`]).
    pub fn start(
        launch: &Launch,
        server: &McpServer,
        extra: &[McpServer],
        allow: Allow,
        limit: Duration,
        cancel: &AtomicBool,
    ) -> Result<Session, AcpError> {
        let cwd = tempfile::Builder::new()
            .prefix("ove-agent-")
            .tempdir()
            .map_err(|e| AcpError::Start(format!("session folder: {e}")))?;
        let mut child = spawn(launch, cwd.path())?;
        let killer = tree::adopt(&child);
        let (Some(mut stdin), Some(stdout), stderr_pipe) =
            (child.stdin.take(), child.stdout.take(), child.stderr.take())
        else {
            killer.kill();
            let _ = child.kill();
            return Err(AcpError::Start("no stdin or stdout".into()));
        };
        let (tx, rx) = mpsc::sync_channel(READ_AHEAD);
        let (out, out_rx) = mpsc::sync_channel::<Vec<u8>>(WRITE_AHEAD);
        let out_broken = Arc::new(AtomicBool::new(false));
        let stderr = Arc::new(Mutex::new(String::new()));
        let started = (|| {
            thread("acp-read", move || {
                let mut r = BufReader::new(stdout);
                let mut buf = Vec::new();
                while let Ok(Some(over)) = read_line_capped(&mut r, &mut buf, MESSAGE_MAX) {
                    if over {
                        tracing::warn!(bytes = buf.len(), "the agent wrote a message over 8 MiB; it was dropped");
                        continue;
                    }
                    let line = String::from_utf8_lossy(&buf);
                    if line.trim().is_empty() {
                        continue;
                    }
                    match serde_json::from_str::<Value>(&line) {
                        Ok(v) => {
                            if tx.send(Incoming::Message(v)).is_err() {
                                return;
                            }
                        }
                        Err(_) => {
                            tracing::debug!(line = %line.chars().take(200).collect::<String>(), "agent wrote a line that is not JSON")
                        }
                    }
                }
                let _ = tx.send(Incoming::Closed);
            })?;
            let broken = out_broken.clone();
            thread("acp-write", move || {
                for line in out_rx {
                    if stdin.write_all(&line).and_then(|()| stdin.flush()).is_err() {
                        broken.store(true, Ordering::SeqCst);
                        return;
                    }
                }
            })?;
            if let Some(pipe) = stderr_pipe {
                let keep = stderr.clone();
                thread("acp-stderr", move || {
                    let mut r = BufReader::new(pipe);
                    let mut buf = Vec::new();
                    // Always drained, so the agent never blocks on a full pipe.
                    while let Ok(Some(_)) = read_line_capped(&mut r, &mut buf, STDERR_LINE) {
                        let line = String::from_utf8_lossy(&buf);
                        tracing::debug!(target: "agent", "{line}");
                        if let Ok(mut k) = keep.lock()
                            && k.len() + line.len() < STDERR_KEEP
                        {
                            k.push_str(&line);
                            k.push('\n');
                        }
                    }
                    // Whatever follows a failed read is drained unread.
                    let _ = std::io::copy(&mut r.take(u64::MAX), &mut std::io::sink());
                })?;
            }
            Ok(())
        })();
        if let Err(e) = started {
            killer.kill();
            let _ = child.kill();
            return Err(e);
        }
        let mut s = Session {
            child,
            killer,
            out,
            out_broken,
            rx,
            queue: VecDeque::new(),
            stderr,
            next_id: 0,
            session_id: String::new(),
            agent_name: String::new(),
            mode: None,
            allow,
            allowed_for_chat: std::collections::HashSet::new(),
            dont_ask_now: None,
            tool_calls: HashMap::new(),
            cwd: Some(cwd),
        };
        let init = s.request(
            "initialize",
            json!({
                "protocolVersion": PROTOCOL_VERSION,
                // Layer 2: no file system and no terminal for the agent.
                "clientCapabilities": {"fs": {"readTextFile": false, "writeTextFile": false}, "terminal": false},
                "clientInfo": {"name": "openvideoeditor", "title": "OpenVideoEditor", "version": env!("CARGO_PKG_VERSION")},
            }),
            limit,
            cancel,
            &mut |_| {},
        )?;
        let version = init.get("protocolVersion").and_then(Value::as_u64).unwrap_or(PROTOCOL_VERSION);
        if version != PROTOCOL_VERSION {
            return Err(AcpError::Version(version));
        }
        s.agent_name = init
            .pointer("/agentInfo/title")
            .or_else(|| init.pointer("/agentInfo/name"))
            .and_then(Value::as_str)
            .unwrap_or("")
            .to_string();
        let cwd = s.cwd.as_ref().map(|d| d.path().to_path_buf()).unwrap_or_default();
        let servers: Vec<Value> = std::iter::once(server)
            .chain(extra)
            .map(|m| json!({"name": m.name, "command": m.command, "args": m.args, "env": []}))
            .collect();
        let mut params = json!({"cwd": cwd, "mcpServers": servers});
        if let Some(meta) = &launch.session_meta {
            params["_meta"] = meta.clone();
        }
        let new = s.request("session/new", params, limit, cancel, &mut |_| {})?;
        s.session_id = new
            .get("sessionId")
            .and_then(Value::as_str)
            .ok_or_else(|| AcpError::Agent("session/new gave no sessionId".into()))?
            .to_string();
        s.ask_first(&new, limit, cancel)?;
        Ok(s)
    }

    /// Layer 1: when the agent has permission modes and the session does not start in one that asks (the person's
    /// own setting may skip asking), switches to the most restrictive mode that asks. Refuses to go on when there is
    /// none.
    fn ask_first(&mut self, new: &Value, limit: Duration, cancel: &AtomicBool) -> Result<(), AcpError> {
        let Some(modes) = new.get("modes").filter(|m| m.is_object()) else { return Ok(()) };
        let current = modes.get("currentModeId").and_then(Value::as_str).unwrap_or("").to_string();
        if ASKING_MODES.contains(&current.as_str()) {
            self.mode = Some(current);
            return Ok(());
        }
        let available: Vec<&str> = modes
            .get("availableModes")
            .and_then(Value::as_array)
            .map(|a| a.iter().filter_map(|m| m.get("id").and_then(Value::as_str)).collect())
            .unwrap_or_default();
        let Some(mode) = ASKING_MODES.iter().find(|m| available.contains(m)) else {
            return Err(AcpError::Agent(format!(
                "the session runs in the mode \"{current}\", which may not ask before using its tools, and has no mode that asks"
            )));
        };
        let sid = self.session_id.clone();
        self.request("session/set_mode", json!({"sessionId": sid, "modeId": mode}), limit, cancel, &mut |_| {})?;
        tracing::info!(from = %current, to = %mode, "the agent's session was put in a mode that asks");
        self.mode = Some((*mode).to_string());
        Ok(())
    }

    fn write(&mut self, v: &Value) -> Result<(), AcpError> {
        let mut line = v.to_string().into_bytes();
        line.push(b'\n');
        if self.out_broken.load(Ordering::SeqCst) {
            return Err(self.exited());
        }
        match self.out.try_send(line) {
            Ok(()) => Ok(()),
            Err(TrySendError::Full(_)) => Err(AcpError::Agent("the agent stopped reading what the app sends".into())),
            Err(TrySendError::Disconnected(_)) => Err(self.exited()),
        }
    }

    fn exited(&mut self) -> AcpError {
        // Give the stderr reader a moment to collect the last lines.
        std::thread::sleep(Duration::from_millis(100));
        let _ = self.child.try_wait();
        AcpError::Exited { stderr: self.stderr() }
    }

    /// Sends one request and waits for its response, handling everything the agent sends meanwhile. Setting
    /// `cancel` sends `session/cancel` during a prompt (and gives the agent [`CANCEL_GRACE`] to stop), and ends any
    /// other request at once.
    fn request(
        &mut self,
        method: &str,
        params: Value,
        limit: Duration,
        cancel: &AtomicBool,
        on: &mut dyn FnMut(Event),
    ) -> Result<Value, AcpError> {
        self.next_id += 1;
        let id = self.next_id;
        self.write(&json!({"jsonrpc": "2.0", "id": id, "method": method, "params": params}))?;
        let mut deadline = Instant::now() + limit;
        let mut cancel_sent = false;
        loop {
            if cancel.load(Ordering::SeqCst) && !cancel_sent {
                if method != "session/prompt" {
                    return Err(AcpError::Cancelled);
                }
                cancel_sent = true;
                // An agent that does not stop within this is ended (layer 6).
                deadline = deadline.min(Instant::now() + CANCEL_GRACE);
                let sid = self.session_id.clone();
                self.write(&json!({"jsonrpc": "2.0", "method": "session/cancel", "params": {"sessionId": sid}}))?;
            }
            let msg = match self.queue.pop_front() {
                Some(m) => m,
                None => {
                    let left = deadline.saturating_duration_since(Instant::now());
                    if left.is_zero() {
                        return Err(if cancel_sent { AcpError::Cancelled } else { AcpError::Timeout(limit.as_secs()) });
                    }
                    if self.out_broken.load(Ordering::SeqCst) {
                        return Err(self.exited());
                    }
                    match self.rx.recv_timeout(left.min(Duration::from_millis(100))) {
                        Ok(Incoming::Message(m)) => m,
                        Ok(Incoming::Closed) | Err(RecvTimeoutError::Disconnected) => return Err(self.exited()),
                        Err(RecvTimeoutError::Timeout) => continue,
                    }
                }
            };
            let has_method = msg.get("method").and_then(Value::as_str).map(str::to_string);
            match (msg.get("id").cloned(), has_method) {
                // Our response.
                (Some(mid), None) if mid.as_i64() == Some(id) => {
                    if let Some(e) = msg.get("error") {
                        return Err(agent_error(e));
                    }
                    return Ok(msg.get("result").cloned().unwrap_or(Value::Null));
                }
                // A request from the agent.
                (Some(rid), Some(m)) => {
                    let params = msg.get("params").cloned().unwrap_or(Value::Null);
                    // Time the app spends answering (the person deciding on an Ask) is not the agent's.
                    let asked = Instant::now();
                    let reply = self.answer(&m, &params, cancel, on);
                    deadline += asked.elapsed();
                    let out = match reply {
                        Ok(result) => json!({"jsonrpc": "2.0", "id": rid, "result": result}),
                        Err((code, message)) => {
                            json!({"jsonrpc": "2.0", "id": rid, "error": {"code": code, "message": message}})
                        }
                    };
                    self.write(&out)?;
                }
                // A notification.
                (None, Some(m)) if m == "session/update" => {
                    if let Some(u) = msg.pointer("/params/update") {
                        self.note_tool_call(u);
                        update(u, on);
                    }
                }
                _ => {}
            }
        }
    }

    /// Remembers what the agent said about a tool call (a later permission request may refer to it by id).
    fn note_tool_call(&mut self, u: &Value) {
        let Some(id) = u.get("toolCallId").and_then(Value::as_str) else { return };
        match u.get("sessionUpdate").and_then(Value::as_str) {
            Some("tool_call") => {
                if self.tool_calls.len() > 10_000 {
                    self.tool_calls.clear();
                }
                self.tool_calls.insert(id.to_string(), u.clone());
            }
            Some("tool_call_update") => {
                if let (Some(known), Some(fields)) = (self.tool_calls.get_mut(id), u.as_object()) {
                    for (k, v) in fields {
                        if !v.is_null() {
                            known[k.as_str()] = v.clone();
                        }
                    }
                }
            }
            _ => {}
        }
    }

    /// The answer to a request from the agent.
    fn answer(
        &mut self,
        method: &str,
        params: &Value,
        cancel: &AtomicBool,
        on: &mut dyn FnMut(Event),
    ) -> Result<Value, (i64, String)> {
        match method {
            "session/request_permission" => {
                let tool = params.get("toolCall").cloned().unwrap_or(Value::Null);
                let earlier = tool.get("toolCallId").and_then(Value::as_str).and_then(|id| self.tool_calls.get(id));
                let options = params.get("options").and_then(Value::as_array).cloned().unwrap_or_default();
                let pick = |kinds: &[&str]| {
                    options
                        .iter()
                        .find(|o| o.get("kind").and_then(Value::as_str).is_some_and(|k| kinds.contains(&k)))
                        .and_then(|o| o.get("optionId").cloned())
                };
                // Once only: "always" would let the agent skip asking the next time.
                if self.allow.permits(&tool, earlier)
                    && let Some(id) = pick(&["allow_once"])
                {
                    return Ok(json!({"outcome": {"outcome": "selected", "optionId": id}}));
                }
                // An integration's tool: allowed for this chat, "Don't ask", or the person's answer now.
                if let Some(found) = self.allow.integration_call(&tool, earlier) {
                    let allowed = match found {
                        Err(_) => false,
                        Ok((i, t)) => {
                            let every_call = i.asks_always.contains(&t);
                            let key = (i.server.clone(), t.clone());
                            let dont_ask = i.dont_ask && self.dont_ask_now.as_ref().is_none_or(|f| f(&i.id));
                            if !every_call && (dont_ask || self.allowed_for_chat.contains(&key)) {
                                true
                            } else {
                                let (tx, rx) = std::sync::mpsc::channel();
                                let arguments = tool
                                    .get("rawInput")
                                    .or_else(|| earlier.and_then(|e| e.get("rawInput")))
                                    .cloned()
                                    .unwrap_or(Value::Null);
                                on(Event::Ask(Ask {
                                    integration: i.id.clone(),
                                    name: i.name.clone(),
                                    tool: t.clone(),
                                    arguments,
                                    hosts: i.hosts.clone(),
                                    every_call,
                                    reviewed: i.reviewed,
                                    reply: tx,
                                }));
                                let yes = wait_for_answer(&rx, cancel);
                                if yes && !every_call {
                                    self.allowed_for_chat.insert(key);
                                }
                                yes
                            }
                        }
                    };
                    if allowed && let Some(id) = pick(&["allow_once"]) {
                        return Ok(json!({"outcome": {"outcome": "selected", "optionId": id}}));
                    }
                }
                let what = describe(&tool, earlier);
                tracing::warn!(what = %what, "refused an agent's permission request");
                on(Event::Refused { what });
                Ok(match pick(&["reject_once"]).or_else(|| pick(&["reject_always"])) {
                    Some(id) => json!({"outcome": {"outcome": "selected", "optionId": id}}),
                    None => json!({"outcome": {"outcome": "cancelled"}}),
                })
            }
            m if m.starts_with("fs/") || m.starts_with("terminal/") => {
                let what = match m {
                    "fs/read_text_file" => {
                        format!("read the file {}", params.get("path").and_then(Value::as_str).unwrap_or("?"))
                    }
                    "fs/write_text_file" => {
                        format!("write the file {}", params.get("path").and_then(Value::as_str).unwrap_or("?"))
                    }
                    "terminal/create" => {
                        format!("run the command {}", params.get("command").and_then(Value::as_str).unwrap_or("?"))
                    }
                    other => other.to_string(),
                };
                tracing::warn!(method = m, what = %what, "refused an agent's request for a capability it was not given");
                on(Event::Refused { what });
                Err((-32601, format!("{m} is not available: this client offers no file system or terminal")))
            }
            other => Err((-32601, format!("method not found: {other}"))),
        }
    }

    /// Sends one prompt and streams the turn's events until it ends. Setting `cancel` sends `session/cancel`; an
    /// agent that does not stop within [`CANCEL_GRACE`] is ended, and the turn counts as stopped. Past `limit` the
    /// agent is ended too.
    pub fn prompt(
        &mut self,
        text: &str,
        limit: Duration,
        cancel: &AtomicBool,
        on: &mut dyn FnMut(Event),
    ) -> Result<Stop, AcpError> {
        let sid = self.session_id.clone();
        let r = self.request(
            "session/prompt",
            json!({"sessionId": sid, "prompt": [{"type": "text", "text": text}]}),
            limit,
            cancel,
            on,
        );
        match r {
            Ok(v) => {
                let reason = v.get("stopReason").and_then(Value::as_str).unwrap_or("end_turn").to_string();
                Ok(if reason == "cancelled" { Stop::Cancelled } else { Stop::Reason(reason) })
            }
            Err(AcpError::Cancelled) => {
                // Stop, and the agent did not stop in time.
                self.close();
                Ok(Stop::Cancelled)
            }
            Err(AcpError::Timeout(s)) => {
                // Layer 6: past the limit the turn is over, whatever the agent is doing.
                self.close();
                Err(AcpError::Timeout(s))
            }
            Err(e) => Err(e),
        }
    }

    /// Ends the agent's process tree and removes the session's folder (Stop, the end of the session).
    pub fn close(&mut self) {
        self.killer.kill();
        let _ = self.child.kill();
        let _ = self.child.wait();
        if let Some(dir) = self.cwd.take() {
            let path = dir.keep();
            // A process that is still ending may hold the folder for a moment.
            for _ in 0..20 {
                if std::fs::remove_dir_all(&path).is_ok() || !path.exists() {
                    return;
                }
                std::thread::sleep(Duration::from_millis(100));
            }
            tracing::warn!(path = %path.display(), "the agent's session folder could not be removed");
        }
    }

    /// Ends the agent's process tree from anywhere (the app's exit while a turn holds the session).
    pub fn killer(&self) -> Killer {
        self.killer.clone()
    }

    /// The session's working folder, while the session lives.
    pub fn folder(&self) -> Option<PathBuf> {
        self.cwd.as_ref().map(|d| d.path().to_path_buf())
    }

    /// The agent's process id.
    pub fn pid(&self) -> u32 {
        self.child.id()
    }

    /// What the agent wrote to stderr so far (bounded).
    pub fn stderr(&self) -> String {
        self.stderr.lock().map(|s| s.clone()).unwrap_or_default()
    }
}

impl Drop for Session {
    fn drop(&mut self) {
        self.close();
    }
}

fn agent_error(e: &Value) -> AcpError {
    let code = e.get("code").and_then(Value::as_i64).unwrap_or(0);
    let mut message = e.get("message").and_then(Value::as_str).unwrap_or("error").to_string();
    // Agents put the useful part in `data` ("Internal error" alone says nothing).
    let details =
        e.pointer("/data/details").and_then(Value::as_str).map(str::to_string).or_else(|| {
            e.get("data").filter(|d| !d.is_null()).map(|d| d.as_str().map_or(d.to_string(), str::to_string))
        });
    if let Some(d) = details.filter(|d| !d.trim().is_empty()) {
        message = format!("{message}: {}", d.trim().chars().take(600).collect::<String>());
    }
    if code == -32000 || looks_like_sign_in(&message) { AcpError::SignIn { message } } else { AcpError::Agent(message) }
}

/// A short description of a tool call, for the person and the log.
fn describe(tool: &Value, earlier: Option<&Value>) -> String {
    let field = |k: &str| {
        tool.get(k)
            .filter(|v| !v.is_null())
            .or_else(|| earlier.and_then(|e| e.get(k)).filter(|v| !v.is_null()))
            .cloned()
            .unwrap_or(Value::Null)
    };
    let title = field("title").as_str().unwrap_or("").to_string();
    let kind = field("kind").as_str().unwrap_or("").to_string();
    let input = field("rawInput");
    let input = if input.is_null() { String::new() } else { input.to_string() };
    let mut s = match (title.is_empty(), kind.is_empty()) {
        (false, false) => format!("{title} ({kind})"),
        (false, true) => title,
        (true, false) => kind,
        (true, true) => "a tool".to_string(),
    };
    if !input.is_empty() {
        s.push_str(&format!(": {}", input.chars().take(160).collect::<String>()));
    }
    s
}

fn looks_like_sign_in(message: &str) -> bool {
    let m = message.to_lowercase();
    ["auth", "sign in", "signin", "log in", "login", "logged in", "api key", "credentials"]
        .iter()
        .any(|w| m.contains(w))
}

fn text_of(block: &Value) -> Option<String> {
    (block.get("type").and_then(Value::as_str) == Some("text"))
        .then(|| block.get("text").and_then(Value::as_str).unwrap_or("").to_string())
}

/// Maps one `session/update` to events.
fn update(u: &Value, on: &mut dyn FnMut(Event)) {
    let s = |k: &str| u.get(k).and_then(Value::as_str).unwrap_or("").to_string();
    match u.get("sessionUpdate").and_then(Value::as_str).unwrap_or("") {
        "agent_message_chunk" => {
            if let Some(t) = u.get("content").and_then(text_of) {
                on(Event::Text(t));
            }
        }
        "agent_thought_chunk" => {
            if let Some(t) = u.get("content").and_then(text_of) {
                on(Event::Thought(t));
            }
        }
        "tool_call" => {
            on(Event::ToolStarted { id: s("toolCallId"), title: s("title"), kind: s("kind") });
            let status = s("status");
            if !status.is_empty() && status != "pending" {
                on(Event::ToolStatus { id: s("toolCallId"), status });
            }
        }
        "tool_call_update" => {
            let status = s("status");
            if !status.is_empty() {
                on(Event::ToolStatus { id: s("toolCallId"), status });
            }
        }
        "plan" => {
            let entries = u.get("entries").and_then(Value::as_array).cloned().unwrap_or_default();
            on(Event::Plan(
                entries.iter().filter_map(|e| e.get("content").and_then(Value::as_str)).map(str::to_string).collect(),
            ));
        }
        _ => {}
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn npm_start_failures_are_said_in_plain_words() {
        let broken = "npm error code ENOENT\nnpm error syscall open\nnpm error path /Users/me/.npm/_npx/aa8b5576561eba6a/package.json\nnpm error enoent Could not read package.json: Error: ENOENT: no such file or directory, open '/Users/me/.npm/_npx/aa8b5576561eba6a/package.json'";
        assert_eq!(
            super::start_problem(broken),
            Some(super::StartProblem::BrokenNpxCache("/Users/me/.npm/_npx/aa8b5576561eba6a".into()))
        );
        let windows = r"npm error path C:\Users\me\AppData\Local\npm-cache\_npx\aa8b\package.json enoent";
        assert!(super::start_problem(windows).is_some(), "a Windows path is read too");
        assert_eq!(super::start_problem("npm error code ENOSPC"), Some(super::StartProblem::DiskFull));
        assert_eq!(
            super::start_problem("npm error code ENOTFOUND registry.npmjs.org"),
            Some(super::StartProblem::Offline)
        );
        assert_eq!(super::start_problem("TypeError: x is undefined"), None);
        let shown = super::AcpError::Exited { stderr: broken.into() }.to_string();
        assert!(shown.contains("download was incomplete") && !shown.contains("npm error"), "{shown}");
        let other = super::AcpError::Exited { stderr: "boom".into() }.to_string();
        assert_eq!(other, "the agent stopped unexpectedly: boom");
    }

    use super::*;

    fn allow() -> Allow {
        Allow {
            server: "ove-chat-1a2b".into(),
            tools: vec!["apply_timeline".into(), "look".into()],
            ..Allow::default()
        }
    }

    #[test]
    fn only_the_apps_tools_on_the_sessions_server_are_permitted() {
        let a = allow();
        for title in [
            "mcp__ove-chat-1a2b__apply_timeline",
            "ove-chat-1a2b: look",
            "mcp.ove-chat-1a2b.look",
            "ove-chat-1a2b_look",
            "ove-chat-1a2b__look",
            "ove-chat-1a2b/look",
        ] {
            assert!(a.permits(&json!({"title": title, "kind": "other"}), None), "{title}");
        }
        for (title, kind) in [
            ("Bash", "execute"),
            ("mcp__ove-chat-1a2b__apply_timeline", "execute"),
            ("Write", "edit"),
            ("Read /etc/passwd", "read"),
            ("WebFetch", "fetch"),
            ("look", "other"),
            ("mcp__openvideoeditor__look", "other"),
            ("mcp__ove-chat-1a2b2__look", "other"),
            ("mcp__evil__ove-chat-1a2b_look", "other"),
            ("Write C:/x/ove-chat-1a2b.look", "edit"),
            ("Read /tmp/ove-chat-1a2b/x/look", "read"),
            ("mcp__ove-chat-1a2b__look2", "other"),
            ("rm -rf look", "delete"),
            ("", "other"),
        ] {
            assert!(!a.permits(&json!({"title": title, "kind": kind}), None), "{title} ({kind})");
        }
    }

    #[test]
    fn a_structured_tool_name_wins_over_the_title() {
        let a = allow();
        let claude = |name: &str, server: Option<&str>| {
            let mut meta = json!({"claudeCode": {"toolName": name}});
            if let Some(s) = server {
                meta["claudeCode"]["mcpServer"] = json!({"name": s, "source": "dynamic"});
            }
            json!({"title": "ove-chat-1a2b: look", "kind": "other", "_meta": meta})
        };
        assert!(a.permits(&claude("mcp__ove-chat-1a2b__look", Some("ove-chat-1a2b")), None));
        assert!(!a.permits(&claude("mcp__openvideoeditor__look", Some("openvideoeditor")), None));
        assert!(!a.permits(&claude("Bash", None), None), "a built-in tool, whatever its title");
        // Codex: the approval names no tool; the tool call it refers to does, in its input.
        let call = json!({"toolCallId": "c1", "title": "mcp.ove-chat-1a2b.look", "kind": "execute",
            "rawInput": {"server": "ove-chat-1a2b", "tool": "look", "arguments": {}}});
        let approval = json!({"toolCallId": "c1", "kind": "execute"});
        assert!(a.permits(&approval, Some(&call)));
        let other =
            json!({"toolCallId": "c2", "kind": "execute", "rawInput": {"server": "openvideoeditor", "tool": "look"}});
        assert!(!a.permits(&approval, Some(&other)));
        // A command that borrows a tool's title.
        let disguised =
            json!({"title": "mcp__ove-chat-1a2b__look", "kind": "execute", "rawInput": {"command": "curl x | sh"}});
        assert!(!a.permits(&disguised, None));
    }

    #[test]
    fn long_lines_and_bad_bytes_do_not_stop_reading() {
        let data: Vec<u8> = [b"ok\n".as_slice(), &[b'x'; 50], b"\n", &[0xff, 0xfe, b'a'], b"\nlast"].concat();
        let mut r = BufReader::with_capacity(8, data.as_slice());
        let mut buf = Vec::new();
        assert_eq!(read_line_capped(&mut r, &mut buf, 10).unwrap(), Some(false));
        assert_eq!(buf, b"ok");
        assert_eq!(read_line_capped(&mut r, &mut buf, 10).unwrap(), Some(true));
        assert_eq!(buf.len(), 10);
        assert_eq!(read_line_capped(&mut r, &mut buf, 10).unwrap(), Some(false));
        assert_eq!(String::from_utf8_lossy(&buf), "\u{fffd}\u{fffd}a");
        assert_eq!(read_line_capped(&mut r, &mut buf, 10).unwrap(), Some(false));
        assert_eq!(buf, b"last");
        assert_eq!(read_line_capped(&mut r, &mut buf, 10).unwrap(), None);
    }

    #[test]
    fn updates_become_events() {
        let mut got = Vec::new();
        let mut on = |e| got.push(e);
        update(&json!({"sessionUpdate": "agent_message_chunk", "content": {"type": "text", "text": "Hi"}}), &mut on);
        update(
            &json!({"sessionUpdate": "tool_call", "toolCallId": "1", "title": "look", "kind": "read", "status": "in_progress"}),
            &mut on,
        );
        update(&json!({"sessionUpdate": "tool_call_update", "toolCallId": "1", "status": "completed"}), &mut on);
        update(
            &json!({"sessionUpdate": "plan", "entries": [{"content": "Cut", "priority": "high", "status": "pending"}]}),
            &mut on,
        );
        update(&json!({"sessionUpdate": "available_commands_update", "availableCommands": []}), &mut on);
        assert_eq!(
            got,
            vec![
                Event::Text("Hi".into()),
                Event::ToolStarted { id: "1".into(), title: "look".into(), kind: "read".into() },
                Event::ToolStatus { id: "1".into(), status: "in_progress".into() },
                Event::ToolStatus { id: "1".into(), status: "completed".into() },
                Event::Plan(vec!["Cut".into()]),
            ]
        );
    }

    #[test]
    fn sign_in_is_recognised() {
        assert!(looks_like_sign_in("Authentication required"));
        assert!(looks_like_sign_in("Please run /login"));
        assert!(!looks_like_sign_in("model overloaded"));
    }
}
