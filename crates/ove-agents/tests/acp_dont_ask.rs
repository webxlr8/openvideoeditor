//! "Don't ask" is read at each integration call (add-integrations-marketplace, security review of task 5.2): turned
//! off in Settings while a chat runs, the next call asks again; while it stays on, the tool runs unasked, except
//! tools that ask every time.
#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    reason = "test code: a failure here is a failed test; clippy.toml only covers #[test] functions, not helpers"
)]

use std::path::PathBuf;
use std::sync::atomic::AtomicBool;
use std::time::Duration;

use ove_agents::acp::{Allow, Event, IntegrationAllow, Launch, McpServer, Session};

/// The stand-in agent (built by `cargo test`; built here when a filtered run did not).
fn standin() -> PathBuf {
    static BUILT: std::sync::OnceLock<PathBuf> = std::sync::OnceLock::new();
    BUILT
        .get_or_init(|| {
            let exe = std::env::current_exe().unwrap();
            let dir = exe.parent().unwrap().parent().unwrap().join("examples");
            let p = dir.join(format!("standin_acp{}", std::env::consts::EXE_SUFFIX));
            if !p.is_file() {
                let cargo = std::env::var("CARGO").unwrap_or_else(|_| "cargo".into());
                let ok = std::process::Command::new(cargo)
                    .args(["build", "-q", "-p", "ove-agents", "--example", "standin_acp"])
                    .status()
                    .unwrap()
                    .success();
                assert!(ok && p.is_file(), "could not build the stand-in agent ({})", p.display());
            }
            p
        })
        .clone()
}

const SERVER: &str = "ove-chat-test";
const INT: &str = "ove-int-demo-0a1b2c3d";
const LIMIT: Duration = Duration::from_secs(20);

/// Runs the stand-in's integration script with "Don't ask" on at the start and `still_on` as the live value; returns
/// the tools the person was asked about and the turn's text.
fn run(still_on: bool) -> (Vec<String>, String) {
    let d = tempfile::tempdir().unwrap();
    let server = McpServer {
        name: SERVER.into(),
        command: standin(),
        args: vec!["--mcp-fake".into(), d.path().join("l").display().to_string()],
    };
    let extra = McpServer { name: INT.into(), command: standin(), args: vec!["--mcp-fake".into(), "-".into()] };
    let allow = Allow {
        server: SERVER.into(),
        tools: vec!["print_timeline".into()],
        integrations: vec![IntegrationAllow {
            server: INT.into(),
            id: "demo".into(),
            name: "Demo".into(),
            tools: vec!["search".into(), "upload".into()],
            asks_always: vec!["upload".into()],
            dont_ask: true,
            reviewed: true,
            hosts: vec![],
        }],
    };
    let launch = Launch { program: standin(), args: vec!["--mode".into(), "integration".into()], ..Launch::default() };
    let mut s = Session::start(&launch, &server, &[extra], allow, LIMIT, &AtomicBool::new(false)).unwrap();
    s.set_dont_ask_check(move |id| id == "demo" && still_on);
    let mut asked = Vec::new();
    let mut text = String::new();
    s.prompt("Find rain sounds", LIMIT, &AtomicBool::new(false), &mut |e| match &e {
        Event::Ask(a) => {
            asked.push(a.tool.clone());
            a.reply.send(true).unwrap();
        }
        Event::Text(t) => text.push_str(t),
        _ => {}
    })
    .unwrap();
    (asked, text)
}

#[test]
fn dont_ask_still_on_runs_the_tool_unasked() {
    let (asked, text) = run(true);
    assert!(text.contains("ALLOWED search first") && text.contains("ALLOWED search again"), "{text}");
    assert_eq!(asked, ["upload", "upload"], "only the ask-every-time tool asks");
}

#[test]
fn dont_ask_turned_off_during_the_chat_asks_again() {
    let (asked, text) = run(false);
    assert!(text.contains("ALLOWED search first"), "{text}");
    assert_eq!(asked, ["search", "upload", "upload"], "search asks once, then is allowed for the chat");
}
