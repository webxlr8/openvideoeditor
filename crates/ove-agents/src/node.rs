//! Finding Node.js (`node`, `npx`) where people actually have it. Claude's and Codex's chats start through an npm
//! connector run with `npx`, and an app opened from the Finder, the Dock or the Start menu gets a bare search path
//! (`/usr/bin:/bin:/usr/sbin:/sbin` on macOS) without the folders a version manager adds in the person's shell.
//!
//! - [`login_shell_dirs`]: the search path of the person's login shell, read once (macOS and Linux). This is where
//!   nvm, fnm, volta, asdf, mise and Homebrew put themselves, so it finds whatever the person's terminal finds.
//! - [`node_dirs`]: the folders the usual version managers install into, for when the shell cannot be asked.
//!
//! Every folder is resolved through its links: fnm's per-shell folders (`fnm_multishells/<id>/bin`) are links that
//! disappear with the shell that made them, while the folder they point at stays.

use std::ffi::OsString;
use std::path::{Path, PathBuf};
use std::sync::OnceLock;

/// How long the login shell may take to print its search path (it reads the person's startup files).
#[cfg(unix)]
const SHELL_LIMIT: std::time::Duration = std::time::Duration::from_secs(5);
/// What the shell prints around its environment, so nothing a startup file prints is taken for it.
const START: &str = "__OVE_LOGIN_PATH_START__";
const END: &str = "__OVE_LOGIN_PATH_END__";

/// The folders of the login shell's search path, resolved through links, those that exist only. Asked once per run
/// (at most 5 s) and then remembered; empty on Windows, or when the shell fails or takes too long. Never
/// call it on the UI thread the first time: the app asks it from a background thread at start.
pub fn login_shell_dirs() -> &'static [PathBuf] {
    static DIRS: OnceLock<Vec<PathBuf>> = OnceLock::new();
    DIRS.get_or_init(|| {
        let found = ask_login_shell().map(|out| existing(path_from_shell_output(&out))).unwrap_or_default();
        tracing::debug!(folders = found.len(), "read the login shell's search path");
        found
    })
}

#[cfg(unix)]
fn ask_login_shell() -> Option<String> {
    let shell = std::env::var_os("SHELL")
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| OsString::from(if cfg!(target_os = "macos") { "/bin/zsh" } else { "/bin/sh" }));
    // `-i` too: version managers are usually set up in the interactive startup file (`.zshrc`, `.bashrc`). `env`
    // prints the exported search path with `:` in every shell, fish included.
    let script = format!("echo {START}; /usr/bin/env; echo {END}");
    let mut cmd = std::process::Command::new(&shell);
    cmd.args(["-i", "-l", "-c", &script]);
    crate::run::output_within(cmd, SHELL_LIMIT)
}

#[cfg(not(unix))]
fn ask_login_shell() -> Option<String> {
    None
}

/// The `PATH` the shell printed between the markers. `env` prints it with `:`, whatever this computer's own separator.
pub(crate) fn path_from_shell_output(out: &str) -> Vec<PathBuf> {
    let Some(start) = out.find(START) else { return Vec::new() };
    let rest = &out[start + START.len()..];
    let body = rest.find(END).map_or(rest, |end| &rest[..end]);
    body.lines()
        .find_map(|l| l.strip_prefix("PATH="))
        .map(|p| p.trim_end_matches('\r').split(':').filter(|d| !d.is_empty()).map(PathBuf::from).collect())
        .unwrap_or_default()
}

/// `dirs` resolved through their links, without those that do not exist, each once, in order.
fn existing(dirs: impl IntoIterator<Item = PathBuf>) -> Vec<PathBuf> {
    let mut out: Vec<PathBuf> = Vec::new();
    for d in dirs {
        if let Ok(real) = std::fs::canonicalize(&d)
            && real.is_dir()
            && !out.contains(&real)
        {
            out.push(real);
        }
    }
    out
}

/// A version folder's name as numbers ("v20.11.1" → [20, 11, 1]); names that are not versions sort last.
fn version_key(name: &str) -> Vec<u64> {
    name.trim_start_matches(['v', 'V']).split('.').map_while(|p| p.parse().ok()).collect()
}

/// `<base>/<version>/<inner>` for every version folder under `base`, newest version first.
fn versions(base: &Path, inner: &[&str]) -> Vec<PathBuf> {
    let Ok(read) = std::fs::read_dir(base) else { return Vec::new() };
    let mut found: Vec<(Vec<u64>, PathBuf)> = read
        .filter_map(Result::ok)
        .map(|e| (version_key(&e.file_name().to_string_lossy()), inner.iter().fold(e.path(), |p, s| p.join(s))))
        .collect();
    found.sort_by(|a, b| b.0.cmp(&a.0));
    found.into_iter().map(|(_, p)| p).collect()
}

/// The folders where the usual Node.js installs and version managers keep `node` and `npx`, those that exist,
/// resolved through their links. `var` reads an environment variable; `windows` picks the Windows layout (a
/// parameter so both layouts are tested everywhere).
pub(crate) fn node_dirs(home: Option<&Path>, var: &dyn Fn(&str) -> Option<OsString>, windows: bool) -> Vec<PathBuf> {
    let var_path = |k: &str| var(k).filter(|v| !v.is_empty()).map(PathBuf::from);
    let under_home = |rel: &str| home.map(|h| crate::under_home(h, rel));
    let mut dirs: Vec<PathBuf> = Vec::new();
    if windows {
        let fnm_inner: &[&str] = &["installation"];
        if let Some(d) = var_path("ProgramFiles") {
            dirs.push(d.join("nodejs"));
            dirs.push(d.join("Volta"));
        }
        // nvm for Windows: the link to the version in use.
        dirs.extend(var_path("NVM_SYMLINK"));
        if let Some(d) = var_path("VOLTA_HOME") {
            dirs.push(d.join("bin"));
        }
        if let Some(d) = var_path("LOCALAPPDATA") {
            dirs.push(d.join("Volta").join("bin"));
            dirs.extend(versions(&d.join("fnm").join("node-versions"), fnm_inner));
        }
        if let Some(d) = var_path("FNM_DIR") {
            dirs.extend(versions(&d.join("node-versions"), fnm_inner));
        }
        if let Some(d) = var_path("APPDATA") {
            dirs.extend(versions(&d.join("fnm").join("node-versions"), fnm_inner));
        }
    } else {
        let bin: &[&str] = &["bin"];
        let fnm_inner: &[&str] = &["installation", "bin"];
        // nvm: every installed version, the newest first (nvm's `default` alias is a file, not a folder).
        let nvm = var_path("NVM_DIR").or_else(|| under_home(".nvm"));
        if let Some(d) = nvm {
            dirs.extend(versions(&d.join("versions").join("node"), bin));
        }
        // fnm: its own folder when set, else the XDG data folder, macOS's Application Support, or the old ~/.fnm.
        let mut fnm_bases: Vec<PathBuf> = var_path("FNM_DIR").into_iter().collect();
        fnm_bases.extend(var_path("XDG_DATA_HOME").map(|d| d.join("fnm")));
        fnm_bases.extend(under_home(".local/share/fnm"));
        fnm_bases.extend(under_home("Library/Application Support/fnm"));
        fnm_bases.extend(under_home(".fnm"));
        for base in fnm_bases {
            dirs.extend(versions(&base.join("node-versions"), fnm_inner));
        }
        // volta, asdf and mise run node through shims that pick the version for the folder.
        dirs.extend(var_path("VOLTA_HOME").or_else(|| under_home(".volta")).map(|d| d.join("bin")));
        dirs.extend(var_path("ASDF_DATA_DIR").or_else(|| under_home(".asdf")).map(|d| d.join("shims")));
        dirs.extend(var_path("MISE_DATA_DIR").or_else(|| under_home(".local/share/mise")).map(|d| d.join("shims")));
    }
    existing(dirs)
}

#[cfg(test)]
mod tests {
    use std::collections::HashMap;

    use super::*;

    fn mkdirs(root: &Path, rels: &[&str]) {
        for r in rels {
            std::fs::create_dir_all(crate::under_home(root, r)).unwrap();
        }
    }

    fn real(root: &Path, rel: &str) -> PathBuf {
        std::fs::canonicalize(crate::under_home(root, rel)).unwrap()
    }

    #[test]
    fn the_shells_path_is_read_between_the_markers_only() {
        let out = format!(
            "Welcome to your shell!\nPATH=/not/this\n{START}\nHOME=/home/a\nPATH=/a/bin:/b/bin\nSHELL=/bin/zsh\n{END}\nbye\n"
        );
        assert_eq!(path_from_shell_output(&out), vec![PathBuf::from("/a/bin"), PathBuf::from("/b/bin")]);
        assert!(path_from_shell_output("PATH=/a/bin\n").is_empty(), "no markers, nothing trusted");
        assert!(path_from_shell_output(&format!("{START}\nHOME=/x\n{END}")).is_empty());
    }

    #[test]
    fn nvm_and_fnm_versions_are_found_newest_first() {
        let home = tempfile::tempdir().unwrap();
        let h = home.path();
        mkdirs(
            h,
            &[
                ".nvm/versions/node/v18.20.4/bin",
                ".nvm/versions/node/v20.9.0/bin",
                ".nvm/versions/node/v20.11.1/bin",
                ".local/share/fnm/node-versions/v22.1.0/installation/bin",
                "Library/Application Support/fnm/node-versions/v24.18.1/installation/bin",
            ],
        );
        let dirs = node_dirs(Some(h), &|_| None, false);
        assert_eq!(
            dirs,
            vec![
                real(h, ".nvm/versions/node/v20.11.1/bin"),
                real(h, ".nvm/versions/node/v20.9.0/bin"),
                real(h, ".nvm/versions/node/v18.20.4/bin"),
                real(h, ".local/share/fnm/node-versions/v22.1.0/installation/bin"),
                real(h, "Library/Application Support/fnm/node-versions/v24.18.1/installation/bin"),
            ]
        );
    }

    #[test]
    fn shims_and_folders_from_the_environment_are_used_and_missing_ones_skipped() {
        let home = tempfile::tempdir().unwrap();
        let h = home.path();
        mkdirs(h, &[".volta/bin", ".asdf/shims", "custom-mise/shims", "custom-nvm/versions/node/v21.0.0/bin"]);
        let vars: HashMap<&str, PathBuf> =
            HashMap::from([("MISE_DATA_DIR", h.join("custom-mise")), ("NVM_DIR", h.join("custom-nvm"))]);
        let dirs = node_dirs(Some(h), &|k| vars.get(k).map(|p| p.clone().into_os_string()), false);
        assert_eq!(
            dirs,
            vec![
                real(h, "custom-nvm/versions/node/v21.0.0/bin"),
                real(h, ".volta/bin"),
                real(h, ".asdf/shims"),
                real(h, "custom-mise/shims"),
            ]
        );
        assert!(node_dirs(None, &|_| None, false).is_empty());
    }

    #[test]
    fn windows_layout_program_files_nvm_volta_and_fnm() {
        let root = tempfile::tempdir().unwrap();
        let r = root.path();
        mkdirs(r, &["pf/nodejs", "nvm-link", "local/Volta/bin", "roaming/fnm/node-versions/v22.3.0/installation"]);
        let vars: HashMap<&str, PathBuf> = HashMap::from([
            ("ProgramFiles", r.join("pf")),
            ("NVM_SYMLINK", r.join("nvm-link")),
            ("LOCALAPPDATA", r.join("local")),
            ("APPDATA", r.join("roaming")),
        ]);
        let dirs = node_dirs(None, &|k| vars.get(k).map(|p| p.clone().into_os_string()), true);
        assert_eq!(
            dirs,
            vec![
                real(r, "pf/nodejs"),
                real(r, "nvm-link"),
                real(r, "local/Volta/bin"),
                real(r, "roaming/fnm/node-versions/v22.3.0/installation"),
            ]
        );
    }

    /// An app opened from the Finder has only the system folders in its search path: npx installed by a version
    /// manager is still found, and what it starts finds node beside it.
    #[cfg(unix)]
    #[test]
    fn npx_from_a_version_manager_is_found_with_a_bare_search_path() {
        use std::os::unix::fs::PermissionsExt;
        let home = tempfile::tempdir().unwrap();
        let h = home.path();
        mkdirs(h, &[".nvm/versions/node/v20.11.1/bin"]);
        let bin = real(h, ".nvm/versions/node/v20.11.1/bin");
        for name in ["node", "npx"] {
            std::fs::write(bin.join(name), "#!/bin/sh\n").unwrap();
            std::fs::set_permissions(bin.join(name), std::fs::Permissions::from_mode(0o755)).unwrap();
        }
        let env = crate::Env {
            path_dirs: ["/usr/bin", "/bin", "/usr/sbin", "/sbin"].map(PathBuf::from).to_vec(),
            home: Some(h.to_path_buf()),
            extra_dirs: node_dirs(Some(h), &|_| None, false),
        };
        let npx = crate::find_program(&["npx"], &env).expect("npx is found");
        assert_eq!(npx, bin.join("npx"));
        let path = env.child_path(&npx).unwrap();
        assert_eq!(std::env::split_paths(&path).next(), Some(bin.clone()), "node's folder comes first");
    }

    /// fnm puts a per-shell link to the version in the shell's search path; the link goes away with the shell, so the
    /// folder it points at is what is kept.
    #[cfg(unix)]
    #[test]
    fn links_are_resolved_to_the_folder_they_point_at() {
        let root = tempfile::tempdir().unwrap();
        let r = root.path();
        mkdirs(r, &["fnm/node-versions/v24.18.1/installation/bin", "state/fnm_multishells"]);
        let link = r.join("state").join("fnm_multishells").join("123_456");
        std::os::unix::fs::symlink(r.join("fnm/node-versions/v24.18.1/installation"), &link).unwrap();
        let out = format!("{START}\nPATH={}:/does/not/exist\n{END}\n", link.join("bin").display());
        let dirs = existing(path_from_shell_output(&out));
        assert_eq!(dirs, vec![real(r, "fnm/node-versions/v24.18.1/installation/bin")]);
    }
}
