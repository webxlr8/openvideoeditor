//! `ove integrations` (add-integrations-marketplace tasks 3.1 and 4.3) against a registry served on this computer:
//! list, show, install with the shown hash, on/off, secret, serve (the server gets its secret and folder, and ends
//! with the agent that started it), and remove. Needs Node.js for the tool server; skipped without it.
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic, reason = "test code")]

use std::collections::HashMap;
use std::io::{BufRead, BufReader, Write};
use std::net::TcpListener;
use std::path::{Path, PathBuf};
use std::process::{Command, Output, Stdio};
use std::sync::Arc;

use base64::Engine as _;
use serde_json::{Value, json};
use sha2::{Digest, Sha256, Sha512};

fn hex(b: &[u8]) -> String {
    Sha256::digest(b).iter().map(|x| format!("{x:02x}")).collect()
}

/// A gzipped tar of (name, data), all regular files.
fn tgz(files: &[(&str, &[u8])]) -> Vec<u8> {
    let mut tar = Vec::new();
    for (name, data) in files {
        let mut h = [0u8; 512];
        h[..name.len()].copy_from_slice(name.as_bytes());
        h[100..108].copy_from_slice(b"0000644\0");
        h[124..136].copy_from_slice(format!("{:011o}\0", data.len()).as_bytes());
        h[148..156].copy_from_slice(b"        ");
        h[156] = b'0';
        h[257..263].copy_from_slice(b"ustar\0");
        let sum: u32 = h.iter().map(|b| *b as u32).sum();
        h[148..156].copy_from_slice(format!("{sum:06o}\0 ").as_bytes());
        tar.extend_from_slice(&h);
        tar.extend_from_slice(data);
        tar.extend(std::iter::repeat_n(0u8, (512 - data.len() % 512) % 512));
    }
    tar.extend([0u8; 1024]);
    let mut gz = flate2::write::GzEncoder::new(Vec::new(), flate2::Compression::fast());
    gz.write_all(&tar).unwrap();
    gz.finish().unwrap()
}

/// The tool server: writes its environment and pid into its output folder, then waits for input (MCP) until EOF.
const SERVER: &str = r#"
const fs = require("fs"), path = require("path");
const out = process.env.OVE_INTEGRATION_OUT;
fs.writeFileSync(path.join(out, "env.json"), JSON.stringify(process.env));
fs.writeFileSync(path.join(out, "pid.txt"), String(process.pid));
process.stdin.resume();
process.stdin.on("end", () => process.exit(0));
"#;

const SKILL: &str =
    "---\nname: Demo skill\ndescription: A skill from the demo integration for the command line test.\n---\n\nBody.\n";

struct Fixture {
    _d: tempfile::TempDir,
    config: PathBuf,
    lib: PathBuf,
    registry: String,
    sha: String,
}

fn fixture() -> Fixture {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let base = format!("http://127.0.0.1:{}", listener.local_addr().unwrap().port());
    let pkg = tgz(&[
        ("package/package.json", br#"{"name":"demo","version":"1.0.0"}"#),
        ("package/dist/server.js", SERVER.as_bytes()),
    ]);
    let integrity = format!("sha512-{}", base64::engine::general_purpose::STANDARD.encode(Sha512::digest(&pkg)));
    let m = json!({
        "id": "demo", "name": "Demo", "version": "1.0.0", "description": "The command line test's integration.",
        "publisher": {"name": "Tests"}, "licence": "MIT", "homepage": "https://example.com",
        "skills": ["skills/demo/SKILL.md"],
        "server": {"node": {"package": "demo", "version": "1.0.0", "tarball": format!("{base}/files/demo-1.0.0.tgz"),
                   "integrity": integrity, "bin": "dist/server.js"}, "tools": ["search"]},
        "permissions": {"network": [], "files": "own"},
        "secrets": [{"env": "DEMO_KEY", "label": "Demo key", "url": "https://example.com/key"}],
    });
    let mbytes = serde_json::to_vec_pretty(&m).unwrap();
    let sha = hex(&mbytes);
    let index = json!({"format": 1, "revoked": [], "integrations": [{
        "manifest": m, "manifestPath": "integrations/demo/integration.json", "manifestSha256": sha,
        "skills": [{"path": "integrations/demo/skills/demo/SKILL.md", "sha256": hex(SKILL.as_bytes())}], "reviewed": true}]});
    let mut files = HashMap::new();
    files.insert("/files/demo-1.0.0.tgz".to_string(), pkg);
    files.insert("/integrations/demo/integration.json".to_string(), mbytes);
    files.insert("/integrations/demo/skills/demo/SKILL.md".to_string(), SKILL.as_bytes().to_vec());
    files.insert("/index/v1.json".to_string(), serde_json::to_vec(&index).unwrap());
    serve_on(listener, files);
    let d = tempfile::tempdir().unwrap();
    let (config, lib) = (d.path().join("config"), d.path().join("lib"));
    std::fs::create_dir_all(&lib).unwrap();
    Fixture { _d: d, config, lib, registry: format!("{base}/index/v1.json"), sha }
}

/// Serves `files` (path → bytes) on `listener` until the test ends.
fn serve_on(listener: TcpListener, files: HashMap<String, Vec<u8>>) {
    let files = Arc::new(files);
    std::thread::spawn(move || {
        for s in listener.incoming().flatten() {
            let files = files.clone();
            std::thread::spawn(move || {
                let mut r = BufReader::new(s.try_clone().unwrap());
                let mut line = String::new();
                r.read_line(&mut line).unwrap();
                let path = line.split_whitespace().nth(1).unwrap_or("/").to_string();
                loop {
                    let mut h = String::new();
                    if r.read_line(&mut h).unwrap_or(0) <= 2 {
                        break;
                    }
                }
                let mut s = s;
                let b = files.get(&path).cloned().unwrap_or_default();
                let code = if files.contains_key(&path) { "200 OK" } else { "404 Not Found" };
                let _ = write!(s, "HTTP/1.1 {code}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n", b.len());
                let _ = s.write_all(&b);
            });
        }
    });
}

fn ove(f: &Fixture, args: &[&str]) -> Command {
    let mut c = Command::new(env!("CARGO_BIN_EXE_ove"));
    c.args(args)
        .env("OVE_CONFIG_DIR", &f.config)
        .env("OVE_LIBRARY", &f.lib)
        .env("OVE_INTEGRATIONS_REGISTRY", &f.registry)
        .env_remove("OVE_SKILLS_CATALOG");
    c
}

fn run(f: &Fixture, args: &[&str]) -> Output {
    ove(f, args).output().unwrap()
}

fn text(o: &Output) -> String {
    format!("{}{}", String::from_utf8_lossy(&o.stdout), String::from_utf8_lossy(&o.stderr))
}

fn node_present() -> bool {
    Command::new("node").arg("--version").output().is_ok_and(|o| o.status.success())
}

#[test]
fn list_show_install_with_the_shown_hash_turn_off_and_remove() {
    if !node_present() {
        eprintln!("skipped: Node.js is not installed");
        return;
    }
    let f = fixture();
    let o = run(&f, &["integrations", "list"]);
    assert!(o.status.success(), "{}", text(&o));
    assert!(text(&o).contains("demo") && text(&o).contains("skills + tools"), "{}", text(&o));
    let o = run(&f, &["integrations", "install", "demo"]);
    assert!(o.status.success(), "{}", text(&o));
    let t = text(&o);
    assert!(t.contains("network: none · files: own") && t.contains(&format!("--yes --sha256 {}", f.sha)), "{t}");
    assert!(!f.config.join("integrations/demo").exists(), "nothing is installed without --yes");
    let o = run(&f, &["integrations", "install", "demo", "--yes", "--sha256", &"0".repeat(64)]);
    assert!(!o.status.success());
    let o = run(&f, &["integrations", "install", "demo", "--yes", "--sha256", &f.sha]);
    assert!(o.status.success(), "{}", text(&o));
    assert!(text(&o).contains("tool server ready"), "{}", text(&o));
    assert!(f.lib.join(".skills/demo/SKILL.md").is_file());
    let o = run(&f, &["integrations", "off", "demo"]);
    assert!(text(&o).contains("demo is off"));
    let o = run(&f, &["integrations", "serve", "demo"]);
    assert!(!o.status.success() && text(&o).contains("turned off"), "{}", text(&o));
    run(&f, &["integrations", "on", "demo"]);
    let o = run(&f, &["integrations", "remove", "demo"]);
    assert!(o.status.success(), "{}", text(&o));
    assert!(!f.config.join("integrations/demo").exists());
    assert!(!f.lib.join(".skills/demo").exists());
}

#[cfg(unix)]
#[test]
fn serve_passes_the_secret_and_folder_and_ends_the_server_with_its_agent() {
    if !node_present() {
        eprintln!("skipped: Node.js is not installed");
        return;
    }
    let f = fixture();
    let o = run(&f, &["integrations", "install", "demo", "--yes", "--sha256", &f.sha]);
    assert!(o.status.success(), "{}", text(&o));
    let o = run(&f, &["integrations", "serve", "demo"]);
    assert!(text(&o).contains("needs its Demo key"), "{}", text(&o));
    // The secret goes to the keychain only in the app; here a stand-in keychain is not available, so the test stores
    // it through the command, as a builder would.
    let mut c = ove(&f, &["integrations", "secret", "demo", "DEMO_KEY"]).stdin(Stdio::piped()).spawn().unwrap();
    c.stdin.take().unwrap().write_all(b"test-secret-4321\n").unwrap();
    assert!(c.wait().unwrap().success());
    // An "agent": a shell that starts serve and is then killed; the server must end with it.
    let ove_bin = env!("CARGO_BIN_EXE_ove");
    let mut agent = Command::new("/bin/sh")
        .arg("-c")
        .arg(format!("sleep 600 | '{ove_bin}' integrations serve demo"))
        .env("OVE_CONFIG_DIR", &f.config)
        .env("OVE_LIBRARY", &f.lib)
        .spawn()
        .unwrap();
    let out = f.config.join("integrations/demo/out");
    let pid_file = out.join("pid.txt");
    for _ in 0..100 {
        if pid_file.exists() {
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(100));
    }
    let env: Value = serde_json::from_slice(&std::fs::read(out.join("env.json")).unwrap()).unwrap();
    assert_eq!(env["DEMO_KEY"], "test-secret-4321");
    assert_eq!(Path::new(env["OVE_INTEGRATION_OUT"].as_str().unwrap()), out.as_path());
    assert!(env.get("OVE_INTEGRATIONS_REGISTRY").is_none() && env.get("CARGO_PKG_NAME").is_none(), "{env}");
    let server_pid: i32 = std::fs::read_to_string(&pid_file).unwrap().trim().parse().unwrap();
    // Kill the whole "agent" (the shell and its pipeline), as a crash would.
    unsafe_kill(agent.id() as i32);
    let _ = agent.wait();
    let mut gone = false;
    for _ in 0..50 {
        std::thread::sleep(std::time::Duration::from_millis(100));
        if !alive(server_pid) {
            gone = true;
            break;
        }
    }
    let _ = Command::new("pkill").args(["-f", "sleep 600"]).status();
    assert!(gone, "the tool server outlived its agent");
    run(&f, &["integrations", "remove", "demo"]);
}

#[cfg(unix)]
fn unsafe_kill(pid: i32) {
    let _ = Command::new("kill").args(["-9", &pid.to_string()]).status();
}

#[cfg(unix)]
fn alive(pid: i32) -> bool {
    Command::new("kill").args(["-0", &pid.to_string()]).stderr(Stdio::null()).status().is_ok_and(|s| s.success())
}
