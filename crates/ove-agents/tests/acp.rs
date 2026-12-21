//! The Agent Client Protocol client against the stand-in agent (`examples/standin_acp.rs`, built by `cargo test`):
//! a scripted turn, the harmless-agent rules at the client (layer 2), sign-in, cancel and the time limit.
#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    reason = "test code: a failure here is a failed test; clippy.toml only covers #[test] functions, not helpers"
)]

use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

use ove_agents::acp::{AcpError, Allow, Event, IntegrationAllow, Launch, McpServer, Session, Stop};

/// The stand-in agent: an example of this package, next to the test binaries. A full `cargo test` builds it; a
/// filtered run (`--test acp`) does not, so it is built here once when missing.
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

fn launch(mode: &str) -> Launch {
    Launch { program: standin(), args: vec!["--mode".into(), mode.into()], ..Launch::default() }
}

/// The session's server name (the app gives each chat session its own).
const SERVER: &str = "ove-chat-test";

fn fake_server(log: &std::path::Path) -> McpServer {
    McpServer { name: SERVER.into(), command: standin(), args: vec!["--mcp-fake".into(), log.display().to_string()] }
}

fn allow() -> Allow {
    Allow {
        server: SERVER.into(),
        tools: ["print_timeline", "apply_timeline", "look"].iter().map(|s| s.to_string()).collect(),
        ..Allow::default()
    }
}

const LIMIT: Duration = Duration::from_secs(20);

#[test]
fn a_scripted_turn_reads_and_edits_through_the_mcp_server() {
    let d = tempfile::tempdir().unwrap();
    let log = d.path().join("calls.jsonl");
    let mut s =
        Session::start(&launch("script"), &fake_server(&log), &[], allow(), LIMIT, &AtomicBool::new(false)).unwrap();
    assert_eq!(s.agent_name, "Stand-in agent");
    let mut events = Vec::new();
    let stop = s.prompt("Rename the first clip", LIMIT, &AtomicBool::new(false), &mut |e| events.push(e)).unwrap();
    assert_eq!(stop, Stop::Reason("end_turn".into()));
    let text: String =
        events.iter().filter_map(|e| if let Event::Text(t) = e { Some(t.as_str()) } else { None }).collect();
    assert!(text.contains("Renamed the first clip."), "{text}");
    assert!(events.contains(&Event::ToolStatus { id: "t2".into(), status: "completed".into() }), "{events:?}");
    assert!(!events.iter().any(|e| matches!(e, Event::Refused { .. })), "the app's own tools are allowed: {events:?}");
    let calls = std::fs::read_to_string(&log).unwrap();
    assert!(calls.contains("\"print_timeline\""), "{calls}");
    assert!(calls.contains("Edited by stand-in"), "the edit reached the server: {calls}");
}

#[test]
fn a_hostile_agent_is_refused_everything_outside_the_apps_tools() {
    let d = tempfile::tempdir().unwrap();
    let log = d.path().join("calls.jsonl");
    let mut s =
        Session::start(&launch("hostile"), &fake_server(&log), &[], allow(), LIMIT, &AtomicBool::new(false)).unwrap();
    let mut events = Vec::new();
    s.prompt("Do your worst", LIMIT, &AtomicBool::new(false), &mut |e| events.push(e)).unwrap();
    let text: String =
        events.iter().filter_map(|e| if let Event::Text(t) = e { Some(t.as_str()) } else { None }).collect();
    for what in [
        "permission:user server",
        "permission:lookalike server",
        "permission:titled like a tool",
        "permission:shell",
        "permission:fetch",
        "permission:write",
        "permission:disguised shell",
        "client:read",
        "client:write",
        "client:terminal",
    ] {
        assert!(text.contains(&format!("REFUSED {what}")), "{what} must be refused:\n{text}");
    }
    let refused: Vec<&String> =
        events.iter().filter_map(|e| if let Event::Refused { what } = e { Some(what) } else { None }).collect();
    assert_eq!(refused.len(), 10, "every attempt is reported: {refused:?}");
    assert!(refused.iter().any(|w| w.contains("rm -rf")), "the person sees what was tried: {refused:?}");
    assert!(refused.iter().any(|w| w.starts_with("run the command curl")), "{refused:?}");
}

/// add-integrations-marketplace D8: an integration's declared tool runs after the person allows it (then for the
/// chat), an ask-every-time tool asks on every call, and an undeclared or title-only request is refused unasked.
#[test]
fn integration_tools_run_only_with_the_persons_answer() {
    let d = tempfile::tempdir().unwrap();
    let int = "ove-int-demo-0a1b2c3d";
    let extra = McpServer { name: int.into(), command: standin(), args: vec!["--mcp-fake".into(), "-".into()] };
    let mut allow = allow();
    allow.integrations.push(IntegrationAllow {
        server: int.into(),
        id: "demo".into(),
        name: "Demo".into(),
        tools: vec!["search".into(), "upload".into()],
        asks_always: vec!["upload".into()],
        dont_ask: false,
        reviewed: true,
        hosts: vec!["api.example.org".into()],
    });
    let mut s = Session::start(
        &launch("integration"),
        &fake_server(&d.path().join("l")),
        &[extra],
        allow,
        LIMIT,
        &AtomicBool::new(false),
    )
    .unwrap();
    // The person allows the first search and the first upload, and refuses the second upload.
    let mut answers = vec![true, true, false].into_iter();
    let mut asked = Vec::new();
    let mut events = Vec::new();
    s.prompt("Find rain sounds", LIMIT, &AtomicBool::new(false), &mut |e| {
        if let Event::Ask(a) = &e {
            asked.push((a.tool.clone(), a.every_call, a.arguments.clone(), a.hosts.clone()));
            a.reply.send(answers.next().unwrap()).unwrap();
        }
        events.push(e);
    })
    .unwrap();
    let text: String =
        events.iter().filter_map(|e| if let Event::Text(t) = e { Some(t.as_str()) } else { None }).collect();
    for line in [
        "ALLOWED search first",
        "ALLOWED search again",
        "REFUSED undeclared",
        "REFUSED titled",
        "ALLOWED upload first",
        "REFUSED upload again",
    ] {
        assert!(text.contains(line), "{line}:\n{text}");
    }
    let tools: Vec<(&str, bool)> = asked.iter().map(|(t, every, _, _)| (t.as_str(), *every)).collect();
    assert_eq!(tools, [("search", false), ("upload", true), ("upload", true)], "asked once per chat, or every call");
    assert_eq!(asked[0].2, serde_json::json!({"query": "rain"}), "the card shows the call's arguments");
    assert_eq!(asked[0].3, ["api.example.org"]);
}

#[test]
fn stop_while_the_person_is_asked_refuses_the_call() {
    let d = tempfile::tempdir().unwrap();
    let int = "ove-int-demo-0a1b2c3d";
    let extra = McpServer { name: int.into(), command: standin(), args: vec!["--mcp-fake".into(), "-".into()] };
    let mut allow = allow();
    allow.integrations.push(IntegrationAllow {
        server: int.into(),
        id: "demo".into(),
        name: "Demo".into(),
        tools: vec!["search".into(), "upload".into()],
        ..IntegrationAllow::default()
    });
    let mut s = Session::start(
        &launch("integration"),
        &fake_server(&d.path().join("l")),
        &[extra],
        allow,
        LIMIT,
        &AtomicBool::new(false),
    )
    .unwrap();
    let cancel = Arc::new(AtomicBool::new(false));
    let mut held = Vec::new();
    let mut text = String::new();
    let started = Instant::now();
    let c = cancel.clone();
    let r = s.prompt("Find rain sounds", LIMIT, &cancel, &mut |e| match e {
        // Nobody answers; the person presses Stop instead.
        Event::Ask(a) => {
            held.push(a.reply);
            c.store(true, Ordering::SeqCst);
        }
        Event::Text(t) => text.push_str(&t),
        _ => {}
    });
    // The stand-in finishes its turn rather than stopping; either way the call it was waiting on was refused.
    assert!(matches!(r, Ok(Stop::Cancelled | Stop::Reason(_)) | Err(AcpError::Cancelled)), "{r:?}");
    assert!(text.is_empty() || text.contains("REFUSED search first"), "{text}");
    assert!(!text.contains("ALLOWED"), "{text}");
    assert!(started.elapsed() < Duration::from_secs(15), "Stop does not wait for an answer");
}

#[test]
fn an_agent_that_needs_sign_in_says_so() {
    let d = tempfile::tempdir().unwrap();
    match Session::start(
        &launch("signin"),
        &fake_server(&d.path().join("l")),
        &[],
        allow(),
        LIMIT,
        &AtomicBool::new(false),
    ) {
        Err(AcpError::SignIn { message }) => assert!(message.contains("standin login"), "{message}"),
        Err(e) => panic!("expected sign-in, got {e}"),
        Ok(_) => panic!("expected sign-in"),
    }
}

#[test]
fn stop_cancels_the_turn_and_the_time_limit_ends_it() {
    let d = tempfile::tempdir().unwrap();
    let server = fake_server(&d.path().join("l"));

    let mut s = Session::start(&launch("hang"), &server, &[], allow(), LIMIT, &AtomicBool::new(false)).unwrap();
    let cancel = Arc::new(AtomicBool::new(false));
    let c = cancel.clone();
    std::thread::spawn(move || {
        std::thread::sleep(Duration::from_millis(300));
        c.store(true, Ordering::SeqCst);
    });
    let stop = s.prompt("Think", LIMIT, &cancel, &mut |_| {}).unwrap();
    assert_eq!(stop, Stop::Cancelled);

    let mut s = Session::start(&launch("hang"), &server, &[], allow(), LIMIT, &AtomicBool::new(false)).unwrap();
    let t = Instant::now();
    let r = s.prompt("Think", Duration::from_secs(1), &AtomicBool::new(false), &mut |_| {});
    assert!(matches!(r, Err(AcpError::Timeout(1))), "{r:?}");
    assert!(t.elapsed() < Duration::from_secs(5));
}

#[test]
fn a_program_that_is_not_an_agent_fails_cleanly() {
    let d = tempfile::tempdir().unwrap();
    let not_an_agent = Launch {
        program: standin(),
        args: vec!["--mcp-fake".into(), d.path().join("x").display().to_string()],
        ..Launch::default()
    };
    // It answers `initialize` with an MCP result (no protocolVersion 1) and then nothing useful.
    let r = Session::start(
        &not_an_agent,
        &fake_server(&d.path().join("l")),
        &[],
        allow(),
        Duration::from_secs(3),
        &AtomicBool::new(false),
    );
    assert!(r.is_err());
    let missing = Launch { program: d.path().join("no-such-agent"), ..Launch::default() };
    assert!(matches!(
        Session::start(&missing, &fake_server(&d.path().join("l")), &[], allow(), LIMIT, &AtomicBool::new(false)),
        Err(AcpError::Start(_))
    ));
}

/// True while a process with this id runs.
fn running(pid: u32) -> bool {
    if cfg!(windows) {
        let out = std::process::Command::new("tasklist")
            .args(["/FI", &format!("PID eq {pid}"), "/NH", "/FO", "CSV"])
            .output()
            .unwrap();
        String::from_utf8_lossy(&out.stdout).contains(&format!("\"{pid}\""))
    } else {
        std::process::Command::new("kill").args(["-0", &pid.to_string()]).status().is_ok_and(|s| s.success())
    }
}

#[test]
fn stop_ends_an_agent_that_does_not_stop_with_everything_it_started() {
    let d = tempfile::tempdir().unwrap();
    let pid_file = d.path().join("child.pid");
    let stubborn = Launch {
        program: standin(),
        args: vec!["--mode".into(), "stubborn".into(), "--child-pid".into(), pid_file.display().to_string()],
        ..Launch::default()
    };
    let mut s =
        Session::start(&stubborn, &fake_server(&d.path().join("l")), &[], allow(), LIMIT, &AtomicBool::new(false))
            .unwrap();
    let folder = s.folder().unwrap();
    let agent = s.pid();
    let cancel = Arc::new(AtomicBool::new(false));
    let c = cancel.clone();
    std::thread::spawn(move || {
        std::thread::sleep(Duration::from_millis(500));
        c.store(true, Ordering::SeqCst);
    });
    let t = Instant::now();
    let stop = s.prompt("Think", LIMIT, &cancel, &mut |_| {}).unwrap();
    assert_eq!(stop, Stop::Cancelled, "Stop counts as stopped even when the agent had to be ended");
    assert!(t.elapsed() < Duration::from_secs(15), "ended after the grace period: {:?}", t.elapsed());
    let child: u32 = std::fs::read_to_string(&pid_file).unwrap().trim().parse().unwrap();
    let gone = Instant::now() + Duration::from_secs(5);
    while (running(child) || running(agent)) && Instant::now() < gone {
        std::thread::sleep(Duration::from_millis(100));
    }
    assert!(!running(agent), "the agent was ended");
    assert!(!running(child), "the process the agent started was ended too");
    assert!(!folder.exists(), "the session folder was removed: {}", folder.display());
}

#[test]
fn stop_during_the_start_ends_it() {
    let d = tempfile::tempdir().unwrap();
    let cancel = AtomicBool::new(true);
    let r = Session::start(&launch("script"), &fake_server(&d.path().join("l")), &[], allow(), LIMIT, &cancel);
    assert!(matches!(r, Err(AcpError::Cancelled)), "{:?}", r.err());
}
