//! Giving installed agents an integration's tool server (add-integrations-marketplace task 3.5): Claude Code and Codex
//! through their own `mcp add` / `mcp remove` commands, Cursor through its `mcp.json`. Every entry runs
//! `ove integrations serve <id>`, which reads the integration's secrets from the keychain when it starts, so no
//! agent's configuration ever holds a secret. Removing the integration removes the entries again.

use std::path::Path;

use serde_json::{Value, json};

use crate::clients::{self, ClientEnv};
use crate::run::{self, Limits};

/// The agents an integration can be added to.
pub const AGENTS: &[&str] = &["claude", "codex", "cursor"];

/// Most characters of an id kept in a server name: agents cap a tool's whole name (`mcp__<server>__<tool>`) near 64.
const NAME_ID_CHARS: usize = 24;

/// The name an integration's server has in an agent's configuration: `ove-int-<id>`, with a long id shortened and
/// told apart by a hash of the whole id.
pub fn server_name(id: &str) -> String {
    if id.len() <= NAME_ID_CHARS {
        return format!("ove-int-{id}");
    }
    // FNV-1a: stable across builds and platforms.
    let hash = id.bytes().fold(0x811c_9dc5_u32, |h, b| (h ^ u32::from(b)).wrapping_mul(0x0100_0193));
    let short: String = id.chars().take(NAME_ID_CHARS).collect();
    format!("ove-int-{}-{:06x}", short.trim_end_matches('-'), hash & 0xff_ffff)
}

fn serve_args(ove: &Path, id: &str) -> Vec<String> {
    vec![ove.display().to_string(), "integrations".into(), "serve".into(), id.into()]
}

/// The agent's command that adds the server (checked against Claude Code 2.1.322 and codex-cli 0.154.0, 2026-12-15).
pub fn add_args(agent: &str, ove: &Path, id: &str) -> Option<Vec<String>> {
    let name = server_name(id);
    let head: Vec<String> = match agent {
        "claude" => vec!["mcp".into(), "add".into(), "--scope".into(), "user".into(), name, "--".into()],
        "codex" => vec!["mcp".into(), "add".into(), name, "--".into()],
        _ => return None,
    };
    Some(head.into_iter().chain(serve_args(ove, id)).collect())
}

/// The agent's command that removes the server.
pub fn remove_args(agent: &str, id: &str) -> Option<Vec<String>> {
    let name = server_name(id);
    match agent {
        "claude" => Some(vec!["mcp".into(), "remove".into(), "--scope".into(), "user".into(), name]),
        "codex" => Some(vec!["mcp".into(), "remove".into(), name]),
        _ => None,
    }
}

/// Adds the integration's server to `agent`. `program` is the agent's program (Claude Code, Codex); Cursor's file is
/// found through `env`. Asking twice changes nothing the second time.
pub fn connect(
    agent: &str,
    program: Option<&Path>,
    env: &ClientEnv,
    ove: &Path,
    id: &str,
    limits: &Limits,
) -> Result<(), String> {
    if agent == "cursor" {
        let file = env.config_file("cursor").ok_or("Cursor has no configuration folder on this computer")?;
        let entry = json!({"command": ove.display().to_string(), "args": &serve_args(ove, id)[1..]});
        return clients::set_server(&file, &server_name(id), Some(entry)).map(|_| ());
    }
    let args = add_args(agent, ove, id).ok_or_else(|| format!("{agent} cannot be given integrations"))?;
    let program = program.ok_or_else(|| format!("{agent} is not installed on this computer"))?;
    // Replacing an earlier entry (another `ove`, after the app moved) keeps the command current.
    if let Some(remove) = remove_args(agent, id) {
        let _ = run::run_limited(program, &remove, limits.connect);
    }
    match run::run_limited(program, &args, limits.connect) {
        Some(r) if r.success => Ok(()),
        Some(r) => Err(r.text()),
        None => Err(format!("{agent} did not answer in time, or could not be started")),
    }
}

/// Removes the integration's server from `agent`; returns whether there was one. Nothing installed: nothing to do.
pub fn disconnect(
    agent: &str,
    program: Option<&Path>,
    env: &ClientEnv,
    id: &str,
    limits: &Limits,
) -> Result<bool, String> {
    if agent == "cursor" {
        let Some(file) = env.config_file("cursor") else { return Ok(false) };
        return clients::set_server(&file, &server_name(id), None);
    }
    let (Some(program), Some(args)) = (program, remove_args(agent, id)) else { return Ok(false) };
    match run::run_limited(program, &args, limits.connect) {
        Some(r) if r.success => Ok(!r.text().contains("No MCP server")),
        Some(r) if r.text().contains("No MCP server") => Ok(false),
        Some(r) => Err(r.text()),
        None => Err(format!("{agent} did not answer in time, or could not be started")),
    }
}

/// The agent's program (Claude Code, Codex) when installed; Cursor is reached through its configuration folder.
pub fn program(agent: &str) -> Option<std::path::PathBuf> {
    let spec = crate::agent(agent)?;
    crate::find_program(spec.programs, &crate::Env::from_process())
}

/// Removes the integration `id` from each of `agents` (the ones it was added to); returns what could not be removed,
/// as `agent: reason`.
pub fn disconnect_all(agents: &[String], id: &str) -> Vec<String> {
    let env = ClientEnv::from_process();
    let limits = Limits::default();
    agents
        .iter()
        .filter_map(|a| disconnect(a, program(a).as_deref(), &env, id, &limits).err().map(|e| format!("{a}: {e}")))
        .collect()
}

/// The entry a JSON configuration holds for the integration, if any (for status and tests).
pub fn json_entry(text: &str, id: &str) -> Option<Value> {
    serde_json::from_str::<Value>(text).ok()?.get("mcpServers")?.get(server_name(id)).cloned()
}

#[cfg(test)]
#[allow(clippy::unwrap_used, reason = "test code")]
mod tests {
    use super::*;

    fn env(home: &Path) -> ClientEnv {
        ClientEnv { home: Some(home.to_path_buf()), os: "macos", ..ClientEnv::default() }
    }

    #[test]
    fn server_names_are_short_stable_and_distinct() {
        assert_eq!(server_name("freesound"), "ove-int-freesound");
        let a = server_name("a-very-long-integration-name-for-sounds");
        let b = server_name("a-very-long-integration-name-for-music");
        assert!(a.starts_with("ove-int-a-very-long-integration-") && a != b, "{a} {b}");
        assert!(format!("mcp__{a}__search_sounds").len() <= 64, "{a}");
        assert_eq!(a, server_name("a-very-long-integration-name-for-sounds"));
    }

    #[test]
    fn cursor_gets_the_serve_command_and_no_secret_and_loses_it_on_disconnect() {
        let d = tempfile::tempdir().unwrap();
        let e = env(d.path());
        let ove = Path::new("/Applications/OpenVideoEditor.app/Contents/MacOS/ove");
        // Not installed: nothing is created.
        assert!(connect("cursor", None, &e, ove, "freesound", &Limits::default()).is_err());
        assert!(!d.path().join(".cursor/mcp.json").exists());
        std::fs::create_dir(d.path().join(".cursor")).unwrap();
        let file = d.path().join(".cursor/mcp.json");
        std::fs::write(&file, r#"{"mcpServers": {"mine": {"command": "x"}}, "other": 1}"#).unwrap();
        connect("cursor", None, &e, ove, "freesound", &Limits::default()).unwrap();
        connect("cursor", None, &e, ove, "freesound", &Limits::default()).unwrap();
        let text = std::fs::read_to_string(&file).unwrap();
        let entry = json_entry(&text, "freesound").unwrap();
        assert_eq!(
            entry,
            json!({"command": ove.display().to_string(), "args": ["integrations", "serve", "freesound"]})
        );
        assert!(entry.get("env").is_none() && !text.to_lowercase().contains("key"), "no secret in the file: {text}");
        let v: Value = serde_json::from_str(&text).unwrap();
        assert_eq!((v["mcpServers"]["mine"]["command"].as_str(), v["other"].as_i64()), (Some("x"), Some(1)));
        assert!(disconnect("cursor", None, &e, "freesound", &Limits::default()).unwrap());
        assert!(!disconnect("cursor", None, &e, "freesound", &Limits::default()).unwrap());
        let text = std::fs::read_to_string(&file).unwrap();
        assert!(json_entry(&text, "freesound").is_none() && text.contains("\"mine\""), "{text}");
    }

    #[cfg(unix)]
    #[test]
    fn claude_and_codex_are_asked_with_their_own_commands() {
        use std::os::unix::fs::PermissionsExt;
        let d = tempfile::tempdir().unwrap();
        let log = d.path().join("calls.log");
        let agent = d.path().join("agent");
        // A stand-in agent: records each call; `remove` of a server it does not have says so, as both agents do.
        let script = format!(
            "#!/bin/sh\necho \"$@\" >> '{}'\ncase \"$2\" in remove) [ -f '{0}.has' ] && rm '{0}.has' || echo 'No MCP server named x';; add) touch '{0}.has';; esac\n",
            log.display()
        );
        std::fs::write(&agent, script).unwrap();
        std::fs::set_permissions(&agent, std::fs::Permissions::from_mode(0o755)).unwrap();
        let e = env(d.path());
        let ove = Path::new("/x/ove");
        let l = Limits::default();
        connect("claude", Some(&agent), &e, ove, "freesound", &l).unwrap();
        assert!(disconnect("claude", Some(&agent), &e, "freesound", &l).unwrap());
        assert!(!disconnect("claude", Some(&agent), &e, "freesound", &l).unwrap());
        connect("codex", Some(&agent), &e, ove, "freesound", &l).unwrap();
        let calls = std::fs::read_to_string(&log).unwrap();
        let lines: Vec<&str> = calls.lines().collect();
        assert_eq!(
            lines,
            [
                "mcp remove --scope user ove-int-freesound",
                "mcp add --scope user ove-int-freesound -- /x/ove integrations serve freesound",
                "mcp remove --scope user ove-int-freesound",
                "mcp remove --scope user ove-int-freesound",
                "mcp remove ove-int-freesound",
                "mcp add ove-int-freesound -- /x/ove integrations serve freesound",
            ]
        );
        assert!(connect("claude", None, &e, ove, "freesound", &l).unwrap_err().contains("not installed"));
        assert!(!disconnect("claude", None, &e, "freesound", &l).unwrap());
    }
}
