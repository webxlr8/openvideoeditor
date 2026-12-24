//! The npm connector (adapter) Claude's and Codex's chats start through (`npx -y <package>@<version>`): whether npm
//! already has it, and downloading it as a step of its own, with progress, before the agent starts. Inside the agent's
//! start it counted against the start's time limit and showed nothing.
//!
//! Nearly all of a connector is a copy of the agent's own program (about 380 of 437 MB for Claude), as an optional
//! dependency. The person has that program: the connector is told to run theirs ([`own_program`]) and is downloaded
//! without the copy, about 15 to 55 MB unpacked. It is then kept in a folder of the app's own ([`own_cache`]), not in
//! npm's cache: that can be on an external drive (macOS may hold every access to one until a permission is decided),
//! and there the two kinds would overwrite each other.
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

/// A download into the app's own folder that adds nothing for this long is given up, with a message that says so.
const STALLED: Duration = Duration::from_secs(90);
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

/// The unpacked size of a pinned connector without its copy of the agent's program.
fn expected_bytes_light(package: &str, version: &str) -> Option<u64> {
    match (package, version) {
        ("@agentclientprotocol/claude-agent-acp", "0.112.0") => Some(55_657_541),
        ("@agentclientprotocol/codex-acp", "2.12.1") => Some(14_760_061),
        _ => None,
    }
}

/// The person's own program of `spec` and the variable that makes its connector run it. `None` when the connector has
/// no such variable, or for the `.cmd` file npm installs on Windows, which the connector cannot start.
fn own_program(spec: &AgentSpec, env: &Env) -> Option<(&'static str, String)> {
    let variable = match spec.id {
        "claude" => "CLAUDE_CODE_EXECUTABLE",
        "codex" => "CODEX_PATH",
        _ => return None,
    };
    // Set by the person (a wrapper, a certain version): theirs is kept.
    if let Some(set) = std::env::var(variable).ok().filter(|v| !v.trim().is_empty()) {
        return Some((variable, set));
    }
    let program = find_program(spec.programs, env)?;
    if cfg!(windows) && !program.extension().is_some_and(|e| e.eq_ignore_ascii_case("exe")) {
        return None;
    }
    Some((variable, program.to_str()?.to_string()))
}

/// npm's cache folder from the environment, when set there.
fn cache_variable() -> Option<PathBuf> {
    ["npm_config_cache", "NPM_CONFIG_CACHE"]
        .iter()
        .find_map(|k| std::env::var_os(k).filter(|v| !v.is_empty()))
        .map(PathBuf::from)
}

/// The app's own folder for connectors that run the person's program: a cache on the computer's own disk that can be
/// deleted at any time (they are downloaded again). With a cache folder set in the environment, a folder in that one.
fn own_cache(env: &Env) -> Option<PathBuf> {
    if let Some(set) = cache_variable() {
        return Some(set.join("dev.openvideoeditor.app"));
    }
    let home = env.home.as_deref()?;
    let caches = if cfg!(target_os = "macos") {
        home.join("Library").join("Caches")
    } else if cfg!(windows) {
        std::env::var_os("LOCALAPPDATA").map_or_else(|| home.join("AppData").join("Local"), PathBuf::from)
    } else {
        home.join(".cache")
    };
    Some(caches.join("dev.openvideoeditor.app").join("connectors"))
}

/// What the connector is told through the environment for `spec`: the person's own program and the settings folder
/// chosen for Claude.
fn connector_variables(spec: &AgentSpec, env: &Env) -> Vec<(String, String)> {
    let mut vars: Vec<(String, String)> = own_program(spec, env).map(|(k, v)| (k.to_string(), v)).into_iter().collect();
    if spec.id == "claude"
        && let Some(dir) = crate::profile::chosen().and_then(|d| d.to_str().map(str::to_string))
    {
        vars.push((crate::profile::VARIABLE.to_string(), dir));
    }
    vars
}

/// [`connector_variables`], with what `npx` needs to download it without the program into the app's folder.
pub(crate) fn variables(spec: &AgentSpec, env: &Env) -> Vec<(String, String)> {
    let mut vars = connector_variables(spec, env);
    if own_program(spec, env).is_some()
        && let Some(cache) = own_cache(env).and_then(|c| c.to_str().map(str::to_string))
    {
        vars.push(("npm_config_omit".to_string(), "optional".to_string()));
        vars.push(("npm_config_cache".to_string(), cache));
    }
    vars
}

/// A downloaded connector's start without `npx`.
pub(crate) struct Direct {
    pub node: PathBuf,
    pub script: PathBuf,
    pub vars: Vec<(String, String)>,
}

/// How to start a downloaded connector without `npx`: node, its script and its variables. `npx` would hand its
/// settings on to everything below it, so the person's own tool servers (often started with `npx` too) would lose
/// their optional dependencies and use the app's folder. `None` when it is not (completely) downloaded or there is no
/// node: `npx` then finishes the download.
pub(crate) fn direct(spec: &AgentSpec, env: &Env) -> Option<Direct> {
    let AcpStart::Adapter { package, version } = spec.acp else { return None };
    own_program(spec, env)?;
    let dir = npx_dir(&own_cache(env)?, package, version);
    // npm writes this file last.
    if !installed_in(&dir, package, version) || !dir.join("node_modules").join(".package-lock.json").is_file() {
        return None;
    }
    let root = package.split('/').fold(dir.join("node_modules"), |p, part| p.join(part));
    let manifest: serde_json::Value =
        serde_json::from_str(&std::fs::read_to_string(root.join("package.json")).ok()?).ok()?;
    let script = manifest["bin"].as_object()?.values().next()?.as_str()?;
    let script = script.split('/').filter(|p| *p != ".").fold(root, |p, part| p.join(part));
    let node = find_program(&["node"], env)?;
    script.is_file().then(|| Direct { node, script, vars: connector_variables(spec, env) })
}

/// The npm cache folder `spec`'s connector is in, and whether it is the kind without the agent's program.
fn cache_of(spec: &AgentSpec, env: &Env, npx: &Path) -> (Option<PathBuf>, bool) {
    match own_program(spec, env).and_then(|_| own_cache(env)) {
        Some(c) => (Some(c), true),
        None => (npm_cache(npx), false),
    }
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
            if let Some(set) = cache_variable() {
                return Some(set);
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
    let cache = cache_of(spec, env, &npx).0?;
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

/// Whether what is downloaded so far has stopped growing.
struct Growth {
    bytes: u64,
    since: Instant,
}

impl Growth {
    fn new() -> Growth {
        Growth { bytes: 0, since: Instant::now() }
    }

    /// Notes the size now; true when it has been the same for `limit`.
    fn stalled(&mut self, bytes: u64, limit: Duration) -> bool {
        if bytes != self.bytes {
            *self = Growth { bytes, since: Instant::now() };
        }
        self.since.elapsed() >= limit
    }
}

/// Runs `npx` until it ends, measuring `dir` as it goes. `Ok(())` when it succeeded, else what it printed.
#[cfg(all(test, unix))]
fn run_npx(
    npx: &Path,
    args: &[String],
    env: &Env,
    dir: Option<&Path>,
    total: Option<u64>,
    cancel: &AtomicBool,
    progress: &mut dyn FnMut(Progress),
) -> Result<Result<(), String>, AcpError> {
    Npx { npx, args, env, vars: &[], dir, total, grows: None }.run(cancel, progress)
}

/// One run of `npx`.
struct Npx<'a> {
    npx: &'a Path,
    args: &'a [String],
    env: &'a Env,
    /// Variables for it, on top of the app's own.
    vars: &'a [(String, String)],
    /// The folder whose size is the progress, and its expected size.
    dir: Option<&'a Path>,
    total: Option<u64>,
    /// A folder that grows as long as the download moves, and how long it may stay the same.
    grows: Option<(&'a Path, Duration)>,
}

impl Npx<'_> {
    /// Runs it until it ends, reporting progress. `Ok(())` when it succeeded, else what it printed.
    fn run(&self, cancel: &AtomicBool, progress: &mut dyn FnMut(Progress)) -> Result<Result<(), String>, AcpError> {
        let Npx { npx, args, env, vars, dir, total, grows } = *self;
        let mut growth = Growth::new();
        let cwd = own_dir("ove-npx-").map_err(|e| AcpError::Start(format!("download folder: {e}")))?;
        let mut cmd = Command::new(npx);
        cmd.args(args).current_dir(cwd.path()).stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::piped());
        if let Some(path) = env.child_path(npx) {
            cmd.env("PATH", path);
        }
        cmd.envs(vars.iter().map(|(k, v)| (k, v)));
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
                if let Some((folder, limit)) = grows
                    && growth.stalled(dir_bytes(folder), limit)
                {
                    killer.kill();
                    let _ = child.kill();
                    let _ = child.wait();
                    return Err(AcpError::Start(format!(
                        "its connector's download stopped moving for {} seconds. Check the internet connection, then try \
                     again",
                        limit.as_secs()
                    )));
                }
            }
            std::thread::sleep(Duration::from_millis(100));
        };
        let text = stderr.and_then(|h| h.join().ok()).unwrap_or_default();
        Ok(if status.success() { Ok(()) } else { Err(text) })
    }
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
    let (cache, light) = cache_of(spec, env, &npx);
    let dir = cache.as_deref().map(|c| npx_dir(c, package, version));
    if dir.as_deref().is_some_and(|d| installed_in(d, package, version)) {
        return Ok(true);
    }
    let total = if light { expected_bytes_light(package, version) } else { expected_bytes(package, version) };
    let vars = variables(spec, env);
    let args: Vec<String> =
        ["-y", "--package", &format!("{package}@{version}"), "--", "node", "-e", ""].map(str::to_string).to_vec();
    let run = Npx {
        npx: &npx,
        args: &args,
        env,
        vars: &vars,
        dir: dir.as_deref(),
        total,
        // npm's own cache may be shared and large: only the app's own folder is watched.
        grows: cache.as_deref().filter(|_| light).map(|c| (c, STALLED)),
    };
    let Err(stderr) = run.run(cancel, progress)? else {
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
        return match run.run(cancel, progress)? {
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

    #[cfg(unix)]
    fn program(dir: &Path, name: &str, script: &str) -> PathBuf {
        use std::os::unix::fs::PermissionsExt;
        let p = dir.join(name);
        std::fs::write(&p, format!("#!/bin/sh\n{script}\n")).unwrap();
        std::fs::set_permissions(&p, std::fs::Permissions::from_mode(0o755)).unwrap();
        p
    }

    /// The connector runs the Claude or Codex the person has, without downloading another copy, in the app's folder.
    #[cfg(unix)]
    #[test]
    fn a_connector_runs_the_persons_own_program() {
        let (bin, home) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
        let env = Env {
            path_dirs: vec![bin.path().to_path_buf()],
            home: Some(home.path().to_path_buf()),
            extra_dirs: vec![],
        };
        for (id, variable) in [("claude", "CLAUDE_CODE_EXECUTABLE"), ("codex", "CODEX_PATH")] {
            let spec = crate::agent(id).unwrap();
            assert!(own_program(spec, &env).is_none(), "{id} is not installed yet");
            let p = program(bin.path(), id, "exit 0");
            let vars = variables(spec, &env);
            let get = |k: &str| vars.iter().find(|(n, _)| n == k).map(|(_, v)| v.as_str());
            assert_eq!(get(variable), p.to_str());
            assert_eq!(get("npm_config_omit"), Some("optional"));
            if cache_variable().is_none() {
                assert!(Path::new(get("npm_config_cache").unwrap()).starts_with(home.path()));
            }
        }
        assert!(variables(crate::agent("opencode").unwrap(), &env).is_empty());
    }

    /// Once downloaded, the connector is started without npx, so npx's settings do not reach the agent's tool servers.
    #[cfg(unix)]
    #[test]
    fn a_downloaded_connector_starts_without_npx() {
        let (bin, home) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
        for name in ["claude", "node", "npx"] {
            program(bin.path(), name, "exit 0");
        }
        let env = Env {
            path_dirs: vec![bin.path().to_path_buf()],
            home: Some(home.path().to_path_buf()),
            extra_dirs: vec![],
        };
        if cache_variable().is_some() {
            return; // The folder would not be this test's own.
        }
        let spec = crate::agent("claude").unwrap();
        let AcpStart::Adapter { package, version } = spec.acp else { panic!("claude has a connector") };
        let claude = bin.path().join("claude");
        let start = || crate::launch(spec, Some(&claude), &env).unwrap();
        assert!(start().program.ends_with("npx"), "not downloaded yet");
        let dir = npx_dir(&own_cache(&env).unwrap(), package, version);
        let root = dir.join("node_modules").join(package);
        std::fs::create_dir_all(root.join("dist")).unwrap();
        std::fs::write(dir.join("package.json"), "{}").unwrap();
        std::fs::write(root.join("dist/index.js"), "").unwrap();
        std::fs::write(
            root.join("package.json"),
            format!(r#"{{"version": "{version}", "bin": {{"x": "dist/index.js"}}}}"#),
        )
        .unwrap();
        assert!(start().program.ends_with("npx"), "npm did not finish");
        std::fs::write(dir.join("node_modules/.package-lock.json"), "{}").unwrap();
        let l = start();
        assert!(l.program.ends_with("node"));
        assert_eq!(l.args, [root.join("dist/index.js").display().to_string()]);
        assert!(l.env.iter().any(|(k, _)| k == "CLAUDE_CODE_EXECUTABLE"));
        assert!(l.env.iter().all(|(k, _)| !k.starts_with("npm_config")), "{:?}", l.env);
    }

    #[cfg(unix)]
    #[test]
    fn a_download_that_stops_moving_is_given_up() {
        let (bin, cache) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
        let npx = program(bin.path(), "npx", "/bin/sleep 60");
        let run = Npx {
            npx: &npx,
            args: &[],
            env: &Env::default(),
            vars: &[],
            dir: None,
            total: None,
            grows: Some((cache.path(), Duration::from_millis(500))),
        };
        let t = Instant::now();
        let e = run.run(&AtomicBool::new(false), &mut |_| {}).unwrap_err().to_string();
        assert!(e.contains("stopped moving"), "{e}");
        assert!(t.elapsed() < Duration::from_secs(20));
        let mut g = Growth::new();
        std::thread::sleep(Duration::from_millis(30));
        assert!(!g.stalled(10, Duration::from_millis(20)), "it grew");
        std::thread::sleep(Duration::from_millis(30));
        assert!(g.stalled(10, Duration::from_millis(20)));
    }
}
