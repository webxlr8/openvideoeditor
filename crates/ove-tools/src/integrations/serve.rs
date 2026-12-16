//! `ove integrations serve <id>` (design D7 and "Security review" 1, 10, 14): the only way an integration's tool server
//! starts. It re-checks the installed files, refuses an integration that is off or revoked, gives the server a cleared
//! environment with only its declared secrets and its output folder, passes MCP through on stdin and stdout, removes
//! secret values from what the server prints on stderr, and ends the server when the agent that started it is gone.

use std::io::{BufRead, Write};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

use super::install::hash_tree;
use super::secrets::SecretStore;
use super::{Installed, IntegrationStore};
use crate::fail::Fail;

/// How a server will be started: the program, its arguments and its whole environment.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Launch {
    pub program: PathBuf,
    pub args: Vec<String>,
    pub env: Vec<(String, String)>,
    pub cwd: PathBuf,
    /// Secret values, removed from what the server prints.
    pub secrets: Vec<String>,
}

/// The few variables a program needs to run, from the current environment.
fn base_env() -> Vec<(String, String)> {
    let keep: &[&str] = if cfg!(windows) {
        &["SystemRoot", "windir", "USERPROFILE", "APPDATA", "LOCALAPPDATA", "TEMP", "TMP", "HOMEDRIVE", "HOMEPATH"]
    } else {
        &["HOME", "TMPDIR", "LANG", "LC_ALL", "USER"]
    };
    let mut env: Vec<(String, String)> =
        keep.iter().filter_map(|k| std::env::var(k).ok().map(|v| ((*k).to_string(), v))).collect();
    let path = if cfg!(windows) {
        std::env::var("SystemRoot")
            .map(|r| format!("{r}\\System32;{r}"))
            .unwrap_or_else(|_| "C:\\Windows\\System32".into())
    } else {
        "/usr/bin:/bin".into()
    };
    env.push(("PATH".into(), path));
    env
}

/// Checks an installed integration and builds its launch. `Err` names why it may not start.
pub fn launch(store: &IntegrationStore, secrets: &dyn SecretStore, id: &str) -> Result<Launch, Fail> {
    let i: Installed =
        store.get(id).ok_or_else(|| Fail::new("integrations.notInstalled", format!("`{id}` is not installed")))?;
    if let Some(why) = &i.revoked {
        return Err(Fail::new("integrations.revoked", format!("`{id}` was revoked by the registry: {why}")));
    }
    if !i.enabled {
        return Err(Fail::new("integrations.off", format!("`{id}` is turned off")));
    }
    let bin = i
        .server_bin
        .as_ref()
        .ok_or_else(|| Fail::new("integrations.noServer", format!("`{id}` has no tool server on this computer")))?;
    let dir = store.dir(id);
    // Nothing changed or added since install.
    let now = hash_tree(&dir, &dir.join("server"))?;
    if now != i.server_files {
        return Err(Fail::new(
            "integrations.tampered",
            format!("`{id}`'s files changed since it was installed; remove it and install it again"),
        ));
    }
    let program_file = dir.join(bin);
    let (program, args) = match &i.node {
        Some(node) => {
            let node = PathBuf::from(node);
            let ok = node.is_absolute()
                && node.is_file()
                && (!cfg!(windows) || node.file_name().is_some_and(|n| n.eq_ignore_ascii_case("node.exe")));
            if !ok {
                return Err(Fail::new(
                    "integrations.node",
                    format!("Node.js is no longer at {}; install it again (nodejs.org)", node.display()),
                ));
            }
            (node, vec!["--no-addons".into(), program_file.display().to_string()])
        }
        None => (program_file, vec![]),
    };
    let mut env = base_env();
    let out = store.out_dir(id);
    std::fs::create_dir_all(&out).map_err(|e| Fail::new("integrations.io", e.to_string()))?;
    env.push(("OVE_INTEGRATION_OUT".into(), out.display().to_string()));
    let mut missing = Vec::new();
    let mut values = Vec::new();
    for s in &i.manifest.secrets {
        match secrets.get(id, &s.env)? {
            Some(v) => {
                values.push(v.clone());
                env.push((s.env.clone(), v));
            }
            None => missing.push(s.label.clone()),
        }
    }
    if !missing.is_empty() {
        return Err(Fail::new(
            "integrations.secretMissing",
            format!("`{id}` needs its {} (Settings → Integrations)", missing.join(", ")),
        ));
    }
    Ok(Launch { program, args, env, cwd: out, secrets: values })
}

/// Replaces every secret value in `line`.
pub fn redact(line: &str, secrets: &[String]) -> String {
    secrets.iter().filter(|s| s.len() >= 4).fold(line.to_string(), |l, s| l.replace(s.as_str(), "•••"))
}

/// Whether the process that started this one is gone (it was re-parented).
#[cfg(unix)]
fn parent_gone(original: u32) -> bool {
    std::os::unix::process::parent_id() != original
}

/// Starts the server and waits for it; returns its exit code. Stdin and stdout are the server's own (MCP).
pub fn run(l: &Launch) -> Result<i32, Fail> {
    run_inner(l, None)
}

/// How often a running server's integration is checked for being turned off, revoked or removed.
pub const WATCH_EVERY: std::time::Duration = std::time::Duration::from_secs(1);

/// [`run`], ending the server within [`WATCH_EVERY`] once integration `id` in `store` is turned off, revoked or
/// removed (design "Security review" 10): chats and connected agents keep no server of an integration that is off.
pub fn run_while_on(l: &Launch, store: &IntegrationStore, id: &str) -> Result<i32, Fail> {
    run_inner(l, Some((store.clone(), id.to_string())))
}

fn run_inner(l: &Launch, watch: Option<(IntegrationStore, String)>) -> Result<i32, Fail> {
    let mut cmd = Command::new(&l.program);
    cmd.args(&l.args)
        .env_clear()
        .envs(l.env.iter().map(|(k, v)| (k, v)))
        .current_dir(&l.cwd)
        .stdin(Stdio::inherit())
        .stdout(Stdio::inherit())
        .stderr(Stdio::piped());
    ove_agents::tree::prepare(&mut cmd);
    let mut child = cmd
        .spawn()
        .map_err(|e| Fail::new("integrations.start", format!("could not start {}: {e}", l.program.display())))?;
    let killer = ove_agents::tree::adopt(&child);
    if let Some(err) = child.stderr.take() {
        let secrets = l.secrets.clone();
        std::thread::spawn(move || {
            let mut out = std::io::stderr();
            for line in std::io::BufReader::new(err).lines().map_while(Result::ok) {
                let _ = writeln!(out, "{}", redact(&line, &secrets));
            }
        });
    }
    // The agent (our parent) ending must end the server too; on Windows the job object already does.
    #[cfg(unix)]
    {
        let parent = std::os::unix::process::parent_id();
        let k = killer.clone();
        std::thread::spawn(move || {
            loop {
                std::thread::sleep(std::time::Duration::from_millis(500));
                if parent_gone(parent) {
                    k.kill();
                    break;
                }
            }
        });
    }
    let done = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false));
    if let Some((store, id)) = watch {
        let k = killer.clone();
        let done = done.clone();
        std::thread::spawn(move || {
            loop {
                std::thread::sleep(WATCH_EVERY);
                if done.load(std::sync::atomic::Ordering::SeqCst) {
                    break;
                }
                let why = match store.get(&id) {
                    None => Some("it was removed"),
                    Some(i) if i.revoked.is_some() => Some("the registry revoked it"),
                    Some(i) if !i.enabled => Some("it was turned off"),
                    Some(_) => None,
                };
                if let Some(why) = why {
                    eprintln!("ove: stopped the {id} tool server: {why}");
                    k.kill();
                    break;
                }
            }
        });
    }
    let status = child.wait().map_err(|e| Fail::new("integrations.start", e.to_string()));
    done.store(true, std::sync::atomic::Ordering::SeqCst);
    let status = status?;
    killer.kill();
    Ok(status.code().unwrap_or(1))
}

/// The program `ove integrations serve` lives in, for configurations that start it: always an absolute path.
pub fn serve_command(ove: &Path, id: &str) -> (PathBuf, Vec<String>) {
    (ove.to_path_buf(), vec!["integrations".into(), "serve".into(), id.into()])
}
