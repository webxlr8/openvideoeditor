//! Control link between the command line (and the MCP server) and the running app (roadmap change 8).
//!
//! The app listens on a loopback TCP port and publishes `{pid, port, token, version}` in `<library>/.ove-control.json`
//! (owner-only permissions on Unix). A client sends one JSON line `{"token", "method", "params"}` and reads one JSON
//! line back: `{"ok": true, "result": …}` or `{"ok": false, "error": {"code", "message"}}`. Loopback plus the token
//! keeps other users and web pages out; the token changes every launch.
//!
//! Methods the app answers (see `docs/cli/app.md`): `context`, `open`, `seek`, `play`, `pause`, `apply`, `restore`,
//! `undo`, `confirm_spend` (a price card the person answers), `tasks` (background tasks: list, wait, cancel),
//! `notify` (what an agent reads, shown live on the timeline; fire and forget) and `transcribe` (speech recognition for
//! a command line built without it).
#![forbid(unsafe_code)]

use std::io::{BufRead, BufReader, Read, Write};
use std::net::{Ipv4Addr, SocketAddr, TcpListener, TcpStream};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::time::Duration;

use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

/// File name of the endpoint record in the library folder.
pub const ENDPOINT_FILE: &str = ".ove-control.json";

/// Where the running app can be reached.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Endpoint {
    pub pid: u32,
    pub port: u16,
    pub token: String,
    pub version: String,
}

/// Turn ids that start with this are issued by the app's chat to an installed agent's session (`ove mcp --project
/// <p> --turn <id>`). The app admits an edit carrying one only while that chat's turn runs, on its project, and such a
/// session edits only through the app, never the project on disk.
pub const CHAT_TURN_PREFIX: &str = "ove-chat-";

/// A new turn id for the app's chat: [`CHAT_TURN_PREFIX`] and 48 random hex digits.
pub fn new_chat_turn() -> String {
    format!("{CHAT_TURN_PREFIX}{}", new_token())
}

pub fn endpoint_path(library: &Path) -> PathBuf {
    library.join(ENDPOINT_FILE)
}

/// The published endpoint, if any (it may be stale: `call` reports `NotRunning` when nothing answers).
pub fn read_endpoint(library: &Path) -> Option<Endpoint> {
    let text = std::fs::read_to_string(endpoint_path(library)).ok()?;
    serde_json::from_str(&text).ok()
}

/// A refusal or failure from the app.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, thiserror::Error)]
#[error("{message}")]
pub struct Refusal {
    pub code: String,
    pub message: String,
}

impl Refusal {
    pub fn new(code: impl Into<String>, message: impl Into<String>) -> Self {
        Refusal { code: code.into(), message: message.into() }
    }
}

#[derive(Debug, thiserror::Error)]
pub enum CallError {
    #[error("the app is not running")]
    NotRunning,
    #[error("{0}")]
    Refused(Refusal),
    #[error("control link: {0}")]
    Io(String),
}

impl CallError {
    pub fn code(&self) -> &str {
        match self {
            CallError::NotRunning => "app.notRunning",
            CallError::Refused(r) => &r.code,
            CallError::Io(_) => "app.unreachable",
        }
    }
}

#[derive(Debug, Serialize, Deserialize)]
struct Request {
    token: String,
    method: String,
    #[serde(default)]
    params: Value,
}

/// Calls a method on the app serving `library`.
pub fn call(library: &Path, method: &str, params: Value, timeout: Duration) -> Result<Value, CallError> {
    let ep = read_endpoint(library).ok_or(CallError::NotRunning)?;
    call_endpoint(&ep, method, params, timeout)
}

pub fn call_endpoint(ep: &Endpoint, method: &str, params: Value, timeout: Duration) -> Result<Value, CallError> {
    let addr = SocketAddr::from((Ipv4Addr::LOCALHOST, ep.port));
    let mut s = TcpStream::connect_timeout(&addr, Duration::from_millis(800)).map_err(|_| CallError::NotRunning)?;
    s.set_read_timeout(Some(timeout)).ok();
    s.set_write_timeout(Some(timeout)).ok();
    let req = Request { token: ep.token.clone(), method: method.into(), params };
    let mut line = serde_json::to_string(&req).map_err(|e| CallError::Io(e.to_string()))?;
    line.push('\n');
    s.write_all(line.as_bytes()).map_err(|e| CallError::Io(e.to_string()))?;
    let mut reply = String::new();
    BufReader::new(&s).read_line(&mut reply).map_err(|e| CallError::Io(e.to_string()))?;
    if reply.trim().is_empty() {
        return Err(CallError::Io("the app closed the connection".into()));
    }
    let v: Value = serde_json::from_str(&reply).map_err(|e| CallError::Io(format!("bad reply: {e}")))?;
    if v.get("ok").and_then(Value::as_bool) == Some(true) {
        Ok(v.get("result").cloned().unwrap_or(Value::Null))
    } else {
        let r: Refusal = serde_json::from_value(v.get("error").cloned().unwrap_or(Value::Null))
            .unwrap_or_else(|_| Refusal::new("app.error", "the app refused the request"));
        Err(CallError::Refused(r))
    }
}

/// Handles one request: method, params → result or refusal.
pub type Handler = Arc<dyn Fn(&str, Value) -> Result<Value, Refusal> + Send + Sync>;

/// A running server. Dropping it stops accepting and removes the endpoint file (if it is still ours).
pub struct Server {
    endpoint: Endpoint,
    file: PathBuf,
    stop: Arc<AtomicBool>,
}

impl Server {
    pub fn endpoint(&self) -> &Endpoint {
        &self.endpoint
    }
}

impl Drop for Server {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::SeqCst);
        // Wake the accept loop.
        let _ = TcpStream::connect_timeout(
            &SocketAddr::from((Ipv4Addr::LOCALHOST, self.endpoint.port)),
            Duration::from_millis(200),
        );
        if read_endpoint(self.file.parent().unwrap_or(Path::new("."))).is_some_and(|e| e.token == self.endpoint.token) {
            let _ = std::fs::remove_file(&self.file);
        }
    }
}

fn new_token() -> String {
    let mut b = [0u8; 24];
    if getrandom::fill(&mut b).is_err() {
        // Extremely unlikely; fall back to time + pid entropy.
        let t = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_nanos()).unwrap_or(0);
        b[..16].copy_from_slice(&t.to_le_bytes());
        b[16..20].copy_from_slice(&std::process::id().to_le_bytes());
    }
    b.iter().map(|x| format!("{x:02x}")).collect()
}

/// Writes the endpoint record readable by its owner only, whatever was there before.
///
/// Unix: a fresh temporary file is created with mode 0600 (any stale one is removed first, so neither its old mode
/// nor a link planted in its place is reused), set to 0600 explicitly in case the creation mode was altered, and
/// renamed over `path`, so the record always ends up 0600 even when `path` existed with wider permissions.
///
/// Windows: no ACL is set. The file inherits the ACL of the library folder, which by default is inside the user's
/// profile and so readable only by that user, administrators and SYSTEM. A library placed in a shared folder
/// exposes the token to whoever can read that folder (the token only grants access from this machine's loopback).
fn write_private(path: &Path, text: &str) -> std::io::Result<()> {
    let tmp = path.with_extension("json.tmp");
    match std::fs::remove_file(&tmp) {
        Err(e) if e.kind() != std::io::ErrorKind::NotFound => return Err(e),
        _ => {}
    }
    {
        let mut o = std::fs::OpenOptions::new();
        o.write(true).create_new(true);
        #[cfg(unix)]
        {
            use std::os::unix::fs::OpenOptionsExt;
            o.mode(0o600);
        }
        let mut f = o.open(&tmp)?;
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            f.set_permissions(std::fs::Permissions::from_mode(0o600))?;
        }
        f.write_all(text.as_bytes())?;
        f.sync_all()?;
    }
    std::fs::rename(&tmp, path)
}

fn constant_time_eq(a: &str, b: &str) -> bool {
    a.len() == b.len() && a.bytes().zip(b.bytes()).fold(0u8, |acc, (x, y)| acc | (x ^ y)) == 0
}

/// Most connections handled at once; more are answered `server.busy` straight away.
pub const MAX_CONNECTIONS: usize = 32;

/// A connection slot; freed when dropped (also when the connection thread could not start).
struct Slot(Arc<AtomicUsize>);

impl Drop for Slot {
    fn drop(&mut self) {
        self.0.fetch_sub(1, Ordering::SeqCst);
    }
}

/// Answers a connection over [`MAX_CONNECTIONS`] on the accept thread: read its request briefly (closing with unread
/// data would reset the connection before the client reads the answer), then say why.
fn refuse_busy(conn: TcpStream) {
    conn.set_read_timeout(Some(Duration::from_millis(50))).ok();
    conn.set_write_timeout(Some(Duration::from_millis(200))).ok();
    let mut line = String::new();
    let _ = BufReader::new(&conn).take(64 << 10).read_line(&mut line);
    let reply = json!({"ok": false, "error": {"code": "server.busy", "message": "the app is handling too many control requests; try again"}});
    let mut w = &conn;
    let _ = w.write_all(format!("{reply}\n").as_bytes());
    let _ = w.flush();
    let _ = conn.shutdown(std::net::Shutdown::Write);
}

/// Starts serving `library` on a loopback port and publishes the endpoint. One thread accepts; each connection is
/// handled on its own thread (requests are small and rare), at most [`MAX_CONNECTIONS`] at a time.
pub fn serve(library: &Path, version: &str, handler: Handler) -> std::io::Result<Server> {
    let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, 0))?;
    let port = listener.local_addr()?.port();
    let endpoint = Endpoint { pid: std::process::id(), port, token: new_token(), version: version.into() };
    let file = endpoint_path(library);
    write_private(&file, &serde_json::to_string_pretty(&endpoint).unwrap_or_default())?;
    let stop = Arc::new(AtomicBool::new(false));
    let (stop2, token) = (stop.clone(), endpoint.token.clone());
    let active = Arc::new(AtomicUsize::new(0));
    std::thread::Builder::new().name("control-accept".into()).spawn(move || {
        for conn in listener.incoming() {
            if stop2.load(Ordering::SeqCst) {
                break;
            }
            let Ok(conn) = conn else { continue };
            if active.fetch_add(1, Ordering::SeqCst) >= MAX_CONNECTIONS {
                active.fetch_sub(1, Ordering::SeqCst);
                tracing::warn!("control link: too many connections; refusing one");
                refuse_busy(conn);
                continue;
            }
            let slot = Slot(active.clone());
            let (h, token) = (handler.clone(), token.clone());
            let _ = std::thread::Builder::new().name("control-conn".into()).spawn(move || {
                let _slot = slot;
                handle(conn, &token, &h)
            });
        }
    })?;
    tracing::info!(port, library = %library.display(), "control link listening");
    Ok(Server { endpoint, file, stop })
}

/// Runs the handler; a panic in it becomes an `app.internal` refusal instead of a dropped connection.
fn call_handler(handler: &Handler, method: &str, params: Value) -> Result<Value, Refusal> {
    match std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| handler(method, params))) {
        Ok(r) => r,
        Err(_) => {
            tracing::error!(method, "control link: the handler panicked");
            Err(Refusal::new("app.internal", format!("the app hit an internal error handling `{method}`")))
        }
    }
}

fn handle(conn: TcpStream, token: &str, handler: &Handler) {
    conn.set_read_timeout(Some(Duration::from_secs(10))).ok();
    let mut line = String::new();
    if BufReader::new(&conn).take_line(&mut line).is_err() {
        return;
    }
    let reply = match serde_json::from_str::<Request>(&line) {
        Err(e) => json!({"ok": false, "error": {"code": "request.invalid", "message": e.to_string()}}),
        Ok(r) if !constant_time_eq(&r.token, token) => {
            json!({"ok": false, "error": {"code": "token.invalid", "message": "wrong control token"}})
        }
        Ok(r) => match call_handler(handler, &r.method, r.params) {
            Ok(v) => json!({"ok": true, "result": v}),
            Err(e) => json!({"ok": false, "error": e}),
        },
    };
    let mut w = &conn;
    let _ = w.write_all(format!("{reply}\n").as_bytes());
    let _ = w.flush();
}

/// Reads one line of at most 4 MiB.
trait TakeLine {
    fn take_line(&mut self, out: &mut String) -> std::io::Result<usize>;
}

impl<R: BufRead> TakeLine for R {
    fn take_line(&mut self, out: &mut String) -> std::io::Result<usize> {
        self.take(4 << 20).read_line(out)
    }
}
