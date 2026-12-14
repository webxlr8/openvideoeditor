//! Settings → Agents & command line: putting the `ove` command on the search path (add-settings-and-templates 1.4,
//! add-agent-cli-and-mcp 3.4).
//!
//! - Windows: the folder of `ove.exe` (the app's own folder) is added to the user's `Path` in
//!   `HKEY_CURRENT_USER\Environment`, the same value System Properties edits, and Windows is told so that new
//!   terminals see it. Remove takes it out again. Nothing needs an administrator.
//! - macOS: a link `/usr/local/bin/ove` to the `ove` inside the app (that folder is on every terminal's search path,
//!   from `/etc/paths`). Writing there needs an administrator, so the system's password prompt asks for one. Remove
//!   takes the link away only when it points at this app's `ove`.
//! - Linux: the package installs `/usr/bin/ove`.

use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};
use specta::Type;

use crate::error::{AppError, AppResult, ErrorCode};
use crate::worker;

#[derive(Debug, Clone, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct CliStatus {
    /// The `ove` program that ships with the app.
    pub program: String,
    /// A new terminal finds `ove` (the folder is on the user's or the computer's search path).
    pub on_path: bool,
    /// The app can add it to (and remove it from) the search path itself.
    pub can_install: bool,
    /// What to run by hand instead, where the app cannot do it.
    pub instruction: Option<String>,
}

/// Path lists: entries split on `;`, compared without case and trailing separators (as Windows does).
fn same_dir(a: &str, b: &str) -> bool {
    let n = |s: &str| s.trim().trim_end_matches(['\\', '/']).to_lowercase();
    !a.trim().is_empty() && n(a) == n(b)
}

pub fn path_has(list: &str, dir: &str) -> bool {
    list.split(';').any(|e| same_dir(e, dir))
}

/// `list` with `dir` appended (unchanged when it is already there). The rest of the list stays as it was, a trailing
/// separator included, so removing `dir` again gives back the same text.
pub fn path_with(list: &str, dir: &str) -> String {
    if path_has(list, dir) {
        return list.to_string();
    }
    if list.is_empty() {
        dir.to_string()
    } else if let Some(base) = list.strip_suffix(';') {
        format!("{base};{dir};")
    } else {
        format!("{list};{dir}")
    }
}

/// `list` without `dir` (every occurrence), other entries untouched.
pub fn path_without(list: &str, dir: &str) -> String {
    list.split(';').filter(|e| !same_dir(e, dir)).collect::<Vec<_>>().join(";")
}

fn ove() -> PathBuf {
    crate::agents::ove_program(&ove_agents::Env::from_process())
}

#[cfg(windows)]
mod win {
    use windows::Win32::Foundation::{ERROR_FILE_NOT_FOUND, LPARAM, WPARAM};
    use windows::Win32::System::Registry::{
        HKEY, HKEY_CURRENT_USER, HKEY_LOCAL_MACHINE, KEY_READ, KEY_WRITE, REG_EXPAND_SZ, REG_OPTION_NON_VOLATILE,
        REG_SZ, REG_VALUE_TYPE, RegCloseKey, RegCreateKeyExW, RegOpenKeyExW, RegQueryValueExW, RegSetValueExW,
    };
    use windows::Win32::UI::WindowsAndMessaging::{
        HWND_BROADCAST, SMTO_ABORTIFHUNG, SendMessageTimeoutW, WM_SETTINGCHANGE,
    };
    use windows::core::{HSTRING, PCWSTR};

    pub const USER_KEY: &str = "Environment";
    const MACHINE_KEY: &str = r"SYSTEM\CurrentControlSet\Control\Session Manager\Environment";

    struct Key(HKEY);
    impl Drop for Key {
        fn drop(&mut self) {
            // SAFETY: the handle came from RegOpenKeyExW / RegCreateKeyExW and is closed once, here.
            unsafe {
                let _ = RegCloseKey(self.0);
            }
        }
    }

    /// The `Path` value under `root\sub` and its type (`None` when the key or value is missing).
    fn read(root: HKEY, sub: &str) -> Result<Option<(String, REG_VALUE_TYPE)>, String> {
        let mut key = HKEY::default();
        let sub = HSTRING::from(sub);
        // SAFETY: `sub` is a valid NUL-terminated wide string that outlives the call; `key` receives the handle.
        let r = unsafe { RegOpenKeyExW(root, PCWSTR(sub.as_ptr()), None, KEY_READ, &mut key) };
        if r == ERROR_FILE_NOT_FOUND {
            return Ok(None);
        }
        r.ok().map_err(|e| e.to_string())?;
        let key = Key(key);
        let name = HSTRING::from("Path");
        let mut kind = REG_VALUE_TYPE::default();
        let mut size = 0u32;
        // SAFETY: a size query (no buffer) on an open key with a valid value name.
        let r = unsafe { RegQueryValueExW(key.0, PCWSTR(name.as_ptr()), None, Some(&mut kind), None, Some(&mut size)) };
        if r == ERROR_FILE_NOT_FOUND {
            return Ok(None);
        }
        r.ok().map_err(|e| e.to_string())?;
        let mut buf = vec![0u16; (size as usize).div_ceil(2) + 1];
        let mut bytes = (buf.len() * 2) as u32;
        // SAFETY: `buf` holds `bytes` bytes, as passed; the call writes at most that many.
        let r = unsafe {
            RegQueryValueExW(
                key.0,
                PCWSTR(name.as_ptr()),
                None,
                Some(&mut kind),
                Some(buf.as_mut_ptr().cast()),
                Some(&mut bytes),
            )
        };
        r.ok().map_err(|e| e.to_string())?;
        let len = (bytes as usize / 2).min(buf.len());
        let s = String::from_utf16_lossy(&buf[..len]);
        Ok(Some((s.trim_end_matches('\0').to_string(), kind)))
    }

    /// The type a new `Path` value gets, or the one it keeps: a REG_SZ value with a `%VAR%` entry must not start
    /// expanding it, and a REG_EXPAND_SZ value keeps expanding. A new value holding a `%` is REG_EXPAND_SZ, as Windows
    /// keeps it.
    pub fn kind_for(existing: Option<REG_VALUE_TYPE>, value: &str) -> REG_VALUE_TYPE {
        match existing {
            Some(k) if k == REG_SZ || k == REG_EXPAND_SZ => k,
            _ if value.contains('%') => REG_EXPAND_SZ,
            _ => REG_SZ,
        }
    }

    /// Writes the `Path` value under `HKEY_CURRENT_USER\sub`, keeping its type (see [`kind_for`]).
    fn write(sub: &str, value: &str) -> Result<(), String> {
        let existing = read(HKEY_CURRENT_USER, sub)?.map(|(_, k)| k);
        let mut key = HKEY::default();
        let s = HSTRING::from(sub);
        // SAFETY: `s` is a valid wide string; `key` receives the handle; no class, default security.
        unsafe {
            RegCreateKeyExW(
                HKEY_CURRENT_USER,
                PCWSTR(s.as_ptr()),
                None,
                None,
                REG_OPTION_NON_VOLATILE,
                KEY_WRITE,
                None,
                &mut key,
                None,
            )
        }
        .ok()
        .map_err(|e| e.to_string())?;
        let key = Key(key);
        let wide: Vec<u16> = value.encode_utf16().chain(std::iter::once(0)).collect();
        let bytes: Vec<u8> = wide.iter().flat_map(|w| w.to_le_bytes()).collect();
        let name = HSTRING::from("Path");
        let kind = kind_for(existing, value);
        // SAFETY: an open key, a valid value name and a byte buffer holding the NUL-terminated wide string.
        unsafe { RegSetValueExW(key.0, PCWSTR(name.as_ptr()), None, kind, Some(&bytes)) }
            .ok()
            .map_err(|e| e.to_string())
    }

    pub fn user_path(sub: &str) -> Result<String, String> {
        Ok(read(HKEY_CURRENT_USER, sub)?.map(|(v, _)| v).unwrap_or_default())
    }

    /// The type of the `Path` value under `HKEY_CURRENT_USER\sub` (tests).
    #[cfg(test)]
    pub fn user_path_kind(sub: &str) -> Result<Option<REG_VALUE_TYPE>, String> {
        Ok(read(HKEY_CURRENT_USER, sub)?.map(|(_, k)| k))
    }

    pub fn machine_path() -> String {
        read(HKEY_LOCAL_MACHINE, MACHINE_KEY).ok().flatten().map(|(v, _)| v).unwrap_or_default()
    }

    pub fn set_user_path(sub: &str, value: &str) -> Result<(), String> {
        write(sub, value)?;
        if sub == USER_KEY {
            let what = HSTRING::from("Environment");
            // SAFETY: a broadcast with a valid wide string as the parameter; it times out instead of hanging.
            unsafe {
                let _ = SendMessageTimeoutW(
                    HWND_BROADCAST,
                    WM_SETTINGCHANGE,
                    WPARAM(0),
                    LPARAM(what.as_ptr() as isize),
                    SMTO_ABORTIFHUNG,
                    2000,
                    None,
                );
            }
        }
        Ok(())
    }
}

#[cfg(target_os = "macos")]
mod mac {
    use std::path::{Path, PathBuf};

    /// The link the app installs. `/usr/local/bin` is listed in `/etc/paths`, so every new terminal searches it.
    pub const LINK: &str = "/usr/local/bin/ove";

    /// The app runs from a copy that macOS made at a random temporary place (an app opened straight from a download
    /// or a disk image): a link to it would break once that copy goes away.
    pub fn temporary(program: &Path) -> bool {
        program.to_string_lossy().contains("/AppTranslocation/")
    }

    /// Where the installed link points, if there is one.
    pub fn link_target() -> Option<PathBuf> {
        std::fs::read_link(LINK).ok()
    }

    /// The AppleScript that makes the link: the program's path comes in as an argument and is quoted by AppleScript,
    /// so no path can change the command.
    pub const LINK_SCRIPT: &str = "on run argv\n  do shell script \"mkdir -p /usr/local/bin && ln -sfn \" & \
        quoted form of (item 1 of argv) & \" /usr/local/bin/ove\" with administrator privileges\nend run";
    pub const UNLINK_SCRIPT: &str =
        "on run argv\n  do shell script \"rm -f /usr/local/bin/ove\" with administrator privileges\nend run";

    pub enum AdminError {
        /// The person closed the password prompt.
        Cancelled,
        Failed(String),
    }

    /// Runs `script` with the system's administrator prompt (`osascript`), passing `arg`.
    pub fn run_as_admin(script: &str, arg: &str) -> Result<(), AdminError> {
        let out = std::process::Command::new("/usr/bin/osascript")
            .arg("-e")
            .arg(script)
            .arg(arg)
            .output()
            .map_err(|e| AdminError::Failed(e.to_string()))?;
        if out.status.success() {
            return Ok(());
        }
        let err = String::from_utf8_lossy(&out.stderr).trim().to_string();
        // AppleScript's "User canceled." is error -128.
        if err.contains("(-128)") { Err(AdminError::Cancelled) } else { Err(AdminError::Failed(err)) }
    }
}

fn status_now() -> CliStatus {
    let program = ove();
    let dir = program.parent().map(Path::to_path_buf).unwrap_or_default();
    #[cfg(windows)]
    {
        let user = win::user_path(win::USER_KEY).unwrap_or_default();
        let d = dir.display().to_string();
        CliStatus {
            program: program.display().to_string(),
            on_path: path_has(&user, &d) || path_has(&win::machine_path(), &d),
            can_install: program.is_file(),
            instruction: None,
        }
    }
    #[cfg(target_os = "macos")]
    {
        let _ = dir;
        let on_path = ove_agents::find_program(&["ove"], &ove_agents::Env::from_process()).is_some();
        CliStatus {
            program: program.display().to_string(),
            on_path,
            can_install: program.is_file() && !mac::temporary(&program),
            // Where the app cannot make the link itself (it runs from a temporary copy), it says what to do instead.
            instruction: mac::temporary(&program).then(|| {
                "Move OpenVideoEditor to the Applications folder, open it from there, and come back here.".into()
            }),
        }
    }
    #[cfg(not(any(windows, target_os = "macos")))]
    {
        let _ = dir;
        let on_path = ove_agents::find_program(&["ove"], &ove_agents::Env::from_process()).is_some();
        CliStatus { program: program.display().to_string(), on_path, can_install: false, instruction: None }
    }
}

/// Whether a new terminal finds `ove`, and how to get there.
#[tauri::command]
#[specta::specta]
pub async fn cli_status() -> AppResult<CliStatus> {
    worker::blocking("cli_status", || Ok(status_now())).await
}

/// Adds the folder of `ove` to the user's search path (`install`), or removes it.
#[tauri::command]
#[specta::specta]
pub async fn cli_install(install: bool) -> AppResult<CliStatus> {
    worker::blocking("cli_install", move || {
        #[cfg(windows)]
        {
            let program = ove();
            if !program.is_file() {
                return Err(AppError::new(ErrorCode::NotFound, "The ove program is not next to the app."));
            }
            let dir = program.parent().map(|d| d.display().to_string()).unwrap_or_default();
            let user = win::user_path(win::USER_KEY).map_err(|e| AppError::new(ErrorCode::Io, e))?;
            let next = if install { path_with(&user, &dir) } else { path_without(&user, &dir) };
            if next != user {
                win::set_user_path(win::USER_KEY, &next).map_err(|e| AppError::new(ErrorCode::Io, e))?;
                tracing::info!(dir = %dir, install, "command line search path changed");
            }
            Ok(status_now())
        }
        #[cfg(target_os = "macos")]
        {
            let program = ove();
            if !program.is_file() {
                return Err(AppError::new(ErrorCode::NotFound, "The ove program is not inside the app."));
            }
            if mac::temporary(&program) {
                return Err(AppError::new(
                    ErrorCode::Unsupported,
                    "Move OpenVideoEditor to the Applications folder and open it from there first.",
                ));
            }
            let result = if install {
                mac::run_as_admin(mac::LINK_SCRIPT, &program.display().to_string())
            } else {
                match mac::link_target() {
                    Some(t) if t == program => mac::run_as_admin(mac::UNLINK_SCRIPT, ""),
                    Some(t) => {
                        return Err(AppError::new(
                            ErrorCode::InvalidArgument,
                            format!("{} belongs to another ove ({}); the app leaves it alone.", mac::LINK, t.display()),
                        ));
                    }
                    None => {
                        return Err(AppError::new(
                            ErrorCode::NotFound,
                            "The ove that new terminals find was not added by this app; remove it the way it was installed.",
                        ));
                    }
                }
            };
            match result {
                Ok(()) => tracing::info!(link = mac::LINK, install, "command line link changed"),
                // Cancelling the password prompt changes nothing and is not an error.
                Err(mac::AdminError::Cancelled) => {}
                Err(mac::AdminError::Failed(e)) => {
                    return Err(AppError::new(ErrorCode::Io, format!("The command line could not be set up: {e}")));
                }
            }
            Ok(status_now())
        }
        #[cfg(not(any(windows, target_os = "macos")))]
        {
            let _ = install;
            Err(AppError::new(
                ErrorCode::InvalidArgument,
                "Run the command shown in Settings in a terminal to put ove on the search path.",
            ))
        }
    })
    .await
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn path_lists_are_edited_like_windows_compares_them() {
        let dir = r"C:\Program Files\OpenVideoEditor";
        assert_eq!(path_with("", dir), dir);
        assert_eq!(path_with(r"C:\a;C:\b", dir), format!(r"C:\a;C:\b;{dir}"));
        assert_eq!(path_with(r"C:\a;", dir), format!(r"C:\a;{dir};"));
        // Add then remove gives back the same text: other entries, empty ones and a trailing separator stay.
        for list in ["", r"C:\a", r"C:\a;", r"%USERPROFILE%\x;C:\b;", r"C:\a;;C:\b"] {
            assert_eq!(path_without(&path_with(list, dir), dir), list, "{list:?}");
        }
        let with = r"C:\a;c:\program files\openvideoeditor\;%USERPROFILE%\bin".to_string();
        assert!(path_has(&with, dir), "case and a trailing separator do not matter");
        assert_eq!(path_with(&with, dir), with, "not added twice");
        assert_eq!(path_without(&with, dir), r"C:\a;%USERPROFILE%\bin", "only that entry goes");
        assert!(!path_has(r"C:\a;;C:\b", ""), "an empty entry is nothing");
    }

    /// The scripts compile as AppleScript and take the program's path only as an argument.
    #[cfg(target_os = "macos")]
    #[test]
    fn the_link_scripts_are_valid_applescript_and_quote_the_path() {
        for script in [mac::LINK_SCRIPT, mac::UNLINK_SCRIPT] {
            let dir = tempfile::tempdir().unwrap();
            let out = dir.path().join("s.scpt");
            let r = std::process::Command::new("/usr/bin/osacompile")
                .arg("-o")
                .arg(&out)
                .arg("-e")
                .arg(script)
                .output()
                .unwrap();
            assert!(r.status.success(), "{script}: {}", String::from_utf8_lossy(&r.stderr));
        }
        assert!(mac::LINK_SCRIPT.contains("quoted form of (item 1 of argv)"));
        assert!(mac::temporary(Path::new(
            "/private/var/folders/x/T/AppTranslocation/ABC/d/OpenVideoEditor.app/Contents/MacOS/ove"
        )));
        assert!(!mac::temporary(Path::new("/Applications/OpenVideoEditor.app/Contents/MacOS/ove")));
    }

    /// The real registry, under a test key of its own (not the user's Path).
    #[cfg(windows)]
    #[test]
    fn the_user_path_value_round_trips_in_the_registry() {
        let sub = format!(r"Software\OpenVideoEditor-test-{}\Environment", std::process::id());
        assert_eq!(win::user_path(&sub).unwrap(), "", "missing reads as empty");
        let v = r"%USERPROFILE%\bin;C:\Tools";
        win::set_user_path(&sub, v).unwrap();
        assert_eq!(win::user_path(&sub).unwrap(), v);
        win::set_user_path(&sub, &path_with(v, r"C:\Ove")).unwrap();
        assert!(path_has(&win::user_path(&sub).unwrap(), r"c:\ove\"));
        // A REG_SZ value that holds `%USERPROFILE%` stays REG_SZ: adding and removing the folder must not start
        // expanding the person's other entries.
        use windows::Win32::System::Registry::{REG_EXPAND_SZ, REG_SZ};
        let literal = r"C:\Tools;%USERPROFILE%\AppData\Local\Microsoft\WindowsApps;";
        let reg = |args: &[&str]| std::process::Command::new("reg").args(args).output().unwrap();
        reg(&["add", &format!(r"HKCU\{sub}"), "/v", "Path", "/t", "REG_SZ", "/d", literal, "/f"]);
        assert_eq!(win::user_path_kind(&sub).unwrap(), Some(REG_SZ));
        win::set_user_path(&sub, &path_with(literal, r"C:\Ove")).unwrap();
        assert_eq!(win::user_path_kind(&sub).unwrap(), Some(REG_SZ));
        win::set_user_path(&sub, &path_without(&win::user_path(&sub).unwrap(), r"C:\Ove")).unwrap();
        assert_eq!(win::user_path(&sub).unwrap(), literal, "the value is as it was");
        assert_eq!(win::user_path_kind(&sub).unwrap(), Some(REG_SZ));
        assert_eq!(win::kind_for(None, literal), REG_EXPAND_SZ);
        assert_eq!(win::kind_for(Some(REG_EXPAND_SZ), r"C:\a"), REG_EXPAND_SZ);
        // Clean up the test key.
        let parent = sub.trim_end_matches(r"\Environment");
        let _ = std::process::Command::new("reg").args(["delete", &format!(r"HKCU\{parent}"), "/f"]).output();
    }
}
