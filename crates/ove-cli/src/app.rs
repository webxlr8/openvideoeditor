//! `ove app …`: what the running app shows, and driving its transport.

use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use clap::Subcommand;
use serde_json::{Value, json};

use crate::common::{Ctx, Fail, Out};

#[derive(Subcommand)]
pub enum AppCmd {
    /// The open project, playhead, play state, selection and viewer mode of the running app.
    Context,
    /// Open a project in the app.
    Open {
        /// Project name, id or bundle path.
        project: String,
        /// Open it without bringing a window forward; with no window open (background mode), it opens headless.
        #[arg(long)]
        background: bool,
    },
    /// Start the app when it is not running.
    Start {
        /// Start with no window, only the tray icon. Needs "Keep running when the window is closed" on in Settings →
        /// General; when it is off, the app opens its window as usual.
        #[arg(long)]
        background: bool,
    },
    /// Move the playhead to a time in seconds (pauses).
    Seek { seconds: f64 },
    /// Start playback.
    Play {
        /// Playback rate: 0.5, 1, 1.25, 1.5 or 2 (default: keep the current one).
        #[arg(long)]
        rate: Option<f64>,
    },
    /// Pause playback.
    Pause,
}

pub fn run(ctx: &Ctx, cmd: &AppCmd) -> Out {
    match cmd {
        AppCmd::Context => ctx.tool("app_context", json!({})),
        AppCmd::Open { project, background } => {
            ctx.tool("open_in_app", json!({"project": project, "background": background.then_some(true)}))
        }
        AppCmd::Start { background } => start(&ctx.root, *background),
        AppCmd::Seek { seconds } => ctx.tool("seek", json!({"seconds": seconds})),
        AppCmd::Play { rate } => ctx.tool("play", json!({"rate": rate})),
        AppCmd::Pause => ctx.tool("pause", json!({})),
    }
}

/// How long `ove app start` waits for the app's control link.
const START_TIMEOUT: Duration = Duration::from_secs(45);

/// The app's program: `OVE_APP_BIN`, else next to this `ove` (the app ships `ove` in its own folder).
fn app_program() -> Option<PathBuf> {
    if let Some(p) = std::env::var_os("OVE_APP_BIN").filter(|p| !p.is_empty()) {
        return Some(PathBuf::from(p)).filter(|p| p.is_file());
    }
    // Through a link (`/usr/local/bin/ove`, which Settings installs on macOS) this is the link's path: the app is
    // next to the file the link points to.
    let here = std::env::current_exe().ok()?;
    let here = here.canonicalize().unwrap_or(here);
    let dir = here.parent()?;
    let names: &[&str] =
        if cfg!(windows) { &["OpenVideoEditor.exe", "ove-desktop.exe"] } else { &["OpenVideoEditor", "ove-desktop"] };
    names.iter().map(|n| dir.join(n)).find(|p| p.is_file())
}

fn context(root: &Path) -> Result<Value, ove_control::CallError> {
    ove_control::call(root, "context", json!({}), Duration::from_secs(3))
}

/// What `start` reports from the app's context: whether it shows a window and runs in background mode.
fn started(c: &Value, already: bool, background: bool) -> (Value, String) {
    let window = c.get("window").and_then(Value::as_bool).unwrap_or(true);
    let mode = c.get("backgroundMode").and_then(Value::as_bool).unwrap_or(false);
    let mut text = if already { "the app is already running".to_string() } else { "the app started".to_string() };
    text.push_str(if window { " with its window" } else { " in the background (tray icon only)" });
    if background && !mode {
        text.push_str(
            "; background mode is off, so it shows its window: turn on \"Keep running when the window is closed\" in \
             Settings → General to start without one",
        );
    }
    (json!({"started": !already, "window": window, "backgroundMode": mode, "app": c.get("app")}), text)
}

pub fn start(root: &Path, background: bool) -> Out {
    if let Ok(c) = context(root) {
        return Ok(started(&c, true, background));
    }
    let program = app_program().ok_or_else(|| {
        Fail::new("app.notFound", "the app was not found next to ove; set OVE_APP_BIN to its program")
    })?;
    let mut cmd = std::process::Command::new(&program);
    if background {
        cmd.arg("--background");
    }
    cmd.stdin(std::process::Stdio::null()).stdout(std::process::Stdio::null()).stderr(std::process::Stdio::null());
    cmd.spawn().map_err(|e| Fail::new("app.start", format!("could not start {}: {e}", program.display())))?;
    let until = Instant::now() + START_TIMEOUT;
    loop {
        match context(root) {
            Ok(c) => return Ok(started(&c, false, background)),
            Err(_) if Instant::now() < until => std::thread::sleep(Duration::from_millis(250)),
            Err(e) => return Err(Fail::new("app.start", format!("the app did not answer within 45 s: {e}"))),
        }
    }
}
