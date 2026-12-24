//! Claude's sign-in when another app keeps it. Claude Code reads its sign-in from its settings folder
//! (`CLAUDE_CONFIG_DIR`, else `~/.claude`). Orca gives its terminals a settings folder of their own, so a person who
//! uses Claude there is signed in only there, and an app opened from the Finder finds a Claude that is signed out.
//!
//! The app never picks such a folder by itself: it offers the ones it finds signed in, and uses the one the person
//! chose, by telling Claude's own program where to look. It reads nothing in the folder.

use std::path::{Path, PathBuf};
use std::sync::{PoisonError, RwLock};

/// The variable Claude reads its settings folder from.
pub(crate) const VARIABLE: &str = "CLAUDE_CONFIG_DIR";

static CHOSEN: RwLock<Option<PathBuf>> = RwLock::new(None);

/// A settings folder of Claude's that another app keeps.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Profile {
    pub dir: PathBuf,
    /// The app that keeps it, as people know it.
    pub app: &'static str,
}

/// The settings folders of Claude's that apps we know keep for the person whose home folder is `home`.
pub fn found(home: &Path) -> Vec<Profile> {
    let data = if cfg!(target_os = "macos") {
        home.join("Library").join("Application Support")
    } else if cfg!(windows) {
        home.join("AppData").join("Roaming")
    } else {
        home.join(".config")
    };
    let Ok(read) = std::fs::read_dir(data.join("orca").join("claude-profiles")) else { return Vec::new() };
    let mut dirs: Vec<PathBuf> = read.filter_map(Result::ok).map(|e| e.path().join("home")).collect();
    dirs.retain(|d| d.is_dir());
    dirs.sort();
    dirs.into_iter().map(|dir| Profile { dir, app: "Orca" }).collect()
}

/// Uses `dir` for every Claude the app starts from now on, or Claude's own folder again (`None`). Only a folder
/// [`found`] lists is taken; `false` when it is not one (another app removed it): Claude's own folder is used then.
pub fn choose(dir: Option<&Path>, home: Option<&Path>) -> bool {
    let known = dir.filter(|d| home.is_some_and(|h| found(h).iter().any(|p| p.dir == *d)));
    *CHOSEN.write().unwrap_or_else(PoisonError::into_inner) = known.map(Path::to_path_buf);
    known.is_some() == dir.is_some()
}

/// The folder the person chose, if any.
pub fn chosen() -> Option<PathBuf> {
    CHOSEN.read().unwrap_or_else(PoisonError::into_inner).clone()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_a_folder_that_was_found_is_used() {
        let home = tempfile::tempdir().unwrap();
        assert!(found(home.path()).is_empty());
        let data = if cfg!(target_os = "macos") {
            "Library/Application Support"
        } else if cfg!(windows) {
            "AppData/Roaming"
        } else {
            ".config"
        };
        let profile = home.path().join(data).join("orca").join("claude-profiles").join("one").join("home");
        std::fs::create_dir_all(&profile).unwrap();
        // A profile without a settings folder is not one.
        std::fs::create_dir_all(home.path().join(data).join("orca").join("claude-profiles").join("two")).unwrap();
        let dirs: Vec<PathBuf> = found(home.path()).into_iter().map(|p| p.dir).collect();
        assert_eq!(dirs.len(), 1);
        assert!(!choose(Some(home.path()), Some(home.path())), "any other folder is refused");
        assert_eq!(chosen(), None);
        assert!(choose(Some(&dirs[0]), Some(home.path())));
        assert_eq!(chosen().as_deref(), Some(dirs[0].as_path()));
        assert!(choose(None, Some(home.path())));
        assert_eq!(chosen(), None);
    }
}
