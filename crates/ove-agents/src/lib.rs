//! The AI agents a person may already have installed, and how the app works with them.
//!
//! - [`AGENTS`]: the short list. Each agent is one data entry; nothing else in the app names an agent.
//! - [`detect`]: finds an agent's program and reads its version, without touching its credentials.
//! - [`connect`]: gives an agent used from its own terminal the app's editing guide and MCP server, by running the
//!   agent's own command. Only a command checked against a real install is run; for the others the app shows what
//!   to do ([`connect_instructions`]).
//! - [`acp`] and [`launch`]: the in-app chat's side of the Agent Client Protocol, which starts an installed agent and
//!   talks with it about the open project.
//!
//! The app never shows an agent's sign-in and never reads, stores or forwards its credentials: it starts the program
//! the person installed, as that person.
#![forbid(unsafe_code)]

pub mod acp;
pub mod clients;
mod detect;
pub mod integrations;
mod run;
pub mod tree;

use std::path::{Path, PathBuf};

use serde::Serialize;

pub use detect::{Detected, Env, State, detect, detect_all, find_program};
pub use run::Limits;
pub use tree::Killer;

/// The name the app's MCP server is registered under in every agent.
pub const SERVER_NAME: &str = "openvideoeditor";

/// How an agent is told about an MCP server.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum McpSetup {
    /// The agent's own command. `add` is run with `{ove}` replaced by the path of the `ove` program; `registered`,
    /// when given, exits with 0 if the server is already there. `checked` is true only when the command was run by
    /// us against a real install of the agent: an unchecked command is shown to copy, never run.
    Command { add: &'static [&'static str], registered: Option<&'static [&'static str]>, checked: bool },
    /// No command we know: the person adds the server in the agent's settings, following `docs`.
    Manual { docs: &'static str },
}

/// How an agent is started as an Agent Client Protocol agent (JSON-RPC on stdin and stdout).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AcpStart {
    /// The agent's own program with these arguments.
    Own(&'static [&'static str]),
    /// A separate adapter program (an npm package, at a pinned version) that drives the installed agent; started
    /// with `npx`.
    Adapter { package: &'static str, version: &'static str },
}

/// One supported agent.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct AgentSpec {
    /// Stable id used in settings and on the command line.
    pub id: &'static str,
    /// The name shown to people, as the vendor allows it (Anthropic: "Claude", not "Claude Code").
    pub name: &'static str,
    pub vendor: &'static str,
    /// Program names to look for, without an extension.
    pub programs: &'static [&'static str],
    pub version_args: &'static [&'static str],
    pub acp: AcpStart,
    /// Environment variables that make the agent bill an API account instead of the person's plan with it, when
    /// set (the chat says so instead of "uses your plan").
    pub api_key_env: &'static [&'static str],
    pub mcp: McpSetup,
    /// The agent's skills folder under the home folder, when it reads skills in the `SKILL.md` layout.
    pub skills_dir: Option<&'static str>,
    /// Where to get the agent.
    pub get_it: &'static str,
}

/// The short list, in the order it is shown. Chosen for use and for a documented way to be driven by another
/// program; see openspec/changes/add-local-agents-and-onboarding/design.md (D1).
pub const AGENTS: &[AgentSpec] = &[
    AgentSpec {
        id: "claude",
        name: "Claude",
        vendor: "Anthropic",
        programs: &["claude"],
        version_args: &["--version"],
        // Checked on npm 2026-11-26 (the package Zed's adapter is published as).
        acp: AcpStart::Adapter { package: "@agentclientprotocol/claude-agent-acp", version: "0.112.0" },
        api_key_env: &["ANTHROPIC_API_KEY"],
        // Checked against Claude Code 2.1.325: `claude mcp add [options] <name> <commandOrUrl> [args...]`, default
        // scope `local` (one folder), so `--scope user` makes the server available wherever the agent is started.
        mcp: McpSetup::Command {
            add: &["mcp", "add", "--scope", "user", SERVER_NAME, "--", "{ove}", "mcp"],
            registered: Some(&["mcp", "get", SERVER_NAME]),
            checked: true,
        },
        skills_dir: Some(".claude/skills"),
        get_it: "https://claude.com/product/claude-code",
    },
    AgentSpec {
        id: "codex",
        name: "Codex",
        vendor: "OpenAI",
        programs: &["codex"],
        version_args: &["--version"],
        // Checked on npm 2026-11-26; `@zed-industries/codex-acp` is the old name (0.16).
        acp: AcpStart::Adapter { package: "@agentclientprotocol/codex-acp", version: "2.12.1" },
        api_key_env: &["OPENAI_API_KEY", "CODEX_API_KEY"],
        // Checked against codex-cli 0.101.0 (2026-11-26): `codex mcp add <NAME> -- <COMMAND>...` adds a global server
        // without asking anything; `codex mcp get <NAME>` exits 0 when it is there and 1 when it is not.
        mcp: McpSetup::Command {
            add: &["mcp", "add", SERVER_NAME, "--", "{ove}", "mcp"],
            registered: Some(&["mcp", "get", SERVER_NAME]),
            checked: true,
        },
        skills_dir: Some(".codex/skills"),
        get_it: "https://developers.openai.com/codex/cli",
    },
    AgentSpec {
        id: "opencode",
        name: "OpenCode",
        vendor: "Anomaly",
        programs: &["opencode"],
        version_args: &["--version"],
        acp: AcpStart::Own(&["acp"]),
        api_key_env: &[],
        mcp: McpSetup::Manual { docs: "https://opencode.ai/docs/mcp-servers/" },
        skills_dir: None,
        get_it: "https://opencode.ai",
    },
    AgentSpec {
        id: "hermes",
        name: "Hermes",
        vendor: "Nous Research",
        programs: &["hermes"],
        version_args: &["--version"],
        acp: AcpStart::Own(&["acp"]),
        api_key_env: &[],
        mcp: McpSetup::Manual { docs: "https://hermes-agent.nousresearch.com/docs/user-guide/features/mcp" },
        skills_dir: None,
        get_it: "https://hermes-agent.nousresearch.com",
    },
    AgentSpec {
        id: "kimi",
        name: "Kimi",
        vendor: "Moonshot AI",
        programs: &["kimi"],
        version_args: &["--version"],
        acp: AcpStart::Own(&["acp"]),
        api_key_env: &[],
        mcp: McpSetup::Manual { docs: "https://github.com/MoonshotAI/kimi-code" },
        skills_dir: None,
        get_it: "https://github.com/MoonshotAI/kimi-code",
    },
    AgentSpec {
        id: "grok",
        name: "Grok",
        vendor: "xAI",
        programs: &["grok"],
        version_args: &["--version"],
        acp: AcpStart::Own(&["agent", "stdio"]),
        api_key_env: &[],
        mcp: McpSetup::Manual { docs: "https://docs.x.ai/build/overview" },
        skills_dir: None,
        get_it: "https://docs.x.ai/build/overview",
    },
];

/// A local agent that reads skills in the `<folder>/<name>/SKILL.md` layout, as a target for exporting the app's
/// skills (add-agent-skills-and-connectors D5).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SkillTarget {
    pub id: &'static str,
    pub name: &'static str,
    /// The agent's folder under the home folder; when it is missing, the agent counts as not installed.
    pub marker: &'static str,
    /// Its skills folder under the home folder.
    pub dir: &'static str,
}

/// The agents skills can be exported to, in the order they are shown.
pub const SKILL_TARGETS: &[SkillTarget] = &[
    SkillTarget { id: "claude", name: "Claude", marker: ".claude", dir: ".claude/skills" },
    SkillTarget { id: "codex", name: "Codex", marker: ".codex", dir: ".codex/skills" },
    SkillTarget { id: "cursor", name: "Cursor", marker: ".cursor", dir: ".cursor/skills" },
];

/// `rel` (a `/`-separated path) under `home`.
pub fn under_home(home: &Path, rel: &str) -> PathBuf {
    rel.split('/').fold(home.to_path_buf(), |p, part| p.join(part))
}

/// The entry with this id.
pub fn agent(id: &str) -> Option<&'static AgentSpec> {
    AGENTS.iter().find(|a| a.id == id)
}

/// The agent's own switches for an in-app chat session, where it takes them through the protocol (design D6 layer 1).
///
/// Claude's adapter (@agentclientprotocol/claude-agent-acp 0.112.0, `NewSessionMeta.claudeCode.options`, passed to
/// the Claude Agent SDK): no built-in tools but tool search (no shell, files, web or subagents; the app's MCP tools
/// stay reachable), no settings files (so the person's hooks, permission rules and other settings do not apply to
/// this session), only the MCP servers the session is given (not the person's own or their claude.ai connectors),
/// and no mode that skips asking.
pub fn session_meta(spec: &AgentSpec) -> Option<serde_json::Value> {
    match spec.id {
        "claude" => Some(serde_json::json!({"claudeCode": {"options": {
            "tools": ["ToolSearch"],
            "settingSources": [],
            "strictMcpConfig": true,
            "allowDangerouslySkipPermissions": false,
        }}})),
        _ => None,
    }
}

/// How to start an agent in a terminal with the app's MCP server for that session only (the agent's own
/// configuration is not changed).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TerminalStart {
    pub args: Vec<String>,
    /// A file to write first, and its contents (Claude's MCP configuration).
    pub file: Option<(PathBuf, String)>,
}

/// [`TerminalStart`] for `spec`: Claude's `--mcp-config <file>` (`config_file` holds the server as JSON), Codex's
/// `-c mcp_servers…` overrides as TOML literal strings. No argument holds a double quote: Windows Terminal re-parses
/// its command line and drops them. `None` for agents without such a switch we have checked.
pub fn terminal_start(spec: &AgentSpec, ove: &Path, library: &Path, config_file: &Path) -> Option<TerminalStart> {
    let args = ["--library".to_string(), library.display().to_string(), "mcp".to_string()];
    match spec.id {
        // Checked against Claude Code 2.1.332: `--mcp-config <configs...>` takes JSON files.
        "claude" => {
            let config = serde_json::json!({"mcpServers": {SERVER_NAME: {"command": ove, "args": args}}});
            Some(TerminalStart {
                args: vec!["--mcp-config".into(), config_file.display().to_string()],
                file: Some((config_file.to_path_buf(), config.to_string())),
            })
        }
        // Checked against codex-cli 0.101.0: `-c key=value` overrides a configuration value (TOML) for one run; a
        // multi-line literal string ('''…''') takes any path, apostrophes and backslashes included.
        "codex" => {
            let lit = |s: &str| format!("'''{s}'''");
            let list = args.iter().map(|a| lit(a)).collect::<Vec<_>>().join(",");
            Some(TerminalStart {
                args: vec![
                    "-c".into(),
                    format!("mcp_servers.{SERVER_NAME}.command={}", lit(&ove.display().to_string())),
                    "-c".into(),
                    format!("mcp_servers.{SERVER_NAME}.args=[{list}]"),
                ],
                file: None,
            })
        }
        _ => None,
    }
}

/// The first of `spec`'s API key variables that is set (non-empty) in `vars`.
pub fn api_key_in_env(spec: &AgentSpec, vars: impl Fn(&str) -> Option<String>) -> Option<&'static str> {
    spec.api_key_env.iter().copied().find(|k| vars(k).is_some_and(|v| !v.trim().is_empty()))
}

/// How to start `spec` as an Agent Client Protocol agent: its own program (found by [`detect`]) with its arguments,
/// or `npx` running its adapter at the pinned version. `None` when the program (or `npx`) is not there.
pub fn launch(spec: &AgentSpec, program: Option<&Path>, env: &Env) -> Option<acp::Launch> {
    match spec.acp {
        AcpStart::Own(args) => Some(acp::Launch {
            program: program?.to_path_buf(),
            args: args.iter().map(|a| a.to_string()).collect(),
            env: Vec::new(),
            session_meta: session_meta(spec),
        }),
        AcpStart::Adapter { package, version } => {
            // The adapter drives the installed agent, so the agent itself must be there too.
            program?;
            Some(acp::Launch {
                program: find_program(&["npx"], env)?,
                args: vec!["-y".into(), format!("{package}@{version}")],
                env: Vec::new(),
                session_meta: session_meta(spec),
            })
        }
    }
}

/// Downloads the npm connector `spec`'s chat starts through (`npx`), so the first chat does not wait for it: hundreds
/// of MB the first time, more than the start's time limit on a slow connection. `Ok(false)` when the agent speaks the
/// protocol itself and needs none. A half-written earlier download is removed and fetched again, once.
pub fn prepare_adapter(spec: &AgentSpec, env: &Env) -> Result<bool, acp::AcpError> {
    let AcpStart::Adapter { package, version } = spec.acp else {
        return Ok(false);
    };
    let npx = find_program(&["npx"], env).ok_or_else(|| {
        acp::AcpError::Start(format!(
            "{} needs Node.js (npx) on this computer to chat from the app: install Node.js, then try again",
            spec.name
        ))
    })?;
    let fetch = || -> Result<(), String> {
        let mut cmd = std::process::Command::new(&npx);
        cmd.args(["-y", "--package", &format!("{package}@{version}"), "--", "node", "-e", ""])
            .stdin(std::process::Stdio::null())
            .stdout(std::process::Stdio::null())
            .stderr(std::process::Stdio::piped());
        if let Some(path) = env.child_path(&npx) {
            cmd.env("PATH", path);
        }
        #[cfg(windows)]
        {
            use std::os::windows::process::CommandExt;
            // CREATE_NO_WINDOW: npx must not flash a console over the app.
            cmd.creation_flags(0x0800_0000);
        }
        let out = cmd.output().map_err(|e| format!("npx could not be started: {e}"))?;
        if out.status.success() { Ok(()) } else { Err(String::from_utf8_lossy(&out.stderr).into_owned()) }
    };
    let Err(stderr) = fetch() else { return Ok(true) };
    if let Some(acp::StartProblem::BrokenNpxCache(dir)) = acp::start_problem(&stderr)
        && dir.is_dir()
        && !dir.join("package.json").exists()
    {
        std::fs::remove_dir_all(&dir).map_err(|e| {
            acp::AcpError::Start(format!(
                "the incomplete connector download {} could not be removed: {e}",
                dir.display()
            ))
        })?;
        return fetch().map(|()| true).map_err(|stderr| acp::AcpError::Exited { stderr });
    }
    Err(acp::AcpError::Exited { stderr })
}

/// What Connect did.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum ConnectStatus {
    /// The agent's command ran and registered the server.
    Connected,
    /// The server was already registered; nothing was changed.
    AlreadyConnected,
    /// Nothing was run: the person follows the instructions.
    Manual,
    /// The agent's command failed; `detail` holds what it printed.
    Failed,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ConnectOutcome {
    pub status: ConnectStatus,
    /// What was run, or what to do by hand.
    pub instructions: String,
    /// What the agent printed (trimmed), or why nothing was run.
    pub detail: String,
}

/// One argument as a person would type it in a terminal.
fn shown(arg: &str) -> String {
    if !arg.is_empty() && arg.chars().all(|c| c.is_ascii_alphanumeric() || "-_./:=@\\".contains(c)) {
        arg.to_string()
    } else {
        format!("\"{}\"", arg.replace('"', "\\\""))
    }
}

fn filled(args: &[&str], ove: &Path) -> Vec<String> {
    args.iter().map(|a| if *a == "{ove}" { ove.display().to_string() } else { (*a).to_string() }).collect()
}

/// What a person does to give `spec` the app's MCP server: the agent's command when there is one, else a sentence.
pub fn connect_instructions(spec: &AgentSpec, ove: &Path) -> String {
    match spec.mcp {
        McpSetup::Command { add, .. } => {
            let program = spec.programs.first().copied().unwrap_or(spec.id);
            std::iter::once(program.to_string())
                .chain(filled(add, ove))
                .map(|a| shown(&a))
                .collect::<Vec<_>>()
                .join(" ")
        }
        McpSetup::Manual { docs } => format!(
            "In {}, add an MCP server named {SERVER_NAME} that runs: {} mcp   ({docs})",
            spec.name,
            shown(&ove.display().to_string())
        ),
    }
}

/// The folder `spec` reads skills from, under `home`.
pub fn skills_dir(spec: &AgentSpec, home: &Path) -> Option<PathBuf> {
    spec.skills_dir.map(|d| d.split('/').fold(home.to_path_buf(), |p, part| p.join(part)))
}

/// Writes the app's editing guide into `dir` (an agent's skills folder) by asking `ove skills install`. The app uses
/// this; the command line writes the guide itself.
pub fn install_guide(ove: &Path, dir: &Path, limits: &Limits) -> Result<(), String> {
    let args = ["skills".to_string(), "install".to_string(), "--dir".to_string(), dir.display().to_string()];
    match run::run_limited(ove, &args, limits.connect) {
        Some(r) if r.success => Ok(()),
        Some(r) => Err(r.text()),
        None => Err(format!("{} could not be started, or did not answer in time", ove.display())),
    }
}

/// Gives the installed agent at `program` the app's MCP server (`ove mcp`, with `ove` at this path).
///
/// Runs the agent's own command, and only when it is a checked one; otherwise returns what to do by hand. Asking
/// twice changes nothing the second time. The app's editing guide is installed by the caller (`ove skills install`).
pub fn connect(spec: &AgentSpec, program: &Path, ove: &Path, limits: &Limits) -> ConnectOutcome {
    let instructions = connect_instructions(spec, ove);
    let McpSetup::Command { add, registered, checked: true } = spec.mcp else {
        let why = match spec.mcp {
            McpSetup::Command { .. } => {
                "this command has not been checked against a real install yet, so it is not run for you"
            }
            McpSetup::Manual { .. } => "this agent is set up in its own settings",
        };
        return ConnectOutcome { status: ConnectStatus::Manual, instructions, detail: why.into() };
    };
    if let Some(args) = registered {
        let asked = run::run_limited(program, &filled(args, ove), limits.connect);
        if asked.as_ref().is_some_and(|r| r.success) {
            return ConnectOutcome {
                status: ConnectStatus::AlreadyConnected,
                instructions,
                detail: asked.map(|r| r.text()).unwrap_or_default(),
            };
        }
    }
    match run::run_limited(program, &filled(add, ove), limits.connect) {
        Some(r) if r.success => {
            tracing::info!(agent = spec.id, "MCP server registered with the agent");
            ConnectOutcome { status: ConnectStatus::Connected, instructions, detail: r.text() }
        }
        Some(r) if r.text().to_lowercase().contains("already exists") => {
            ConnectOutcome { status: ConnectStatus::AlreadyConnected, instructions, detail: r.text() }
        }
        Some(r) => {
            tracing::warn!(agent = spec.id, "the agent refused the MCP server");
            ConnectOutcome { status: ConnectStatus::Failed, instructions, detail: r.text() }
        }
        None => ConnectOutcome {
            status: ConnectStatus::Failed,
            instructions,
            detail: format!("{} did not answer in time, or could not be started", spec.name),
        },
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn preparing_a_connector_needs_npx_and_skips_agents_without_one() {
        let nowhere = Env { path_dirs: vec![], home: None, extra_dirs: vec![] };
        // OpenCode speaks the protocol itself: nothing to prepare, npx or not.
        assert_eq!(super::prepare_adapter(super::agent("opencode").unwrap(), &nowhere), Ok(false));
        let err = super::prepare_adapter(super::agent("claude").unwrap(), &nowhere).unwrap_err().to_string();
        assert!(err.contains("needs Node.js (npx)"), "{err}");
    }

    use super::*;

    #[test]
    fn the_short_list_is_six_agents_with_distinct_ids_and_programs() {
        let ids: Vec<&str> = AGENTS.iter().map(|a| a.id).collect();
        assert_eq!(ids, ["claude", "codex", "opencode", "hermes", "kimi", "grok"]);
        let mut programs: Vec<&str> = AGENTS.iter().flat_map(|a| a.programs.iter().copied()).collect();
        programs.sort_unstable();
        programs.dedup();
        assert_eq!(programs.len(), 6);
    }

    #[test]
    fn claude_is_never_called_claude_code() {
        let claude = agent("claude").unwrap();
        assert_eq!(claude.name, "Claude");
        assert!(AGENTS.iter().all(|a| !a.name.contains("Claude Code")));
    }

    #[test]
    fn only_a_checked_command_is_ever_run() {
        for a in AGENTS {
            if let McpSetup::Command { checked, .. } = a.mcp {
                // Run against a real install: Claude (2.1.325) and Codex (0.101.0).
                assert_eq!(
                    checked,
                    a.id == "claude" || a.id == "codex",
                    "{}: mark a command checked only after running it for real",
                    a.id
                );
            }
        }
    }

    #[test]
    fn terminal_start_gives_the_session_the_server_without_changing_the_agent() {
        let (ove, lib, file) =
            (Path::new("/opt/OVE/ove"), Path::new("/home/me/Videos/O'Brien's"), Path::new("/tmp/ove/claude.json"));
        let c = terminal_start(agent("claude").unwrap(), ove, lib, file).unwrap();
        assert_eq!(c.args, vec!["--mcp-config".to_string(), "/tmp/ove/claude.json".into()]);
        let (path, json) = c.file.unwrap();
        assert_eq!(path, file);
        let v: serde_json::Value = serde_json::from_str(&json).unwrap();
        assert_eq!(v["mcpServers"]["openvideoeditor"]["command"], "/opt/OVE/ove");
        assert_eq!(v["mcpServers"]["openvideoeditor"]["args"][1], "/home/me/Videos/O'Brien's");
        let x = terminal_start(agent("codex").unwrap(), ove, lib, file).unwrap();
        assert_eq!(x.args[1], "mcp_servers.openvideoeditor.command='''/opt/OVE/ove'''");
        assert_eq!(
            x.args[3],
            "mcp_servers.openvideoeditor.args=['''--library''','''/home/me/Videos/O'Brien's''','''mcp''']"
        );
        assert!(x.file.is_none());
        for t in [&c.args, &x.args] {
            assert!(t.iter().all(|a| !a.contains('"')), "no double quotes (Windows Terminal drops them): {t:?}");
        }
        assert!(terminal_start(agent("grok").unwrap(), ove, lib, file).is_none());
    }

    #[test]
    fn instructions_show_the_command_or_a_sentence() {
        let ove = Path::new("/Applications/Open Video Editor.app/Contents/MacOS/ove");
        assert_eq!(
            connect_instructions(agent("claude").unwrap(), ove),
            "claude mcp add --scope user openvideoeditor -- \"/Applications/Open Video Editor.app/Contents/MacOS/ove\" mcp"
        );
        assert_eq!(
            connect_instructions(agent("codex").unwrap(), Path::new("/usr/bin/ove")),
            "codex mcp add openvideoeditor -- /usr/bin/ove mcp"
        );
        let grok = connect_instructions(agent("grok").unwrap(), Path::new("/usr/bin/ove"));
        assert!(grok.starts_with("In Grok, add an MCP server named openvideoeditor that runs: /usr/bin/ove mcp"));
    }

    #[test]
    fn skills_folders() {
        let home = Path::new("/home/a");
        assert_eq!(skills_dir(agent("claude").unwrap(), home), Some(home.join(".claude").join("skills")));
        assert_eq!(skills_dir(agent("grok").unwrap(), home), None);
    }
}
