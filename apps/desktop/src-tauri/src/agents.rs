//! The AI agents installed on this computer (`ove-agents`): which are there, and Connect.

use std::path::PathBuf;

use serde::{Deserialize, Serialize};
use specta::Type;
use tauri_specta::Event;

use crate::error::{AppError, AppResult, ErrorCode};
use crate::worker;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Type)]
#[serde(rename_all = "camelCase")]
pub enum AgentState {
    /// Installed, and it answered with its version.
    Ready,
    /// Installed, but it did not answer in time.
    Found,
    NotInstalled,
}

/// One supported agent as found on this computer.
#[derive(Debug, Clone, Serialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct AgentInfo {
    pub id: String,
    /// The name to show (as the vendor allows it).
    pub name: String,
    pub vendor: String,
    pub state: AgentState,
    pub version: Option<String>,
    /// Where to get the agent.
    pub get_it: String,
    /// Whether Connect does the work (true), or the person follows `connect_instructions` (false).
    pub connect_runs: bool,
    /// The command Connect runs, or what to do by hand.
    pub connect_instructions: String,
    /// Installed, but its chat starts through an npm connector and Node.js (npx) is not on this computer.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[specta(optional)]
    pub needs_node: Option<bool>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Type)]
#[serde(rename_all = "camelCase")]
pub enum AgentConnectStatus {
    Connected,
    AlreadyConnected,
    /// Nothing was run: the person follows the instructions.
    Manual,
    Failed,
}

#[derive(Debug, Clone, Serialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct AgentConnect {
    pub status: AgentConnectStatus,
    pub instructions: String,
    /// What the agent printed, or why nothing was run.
    pub detail: String,
}

/// The `ove` program that ships with the app: next to the app's own program (macOS, Windows, a development build),
/// `/usr/bin/ove` from the Linux package, else whatever `ove` the search path has.
pub(crate) fn ove_program(env: &ove_agents::Env) -> PathBuf {
    let name = if cfg!(windows) { "ove.exe" } else { "ove" };
    let beside = std::env::current_exe().ok().and_then(|p| p.parent().map(|d| d.join(name)));
    beside
        .filter(|p| p.is_file())
        .or_else(|| Some(PathBuf::from("/usr/bin/ove")).filter(|p| p.is_file()))
        .or_else(|| ove_agents::find_program(&["ove"], env))
        .unwrap_or_else(|| PathBuf::from(name))
}

/// Whether an installed agent cannot chat from the app because its connector needs npx, which is not there.
fn needs_node(d: &ove_agents::Detected, npx_found: bool) -> bool {
    !npx_found
        && d.state != ove_agents::State::NotInstalled
        && ove_agents::agent(&d.id).is_some_and(|s| matches!(s.acp, ove_agents::AcpStart::Adapter { .. }))
}

fn info(d: ove_agents::Detected, ove: &std::path::Path, npx_found: bool) -> AgentInfo {
    let instructions = ove_agents::agent(&d.id).map(|s| ove_agents::connect_instructions(s, ove)).unwrap_or_default();
    let needs_node = needs_node(&d, npx_found).then_some(true);
    AgentInfo {
        needs_node,
        state: match d.state {
            ove_agents::State::Ready => AgentState::Ready,
            ove_agents::State::Found => AgentState::Found,
            ove_agents::State::NotInstalled => AgentState::NotInstalled,
        },
        id: d.id,
        name: d.name,
        vendor: d.vendor,
        version: d.version,
        get_it: d.get_it,
        connect_runs: d.connect_runs,
        connect_instructions: instructions,
    }
}

/// The supported agents and whether each is installed. Starts each agent's program for its version, so it runs off
/// the main thread; it reads none of an agent's files.
#[tauri::command]
#[specta::specta]
pub async fn detect_agents() -> AppResult<Vec<AgentInfo>> {
    worker::blocking("detect_agents", || {
        let env = ove_agents::Env::from_process();
        let ove = ove_program(&env);
        let found = ove_agents::detect_all(&env, &ove_agents::Limits::default());
        let npx_found = ove_agents::find_program(&["npx"], &env).is_some();
        Ok(found
            .into_iter()
            .map(|mut d| {
                // The end-to-end suite's stand-in takes an agent's place (development builds only).
                let stand_in = crate::local_agent::override_launch(&d.id).is_some();
                if stand_in {
                    d.state = ove_agents::State::Ready;
                    d.version = Some("stand-in".into());
                }
                info(d, &ove, npx_found || stand_in)
            })
            .collect())
    })
    .await
}

/// How far `prepare_agent`'s download of an agent's connector is, about once a second while it runs.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Type, Event)]
#[serde(rename_all = "camelCase")]
pub struct AgentPrepareProgress {
    /// The agent's id.
    pub id: String,
    pub done_bytes: f64,
    /// About how many bytes in all, when the size of the pinned connector is known.
    pub total_bytes: Option<f64>,
}

/// Downloads the connector an installed agent's chat starts through, ahead of the first chat (Home and Settings →
/// Storage offer it with the essentials), reporting `AgentPrepareProgress`. `false` when the agent needs none.
#[tauri::command]
#[specta::specta]
pub async fn prepare_agent(app: tauri::AppHandle, id: String) -> AppResult<bool> {
    worker::blocking("prepare_agent", move || {
        let spec = ove_agents::agent(&id)
            .ok_or_else(|| AppError::new(ErrorCode::NotFound, format!("{id} is not an agent this app supports.")))?;
        let never = std::sync::atomic::AtomicBool::new(false);
        let mut report = |p: ove_agents::adapter::Progress| {
            let _ = AgentPrepareProgress {
                id: id.clone(),
                done_bytes: p.done_bytes as f64,
                total_bytes: p.total_bytes.map(|t| t as f64),
            }
            .emit(&app);
        };
        ove_agents::adapter::download(spec, &ove_agents::Env::from_process(), &never, &mut report)
            .map_err(|e| AppError::new(ErrorCode::Io, format!("{} could not be prepared: {e}", spec.name)))
    })
    .await
}

/// Whether the person is signed in to an installed agent, asked of the agent's own status command (`claude auth
/// status`, `codex login status`), off the main thread: `true`, `false`, or `null` when it cannot tell (another
/// agent, an API key in the environment, no clear answer). The chat's "sign in" card (`needsSignIn`) follows it.
#[tauri::command]
#[specta::specta]
pub async fn agent_sign_in(app: tauri::AppHandle, id: String) -> AppResult<Option<bool>> {
    use tauri::Manager;
    worker::blocking("agent_sign_in", move || {
        let spec = ove_agents::agent(&id)
            .ok_or_else(|| AppError::new(ErrorCode::NotFound, format!("{id} is not an agent this app supports.")))?;
        // A stand-in (end-to-end suite) or an API key: signing in is not what the agent needs.
        if crate::local_agent::override_launch(spec.id).is_some() || crate::local_agent::api_key_env(spec).is_some() {
            return Ok(None);
        }
        let env = ove_agents::Env::from_process();
        let Some(program) = ove_agents::find_program(spec.programs, &env) else { return Ok(None) };
        let signed_in = ove_agents::signed_in(spec, &program);
        if let (Some(s), Some(agents)) = (signed_in, app.try_state::<crate::local_agent::LocalAgents>()) {
            agents.set_needs_sign_in(spec.id, !s);
        }
        Ok(signed_in)
    })
    .await
}

/// A Claude sign-in another app keeps (see `ove_agents::profile`).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct ClaudeSignIn {
    /// Its settings folder: what the `claudeProfile` preference takes.
    pub dir: String,
    /// The app that keeps it.
    pub app: String,
}

/// The Claude sign-ins other apps keep that are signed in now, for the chat to offer when Claude's own is signed out.
#[tauri::command]
#[specta::specta]
pub async fn claude_sign_ins() -> AppResult<Vec<ClaudeSignIn>> {
    worker::blocking("claude_sign_ins", || {
        let env = ove_agents::Env::from_process();
        let (Some(spec), Some(home)) = (ove_agents::agent("claude"), env.home.as_deref()) else { return Ok(vec![]) };
        let Some(program) = ove_agents::find_program(spec.programs, &env) else { return Ok(vec![]) };
        Ok(ove_agents::profile::found(home)
            .into_iter()
            .filter(|p| ove_agents::signed_in_with(spec, &program, Some(&p.dir)) == Some(true))
            .filter_map(|p| Some(ClaudeSignIn { dir: p.dir.to_str()?.to_string(), app: p.app.to_string() }))
            .collect())
    })
    .await
}

/// Makes every Claude the app starts use the sign-in chosen in the preferences.
pub fn use_claude_profile(dir: Option<&str>) {
    if !ove_agents::profile::choose(dir.map(std::path::Path::new), ove_agents::home().as_deref()) {
        tracing::warn!("the chosen Claude sign-in is no longer there; using Claude's own");
    }
}

/// Gives an installed agent the editing guide and the app's MCP server, through the agent's own command. Only a
/// command checked against a real install is run; for the others the answer says what to do.
#[tauri::command]
#[specta::specta]
pub async fn connect_agent(id: String) -> AppResult<AgentConnect> {
    worker::blocking("connect_agent", move || {
        let spec = ove_agents::agent(&id)
            .ok_or_else(|| AppError::new(ErrorCode::NotFound, format!("{id} is not an agent this app supports.")))?;
        let env = ove_agents::Env::from_process();
        let limits = ove_agents::Limits::default();
        let ove = ove_program(&env);
        let found = ove_agents::detect(spec, &env, &limits);
        let Some(program) = found.path.map(PathBuf::from) else {
            return Err(AppError::new(
                ErrorCode::NotFound,
                format!("{} is not installed on this computer.", spec.name),
            ));
        };
        // The guide first: an agent that reads skills gets it even when registering the server needs the person.
        if let Some(dir) = env.home.as_deref().and_then(|h| ove_agents::skills_dir(spec, h))
            && let Err(e) = ove_agents::install_guide(&ove, &dir, &limits)
        {
            tracing::warn!(agent = spec.id, error = %e, "the editing guide could not be installed");
        }
        let out = ove_agents::connect(spec, &program, &ove, &limits);
        Ok(AgentConnect {
            status: match out.status {
                ove_agents::ConnectStatus::Connected => AgentConnectStatus::Connected,
                ove_agents::ConnectStatus::AlreadyConnected => AgentConnectStatus::AlreadyConnected,
                ove_agents::ConnectStatus::Manual => AgentConnectStatus::Manual,
                ove_agents::ConnectStatus::Failed => AgentConnectStatus::Failed,
            },
            instructions: out.instructions,
            detail: out.detail,
        })
    })
    .await
}

/// Opens a terminal in the open project's folder (the library when none is open) with `id` (Claude or Codex)
/// running, given the editing guide and the app's MCP server for that session only (add-agent-cli-and-mcp 3.5). The
/// agent's own configuration is not changed.
#[tauri::command]
#[specta::specta]
pub async fn open_agent_terminal(app: tauri::AppHandle, id: String) -> AppResult<()> {
    use tauri::Manager;
    worker::blocking("open_agent_terminal", move || {
        let spec = ove_agents::agent(&id)
            .ok_or_else(|| AppError::new(ErrorCode::NotFound, format!("{id} is not an agent this app supports.")))?;
        let env = ove_agents::Env::from_process();
        let limits = ove_agents::Limits::default();
        let ove = ove_program(&env);
        let library = ove_store::library::resolve_library(None)?;
        let config_dir =
            app.path().app_local_data_dir().unwrap_or_else(|_| std::env::temp_dir()).join("agent-terminal");
        let start = ove_agents::terminal_start(spec, &ove, &library, &config_dir.join(format!("{}-mcp.json", spec.id)))
            .ok_or_else(|| {
                AppError::new(ErrorCode::InvalidArgument, format!("{} can't be started from the app yet.", spec.name))
            })?;
        if let Some((path, contents)) = &start.file {
            std::fs::create_dir_all(&config_dir)
                .and_then(|()| std::fs::write(path, contents))
                .map_err(|e| AppError::new(ErrorCode::Io, format!("Could not prepare {}: {e}", spec.name)))?;
        }
        let args = start.args;
        let program = ove_agents::detect(spec, &env, &limits).path.map(PathBuf::from).ok_or_else(|| {
            AppError::new(ErrorCode::NotFound, format!("{} is not installed on this computer.", spec.name))
        })?;
        let state = app.state::<crate::AppState>();
        let dir = crate::projects::lock(&state.projects.open)?
            .as_ref()
            .map(|p| p.bundle().to_path_buf())
            .unwrap_or_else(|| library.clone());
        if let Some(skills) = env.home.as_deref().and_then(|h| ove_agents::skills_dir(spec, h))
            && let Err(e) = ove_agents::install_guide(&ove, &skills, &limits)
        {
            tracing::warn!(agent = spec.id, error = %e, "the editing guide could not be installed");
        }
        open_terminal(&dir, &program, &args, &env)
            .map_err(|e| AppError::new(ErrorCode::Io, format!("Could not open a terminal: {e}")))?;
        tracing::info!(agent = spec.id, dir = %dir.display(), "agent started in a terminal");
        Ok(())
    })
    .await
}

/// Starts `program args` in a new terminal window whose working folder is `dir`.
fn open_terminal(
    dir: &std::path::Path,
    program: &std::path::Path,
    args: &[String],
    env: &ove_agents::Env,
) -> std::io::Result<()> {
    use std::process::Command;
    #[cfg(windows)]
    {
        // Windows Terminal when it is there (`wt -d <dir> <command>`), else a console window.
        let _ = env;
        let mut cmd = if let Some(wt) = ove_agents::find_program(&["wt"], env) {
            let mut cmd = Command::new(wt);
            cmd.arg("-d").arg(dir).arg(program).args(args);
            cmd
        } else {
            let mut cmd = Command::new(program);
            cmd.args(args).current_dir(dir);
            cmd
        };
        if let Some(profile) = ove_agents::profile::chosen() {
            cmd.env("CLAUDE_CONFIG_DIR", profile);
        }
        cmd.spawn()?;
        Ok(())
    }
    #[cfg(target_os = "macos")]
    {
        // A `.command` file opened with Terminal: unlike telling Terminal what to run over Apple Events, this needs no
        // automation permission. The file removes itself as it starts.
        use std::io::Write;
        use std::os::unix::fs::OpenOptionsExt;
        let _ = env;
        let stamp =
            std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_nanos()).unwrap_or(0);
        let file = std::env::temp_dir().join(format!("ove-agent-{}-{stamp}.command", std::process::id()));
        let mut f = std::fs::OpenOptions::new().write(true).create_new(true).mode(0o700).open(&file)?;
        f.write_all(terminal_script(dir, program, args).as_bytes())?;
        drop(f);
        let status = Command::new("/usr/bin/open").arg("-a").arg("Terminal").arg(&file).status()?;
        if !status.success() {
            let _ = std::fs::remove_file(&file);
            return Err(std::io::Error::other(format!("Terminal could not be opened ({status})")));
        }
        Ok(())
    }
    #[cfg(all(unix, not(target_os = "macos")))]
    {
        let _ = env;
        let mut cmd = Command::new("x-terminal-emulator");
        if let Some(profile) = ove_agents::profile::chosen() {
            cmd.env("CLAUDE_CONFIG_DIR", profile);
        }
        cmd.arg("-e").arg(program).args(args).current_dir(dir).spawn()?;
        Ok(())
    }
}

/// The shell script a macOS Terminal window runs: it deletes itself, goes to `dir` and starts `program args`. Every
/// value is single-quoted, so no path or argument can change the command.
#[cfg(any(target_os = "macos", all(test, unix)))]
fn terminal_script(dir: &std::path::Path, program: &std::path::Path, args: &[String]) -> String {
    let profile = ove_agents::profile::chosen();
    let q = |s: &str| format!("'{}'", s.replace('\'', r"'\''"));
    let line = std::iter::once(q(&program.display().to_string()))
        .chain(args.iter().map(|a| q(a)))
        .collect::<Vec<_>>()
        .join(" ");
    let set =
        profile.map(|d| format!("export CLAUDE_CONFIG_DIR={}\n", q(&d.display().to_string()))).unwrap_or_default();
    format!("#!/bin/sh\nrm -f \"$0\"\ncd {} || exit 1\n{set}exec {line}\n", q(&dir.display().to_string()))
}

#[cfg(all(test, unix))]
mod tests {
    use super::terminal_script;

    /// The Terminal script runs the program in the folder with every argument intact, and removes itself.
    #[test]
    fn terminal_script_quotes_everything_and_removes_itself() {
        let dir = tempfile::tempdir().unwrap();
        let work = dir.path().join("it's a folder");
        std::fs::create_dir(&work).unwrap();
        let args = vec!["--mcp-config".to_string(), r#"{"a": "b c", "d": "it's $HOME `x`"}"#.to_string()];
        let script = dir.path().join("run.command");
        std::fs::write(&script, terminal_script(&work, std::path::Path::new("/bin/echo"), &args)).unwrap();
        let out = std::process::Command::new("/bin/sh").arg(&script).output().unwrap();
        assert!(out.status.success(), "{}", String::from_utf8_lossy(&out.stderr));
        assert_eq!(String::from_utf8_lossy(&out.stdout), format!("{} {}\n", args[0], args[1]));
        assert!(!script.exists(), "the script removes itself");
        let pwd = terminal_script(&work, std::path::Path::new("/bin/pwd"), &[]);
        std::fs::write(&script, pwd).unwrap();
        let out = std::process::Command::new("/bin/sh").arg(&script).output().unwrap();
        let shown = std::path::PathBuf::from(String::from_utf8_lossy(&out.stdout).trim());
        assert_eq!(shown.canonicalize().unwrap(), work.canonicalize().unwrap(), "runs in the folder");
    }
}

#[cfg(test)]
mod needs_node_tests {
    use super::*;

    fn found(id: &str, state: ove_agents::State) -> ove_agents::Detected {
        ove_agents::Detected {
            id: id.into(),
            name: id.into(),
            vendor: String::new(),
            state,
            path: None,
            version: None,
            get_it: String::new(),
            connect_runs: false,
        }
    }

    #[test]
    fn only_installed_agents_with_an_npm_connector_need_node_when_npx_is_missing() {
        use ove_agents::State::{NotInstalled, Ready};
        assert!(needs_node(&found("claude", Ready), false));
        assert!(needs_node(&found("codex", Ready), false));
        assert!(!needs_node(&found("claude", Ready), true), "npx is there");
        assert!(!needs_node(&found("claude", NotInstalled), false), "not installed: nothing to warn about");
        assert!(!needs_node(&found("opencode", Ready), false), "speaks the protocol itself");
        let shown = info(found("codex", Ready), std::path::Path::new("/x/ove"), false);
        assert_eq!(shown.needs_node, Some(true));
        assert_eq!(
            serde_json::to_value(info(found("codex", Ready), std::path::Path::new("/x/ove"), true))
                .unwrap()
                .get("needsNode"),
            None
        );
    }
}
