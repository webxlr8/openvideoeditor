//! Whether the person is signed in to an agent, asked of the agent's own program (it reads its own credentials; the
//! app reads none). Lets the chat show "sign in first" before the first message instead of after a failed turn.

use std::path::Path;
use std::time::Duration;

use crate::AgentSpec;

/// How long the agent's status command may take (Claude's starts its runtime first).
const LIMIT: Duration = Duration::from_secs(15);

/// The agent's own status command, for the agents that have one we checked.
fn status_args(spec: &AgentSpec) -> Option<&'static [&'static str]> {
    match spec.id {
        // Claude Code 2.1: `claude auth status` prints JSON with `loggedIn` (and exits 1 when signed out).
        "claude" => Some(&["auth", "status"]),
        // codex-cli 0.1xx: `codex login status` prints "Logged in using …" and exits 0, or "Not logged in", exit 1.
        "codex" => Some(&["login", "status"]),
        _ => None,
    }
}

/// What the status command's answer means: `Some(true)` signed in, `Some(false)` signed out, `None` unknown.
pub(crate) fn read_answer(id: &str, success: bool, stdout: &str, stderr: &str) -> Option<bool> {
    match id {
        "claude" => {
            let json = &stdout[stdout.find('{')?..];
            let v: serde_json::Value = serde_json::from_str(json).ok()?;
            v["loggedIn"].as_bool()
        }
        "codex" => {
            let text = format!("{stdout}\n{stderr}").to_ascii_lowercase();
            if text.contains("not logged in") {
                Some(false)
            } else if success && text.contains("logged in") {
                Some(true)
            } else {
                None
            }
        }
        _ => None,
    }
}

/// Whether the person is signed in to `spec` (installed at `program`): `None` when the agent has no status command we
/// know, or it did not answer clearly in time.
pub fn signed_in(spec: &AgentSpec, program: &Path) -> Option<bool> {
    signed_in_with(spec, program, crate::profile::chosen().as_deref())
}

/// [`signed_in`] as Claude would answer with its settings folder at `profile` (see [`crate::profile`]).
pub fn signed_in_with(spec: &AgentSpec, program: &Path, profile: Option<&Path>) -> Option<bool> {
    let args: Vec<String> = status_args(spec)?.iter().map(|a| (*a).to_string()).collect();
    let ran = crate::run::run_in_profile(program, &args, LIMIT, profile)?;
    read_answer(spec.id, ran.success, &ran.stdout, &ran.stderr)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn claudes_json_answer_is_read() {
        let out = "{\n  \"loggedIn\": false,\n  \"authMethod\": \"none\"\n}\n";
        assert_eq!(read_answer("claude", false, out, ""), Some(false));
        let out = "{\"loggedIn\": true, \"authMethod\": \"claude.ai\"}";
        assert_eq!(read_answer("claude", true, out, ""), Some(true));
        assert_eq!(read_answer("claude", false, "", "error: unknown command 'auth'"), None);
    }

    #[test]
    fn codexs_text_answer_is_read() {
        assert_eq!(read_answer("codex", true, "Logged in using ChatGPT\n", ""), Some(true));
        assert_eq!(read_answer("codex", false, "", "Not logged in\n"), Some(false));
        assert_eq!(read_answer("codex", false, "", "error: unrecognized subcommand"), None);
    }

    #[test]
    fn agents_without_a_status_command_are_unknown() {
        let grok = crate::agent("grok").unwrap();
        assert_eq!(signed_in(grok, Path::new("/nowhere/grok")), None);
    }

    /// The command is run as given, and its answer read.
    #[cfg(unix)]
    #[test]
    fn the_agents_own_command_is_asked() {
        use std::os::unix::fs::PermissionsExt;
        let d = tempfile::tempdir().unwrap();
        let claude = d.path().join("claude");
        std::fs::write(
            &claude,
            "#!/bin/sh\n[ \"$1 $2\" = \"auth status\" ] && echo '{\"loggedIn\": false}' && exit 1\n",
        )
        .unwrap();
        std::fs::set_permissions(&claude, std::fs::Permissions::from_mode(0o755)).unwrap();
        assert_eq!(signed_in(crate::agent("claude").unwrap(), &claude), Some(false));
    }
}
