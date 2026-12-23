//! The npm connector (adapter) Claude's and Codex's chats start through (`npx -y <package>@<version>`): whether npm
//! already has it, and downloading it as a step of its own, with progress, before the agent starts. The download is
//! hundreds of MB the first time; inside the agent's start it counted against the start's time limit and showed
//! nothing.
//!
//! npx installs a package into `<npm cache>/_npx/<hash>/node_modules`, where `<hash>` is the first 16 hex digits of
//! the SHA-512 of the package spec (npm 7 to 11, libnpmexec). Packages are unpacked there as they arrive, so the
//! folder's growth against the measured size of the pinned version is the download's progress.

use std::io::Read;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::OnceLock;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

use sha2::{Digest, Sha512};

use crate::acp::{self, AcpError};
use crate::{AcpStart, AgentSpec, Env, find_program};

/// How far a download is: bytes unpacked so far, and about how many there will be when the size of the pinned version
/// is known.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Progress {
    pub done_bytes: u64,
    pub total_bytes: Option<u64>,
}

/// The longest a download may take; Stop ends it sooner.
const DOWNLOAD_LIMIT: Duration = Duration::from_secs(30 * 60);
/// How often the folder is measured.
const MEASURE_EVERY: Duration = Duration::from_millis(800);

/// The unpacked size of a pinned connector on this platform, measured with a fresh npm cache (`du` of apparent sizes
/// of `_npx/<hash>`), or from the registry's `unpackedSize` of the platform's own package for the other platforms.
/// Unknown for any other version: the chat then shows the megabytes so far without a total.
pub fn expected_bytes(package: &str, version: &str) -> Option<u64> {
    let (os, arch) = (std::env::consts::OS, std::env::consts::ARCH);
    match (package, version) {
        // 2026-12-22. Everything but the platform's Claude program (@anthropic-ai/claude-agent-sdk-<platform>@0.3.331):
        // 55,657,541 bytes; that program's size per platform from the registry (darwin-arm64 measured).
        ("@agentclientprotocol/claude-agent-acp", "0.112.0") => {
            let program: u64 = match (os, arch) {
                ("macos", "aarch64") => 381_464_760,
                ("macos", _) => 396_717_728,
                ("linux", "aarch64") => 397_534_989,
                ("linux", _) => 398_623_581,
                ("windows", "aarch64") => 386_964_200,
                ("windows", _) => 405_799_136,
                _ => return None,
            };
            Some(55_657_541 + program)
        }
        ("@agentclientprotocol/codex-acp", "2.12.1") => codex_bytes(os, arch),
        _ => None,
    }
}

/// 2026-12-22. Everything but the platform's Codex program (@openai/codex@0.172.0-<platform>): 14,760,061 bytes; that
/// program's size per platform from the registry (darwin-arm64 measured, and equal to the registry's).
fn codex_bytes(os: &str, arch: &str) -> Option<u64> {
    let program: u64 = match (os, arch) {
        ("macos", "aarch64") => 400_544_462,
        ("macos", _) => 427_390_886,
        ("linux", "aarch64") => 446_234_372,
        ("linux", _) => 449_349_826,
        ("windows", "aarch64") => 472_344_703,
        ("windows", _) => 548_562_559,
        _ => return None,
    };
    Some(14_760_061 + program)
}

/// The folder npx installs `package@version` into, under npm's cache folder `cache`.
pub fn npx_dir(cache: &Path, package: &str, version: &str) -> PathBuf {
    let digest = Sha512::digest(format!("{package}@{version}").as_bytes());
    let hex: String = digest.iter().take(8).map(|b| format!("{b:02x}")).collect();
    cache.join("_npx").join(hex)
}

/// Whether `dir` (from [`npx_dir`]) holds a finished install of `package` at `version`.
pub fn installed_in(dir: &Path, package: &str, version: &str) -> bool {
    if !dir.join("package.json").is_file() {
        return false;
    }
    let manifest = package.split('/').fold(dir.join("node_modules"), |p, part| p.join(part)).join("package.json");
    std::fs::read_to_string(manifest)
        .ok()
        .and_then(|t| serde_json::from_str::<serde_json::Value>(&t).ok())
        .is_some_and(|v| v["version"].as_str() == Some(version))
}

/// npm's cache folder: `npm_config_cache` when set, else what `npm config get cache` says (it reads `.npmrc`), else
/// npm's default. Asked once per run.
fn npm_cache(npx: &Path) -> Option<PathBuf> {
    static CACHE: OnceLock<Option<PathBuf>> = OnceLock::new();
    CACHE
        .get_or_init(|| {
            for k in ["npm_config_cache", "NPM_CONFIG_CACHE"] {
                if let Some(v) = std::env::var_os(k).filter(|v| !v.is_empty()) {
                    return Some(PathBuf::from(v));
                }
            }
            let npm_name = if cfg!(windows) { "npm.cmd" } else { "npm" };
            let npm = npx.parent().map(|d| d.join(npm_name)).filter(|p| p.is_file());
            if let Some(said) = npm.and_then(|npm| ask_npm_cache(&npm)) {
                let said = said.trim();
                if !said.is_empty() && Path::new(said).is_absolute() {
                    return Some(PathBuf::from(said));
                }
            }
            if cfg!(windows) {
                std::env::var_os("LOCALAPPDATA").map(|d| PathBuf::from(d).join("npm-cache"))
            } else {
                std::env::var_os("HOME").map(|h| PathBuf::from(h).join(".npm"))
            }
        })
        .clone()
}

/// What `npm config get cache` prints, asked in a folder of its own (see [`own_dir`]).
fn ask_npm_cache(npm: &Path) -> Option<String> {
    let dir = own_dir("ove-npx-").ok()?;
    let mut cmd = Command::new(npm);
    cmd.args(["config", "get", "cache"]).current_dir(dir.path());
    if let Some(path) = Env::from_process().child_path(npm) {
        cmd.env("PATH", path);
    }
    crate::run::output_within(cmd, Duration::from_secs(15))
}

/// A folder of its own (only this user can open it) to run npm and npx in: they read the `.npmrc` and `node_modules`
/// of the folder they start in, or of the nearest one above it with a `package.json` or `node_modules`. The empty
/// `package.json` ends that search here.
pub(crate) fn own_dir(prefix: &str) -> std::io::Result<tempfile::TempDir> {
    let dir = tempfile::Builder::new().prefix(prefix).tempdir()?;
    std::fs::write(dir.path().join("package.json"), "{}")?;
    Ok(dir)
}

/// The sentence for an agent whose connector needs Node.js, which is not on this computer.
pub fn needs_node(spec: &AgentSpec) -> String {
    format!(
        "{} needs Node.js (npx) on this computer to chat from the app: install Node.js from https://nodejs.org, then \
         try again",
        spec.name
    )
}

/// Whether `spec` needs a connector that is not downloaded yet. `None` when it needs none, or when npx is not there
/// (starting would fail anyway, with [`needs_node`]).
pub fn needs_download(spec: &AgentSpec, env: &Env) -> Option<bool> {
    let AcpStart::Adapter { package, version } = spec.acp else { return None };
    let npx = find_program(&["npx"], env)?;
    let cache = npm_cache(&npx)?;
    Some(!installed_in(&npx_dir(&cache, package, version), package, version))
}

/// Total size of the files under `dir` (links not followed).
fn dir_bytes(dir: &Path) -> u64 {
    let mut total = 0;
    let mut stack = vec![dir.to_path_buf()];
    while let Some(d) = stack.pop() {
        let Ok(read) = std::fs::read_dir(&d) else { continue };
        for e in read.filter_map(Result::ok) {
            match e.file_type() {
                Ok(t) if t.is_dir() => stack.push(e.path()),
                Ok(t) if t.is_file() => total += e.metadata().map(|m| m.len()).unwrap_or(0),
                _ => {}
            }
        }
    }
    total
}

/// Runs `npx` until it ends, measuring `dir` as it goes. `Ok(())` when it succeeded, else what it printed.
fn run_npx(
    npx: &Path,
    args: &[String],
    env: &Env,
    dir: Option<&Path>,
    total: Option<u64>,
    cancel: &AtomicBool,
    progress: &mut dyn FnMut(Progress),
) -> Result<Result<(), String>, AcpError> {
    let cwd = own_dir("ove-npx-").map_err(|e| AcpError::Start(format!("download folder: {e}")))?;
    let mut cmd = Command::new(npx);
    cmd.args(args).current_dir(cwd.path()).stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::piped());
    if let Some(path) = env.child_path(npx) {
        cmd.env("PATH", path);
    }
    crate::tree::prepare(&mut cmd);
    let mut child = cmd.spawn().map_err(|e| AcpError::Start(format!("npx could not be started: {e}")))?;
    let killer = crate::tree::adopt(&child);
    let stderr = child.stderr.take().map(|mut s| {
        std::thread::spawn(move || {
            let mut buf = Vec::new();
            let _ = s.by_ref().take(64 * 1024).read_to_end(&mut buf);
            // The rest is read and dropped, so npx never blocks on a full pipe.
            let _ = std::io::copy(&mut s, &mut std::io::sink());
            String::from_utf8_lossy(&buf).into_owned()
        })
    });
    let started = Instant::now();
    let mut measured: Option<Instant> = None;
    let status = loop {
        if cancel.load(Ordering::SeqCst) {
            killer.kill();
            let _ = child.kill();
            let _ = child.wait();
            return Err(AcpError::Cancelled);
        }
        if started.elapsed() > DOWNLOAD_LIMIT {
            killer.kill();
            let _ = child.kill();
            let _ = child.wait();
            return Err(AcpError::Timeout(DOWNLOAD_LIMIT.as_secs()));
        }
        match child.try_wait() {
            Ok(Some(status)) => break status,
            Ok(None) => {}
            Err(e) => return Err(AcpError::Start(format!("npx: {e}"))),
        }
        if measured.is_none_or(|m| m.elapsed() >= MEASURE_EVERY) {
            measured = Some(Instant::now());
            let done = dir.map(dir_bytes).unwrap_or(0);
            // Never "done" before npx says so: the estimate may be a little short.
            let done = total.map_or(done, |t| done.min(t.saturating_sub(1)));
            progress(Progress { done_bytes: done, total_bytes: total });
        }
        std::thread::sleep(Duration::from_millis(100));
    };
    let text = stderr.and_then(|h| h.join().ok()).unwrap_or_default();
    Ok(if status.success() { Ok(()) } else { Err(text) })
}

/// Downloads the connector `spec`'s chat starts through when npm does not have it yet, reporting progress about once
/// a second. `Ok(false)` when the agent speaks the protocol itself and needs none; `Ok(true)` when the connector is
/// there now. Setting `cancel` ends the download ([`AcpError::Cancelled`]). A half-written earlier download is
/// removed and fetched again, once.
pub fn download(
    spec: &AgentSpec,
    env: &Env,
    cancel: &AtomicBool,
    progress: &mut dyn FnMut(Progress),
) -> Result<bool, AcpError> {
    let AcpStart::Adapter { package, version } = spec.acp else {
        return Ok(false);
    };
    let npx = find_program(&["npx"], env).ok_or_else(|| AcpError::Start(needs_node(spec)))?;
    let dir = npm_cache(&npx).map(|c| npx_dir(&c, package, version));
    if dir.as_deref().is_some_and(|d| installed_in(d, package, version)) {
        return Ok(true);
    }
    let total = expected_bytes(package, version);
    let args: Vec<String> =
        ["-y", "--package", &format!("{package}@{version}"), "--", "node", "-e", ""].map(str::to_string).to_vec();
    let Err(stderr) = run_npx(&npx, &args, env, dir.as_deref(), total, cancel, progress)? else {
        progress(Progress { done_bytes: total.unwrap_or(0), total_bytes: total });
        return Ok(true);
    };
    if let Some(acp::StartProblem::BrokenNpxCache(broken)) = acp::start_problem(&stderr)
        && broken.is_dir()
        && !broken.join("package.json").exists()
    {
        std::fs::remove_dir_all(&broken).map_err(|e| {
            AcpError::Start(format!("the incomplete connector download {} could not be removed: {e}", broken.display()))
        })?;
        return match run_npx(&npx, &args, env, dir.as_deref(), total, cancel, progress)? {
            Ok(()) => Ok(true),
            Err(stderr) => Err(AcpError::Exited { stderr }),
        };
    }
    Err(AcpError::Exited { stderr })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_npx_folder_is_npms_hash_of_the_spec() {
        // Checked against npm 11.19.1: `npx -y @agentclientprotocol/claude-agent-acp@0.112.0` installed into
        // `_npx/aa8b5576561eba6a`.
        let dir = npx_dir(Path::new("/c"), "@agentclientprotocol/claude-agent-acp", "0.112.0");
        assert_eq!(dir, Path::new("/c").join("_npx").join("aa8b5576561eba6a"));
    }

    #[test]
    fn only_a_finished_install_of_the_pinned_version_counts() {
        let cache = tempfile::tempdir().unwrap();
        let (pkg, ver) = ("@scope/thing", "1.2.3");
        let dir = npx_dir(cache.path(), pkg, ver);
        assert!(!installed_in(&dir, pkg, ver), "nothing there");
        let manifest_dir = dir.join("node_modules").join("@scope").join("thing");
        std::fs::create_dir_all(&manifest_dir).unwrap();
        std::fs::write(manifest_dir.join("package.json"), r#"{"name": "@scope/thing", "version": "1.2.3"}"#).unwrap();
        assert!(!installed_in(&dir, pkg, ver), "npx writes its own package.json last: still unpacking");
        std::fs::write(dir.join("package.json"), "{}").unwrap();
        assert!(installed_in(&dir, pkg, ver));
        assert!(!installed_in(&dir, pkg, "1.2.4"), "another version");
    }

    #[test]
    fn the_pinned_connectors_have_a_size_and_others_do_not() {
        for spec in crate::AGENTS {
            if let AcpStart::Adapter { package, version } = spec.acp {
                let bytes = expected_bytes(package, version);
                if let Some(b) = bytes {
                    assert!((50_000_000..2_000_000_000).contains(&b), "{}: {b}", spec.id);
                }
                if spec.id == "claude" && cfg!(any(target_os = "macos", target_os = "linux", windows)) {
                    assert!(bytes.is_some(), "the size of Claude's pinned connector is known");
                }
            }
        }
        assert_eq!(expected_bytes("@agentclientprotocol/claude-agent-acp", "0.999.0"), None);
    }

    #[test]
    fn a_folder_is_measured_without_following_links() {
        let d = tempfile::tempdir().unwrap();
        std::fs::create_dir_all(d.path().join("a").join("b")).unwrap();
        std::fs::write(d.path().join("a").join("one"), vec![0u8; 1000]).unwrap();
        std::fs::write(d.path().join("a").join("b").join("two"), vec![0u8; 24]).unwrap();
        #[cfg(unix)]
        std::os::unix::fs::symlink(d.path().join("a"), d.path().join("loop")).unwrap();
        assert_eq!(dir_bytes(d.path()), 1024);
    }

    #[test]
    fn without_npx_the_download_says_to_install_node() {
        let nowhere = Env::default();
        let never = AtomicBool::new(false);
        let err = download(crate::agent("codex").unwrap(), &nowhere, &never, &mut |_| {}).unwrap_err().to_string();
        assert!(err.contains("https://nodejs.org"), "{err}");
        assert!(!download(crate::agent("opencode").unwrap(), &nowhere, &never, &mut |_| {}).unwrap());
        assert_eq!(needs_download(crate::agent("claude").unwrap(), &nowhere), None);
    }

    /// npx looks at the folder it starts in (`node_modules/.bin`, `.npmrc`) and above: it gets its own, not the app's.
    #[cfg(unix)]
    #[test]
    fn npx_runs_in_a_folder_of_its_own() {
        use std::os::unix::fs::PermissionsExt;
        let bin = tempfile::tempdir().unwrap();
        let npx = bin.path().join("npx");
        std::fs::write(&npx, "#!/bin/sh\n{ pwd; /bin/ls -A; } >&2\nexit 1\n").unwrap();
        std::fs::set_permissions(&npx, std::fs::Permissions::from_mode(0o755)).unwrap();
        let never = AtomicBool::new(false);
        let said = run_npx(&npx, &[], &Env::default(), None, None, &never, &mut |_| {}).unwrap().unwrap_err();
        let lines: Vec<&str> = said.lines().collect();
        assert!(lines[0].contains("ove-npx-"), "{said}");
        assert_eq!(lines[1..], ["package.json"], "only the file that ends npm's search");
    }

    /// Stop during a download ends npx and everything it started, at once.
    #[cfg(unix)]
    #[test]
    fn stop_ends_a_download() {
        use std::os::unix::fs::PermissionsExt;
        let bin = tempfile::tempdir().unwrap();
        let npx = bin.path().join("npx");
        std::fs::write(&npx, "#!/bin/sh\n/bin/sleep 60\n").unwrap();
        std::fs::set_permissions(&npx, std::fs::Permissions::from_mode(0o755)).unwrap();
        let env = Env { path_dirs: vec![bin.path().to_path_buf()], home: None, extra_dirs: vec![] };
        let cancel = std::sync::Arc::new(AtomicBool::new(false));
        let c = cancel.clone();
        std::thread::spawn(move || {
            std::thread::sleep(Duration::from_millis(400));
            c.store(true, Ordering::SeqCst);
        });
        let t = Instant::now();
        let mut calls = 0;
        let r = run_npx(&npx, &[], &env, None, Some(100), &cancel, &mut |_| calls += 1);
        assert!(matches!(r, Err(AcpError::Cancelled)), "{r:?}");
        assert!(t.elapsed() < Duration::from_secs(10));
        assert!(calls >= 1, "progress is reported while it runs");
    }
}
