//! The preferences store (add-preferences-i18n-and-keymaps D1): one `preferences.json` in the app's configuration
//! folder, next to `onboarding.json`. The interface language, the keymap, clip colours, notification and privacy
//! choices live here, so clearing the web view data loses none of them and the native shell (menus, dialogs) reads
//! the same values as the window.
//!
//! - Writes are atomic (a temporary file, then a rename) and serialised by one lock, so two windows that change two
//!   different preferences at once both keep their change.
//! - Every change is broadcast to every window as [`PreferencesChanged`].
//! - A file that does not parse is kept as `preferences.invalid-<seconds>.json`; the app starts with defaults and the
//!   window shows a notice once.
//! - The first start after this change moves the old web-storage keys (`ove.shortcuts`, `ove.crashReports`) in
//!   once ([`PreferencesStore::migrate_web`]).

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::sync::atomic::{AtomicU64, Ordering};

use serde::{Deserialize, Serialize};
use specta::Type;
use tauri::{AppHandle, Manager};
use tauri_specta::Event;

use crate::error::AppResult;
use crate::worker::{self, relock};

/// File name inside the app's configuration folder.
pub const FILE_NAME: &str = "preferences.json";
/// Format of the file. Raise it when a field changes meaning; a newer file is read as far as it parses.
pub const VERSION: u32 = 1;

/// A key chord. `mod` is Command on macOS and Ctrl on Windows, so a keymap file moves between the two unchanged.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct Chord {
    /// `KeyboardEvent.key` as it reads on a Latin layout (`"b"`, `" "`, `"ArrowLeft"`, `"\\"`).
    pub key: String,
    /// `KeyboardEvent.code` for letter keys (`"KeyB"`), used when the layout does not type Latin letters.
    #[serde(default)]
    pub code: Option<String>,
    #[serde(default, rename = "mod")]
    pub mod_key: bool,
    #[serde(default)]
    pub shift: bool,
    #[serde(default)]
    pub alt: bool,
}

impl Chord {
    pub fn plain(key: &str) -> Self {
        Chord { key: key.to_string(), code: None, mod_key: false, shift: false, alt: false }
    }
}

/// The person's keymap: a preset and their own rebinds on top of it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase", default)]
pub struct KeymapPrefs {
    /// `default`, `premiere`, `resolve`, `finalcut` or `capcut` (ids of `PRESETS` in `ui/src/keymap/keymap.ts`).
    pub preset: String,
    /// Action id to chord; `null` leaves the action without a chord. Missing actions follow the preset.
    pub overrides: BTreeMap<String, Option<Chord>>,
}

impl Default for KeymapPrefs {
    fn default() -> Self {
        KeymapPrefs { preset: "default".into(), overrides: BTreeMap::new() }
    }
}

/// The one-time notice that four default keys changed (S, B, M, D).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub enum KeymapNotice {
    /// A new install: nothing to tell.
    #[default]
    NotNeeded,
    /// An older install was found; the window shows the notice.
    Pending,
    /// The person answered it (kept the old keys or took the new ones).
    Done,
}

/// One layout preset's panel sizes, in thousandths of the editor (add-workspace-modes-and-background-access D1):
/// `panel` and `chat` of its width, `timeline` of its height. Zero means the preset's own default.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase", default)]
pub struct PanelSizes {
    pub panel: u32,
    pub chat: u32,
    pub timeline: u32,
}

/// The workspace layout: the active preset and the sizes the person set in each one.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase", default)]
pub struct LayoutPrefs {
    /// `edit`, `assistant`, `review` or `vertical` (ids of `PRESETS` in `ui/src/workspace/layout.ts`).
    pub preset: String,
    /// Preset id to the sizes set in it; a missing preset uses its defaults.
    pub sizes: BTreeMap<String, PanelSizes>,
}

impl PanelSizes {
    /// Each size kept within 0..=900 thousandths (zero stays "the preset's default").
    pub fn clamped(self) -> Self {
        PanelSizes { panel: self.panel.min(900), chat: self.chat.min(900), timeline: self.timeline.min(900) }
    }
}

impl Default for LayoutPrefs {
    fn default() -> Self {
        LayoutPrefs { preset: "edit".into(), sizes: BTreeMap::new() }
    }
}

/// At most this many project ids are kept in a "seen once" list (the oldest go first).
pub const SEEN_LIMIT: usize = 500;

fn keep_last(mut ids: Vec<String>) -> Vec<String> {
    let mut seen = std::collections::BTreeSet::new();
    ids.retain(|id| !id.is_empty() && seen.insert(id.clone()));
    if ids.len() > SEEN_LIMIT {
        ids.drain(..ids.len() - SEEN_LIMIT);
    }
    ids
}

/// What `preferences.json` holds.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase", default)]
pub struct Preferences {
    pub version: u32,
    /// A BCP 47 tag (`en`, `de`, `pt-BR`) or `system` for "Same as system".
    pub language: String,
    /// Desktop notifications when long work finishes.
    pub notifications: bool,
    /// Crash reports may be sent (still one click per report).
    pub crash_reports: bool,
    pub keymap: KeymapPrefs,
    /// The four changed default keys: whether the notice is due.
    pub keymap_notice: KeymapNotice,
    /// Clip kind (`video`, `audio`, `image`, `text`, `caption`, `motion`, `generated`) to a `#rrggbb` colour; a
    /// missing kind uses the palette's colour.
    pub clip_colors: BTreeMap<String, String>,
    /// `default` or `colorblind` (Okabe–Ito).
    pub clip_palette: String,
    /// The old web-storage keys were moved in (or there were none).
    pub web_storage_migrated: bool,
    /// The workspace layout preset and its panel sizes.
    pub layout: LayoutPrefs,
    /// Projects (by id) the Vertical preset was already suggested for.
    pub vertical_suggested: Vec<String>,
    /// Projects (by id) whose aspect ratio the person or a template chose (the first clip no longer sets it).
    pub aspect_chosen: Vec<String>,
    /// Ask before a first clip of another aspect changes a chosen aspect ("Don't ask again" turns it off).
    pub aspect_prompt: bool,
    /// Keep running with a tray icon when the last window closes. Off by default.
    pub background_mode: bool,
    /// The one-time "still running" notice was shown.
    pub background_notice_shown: bool,
    /// `dark`, `light` or `system`.
    pub theme: String,
    /// The app version whose what's-new slides were seen (or skipped on a fresh install).
    pub last_seen_version: Option<String>,
    /// The Claude sign-in to use when another app keeps it: its settings folder (`claude_sign_ins`). Unset: Claude's
    /// own.
    pub claude_profile: Option<String>,
}

impl Default for Preferences {
    fn default() -> Self {
        Preferences {
            version: VERSION,
            language: "system".into(),
            notifications: true,
            crash_reports: false,
            keymap: KeymapPrefs::default(),
            keymap_notice: KeymapNotice::NotNeeded,
            clip_colors: BTreeMap::new(),
            clip_palette: "default".into(),
            web_storage_migrated: false,
            layout: LayoutPrefs::default(),
            vertical_suggested: Vec::new(),
            aspect_chosen: Vec::new(),
            aspect_prompt: true,
            background_mode: false,
            background_notice_shown: false,
            theme: "dark".into(),
            last_seen_version: None,
            claude_profile: None,
        }
    }
}

/// A change: every field that is set replaces the stored one; the rest stay as they are.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase", default)]
pub struct PreferencesPatch {
    pub language: Option<String>,
    pub notifications: Option<bool>,
    pub crash_reports: Option<bool>,
    pub keymap: Option<KeymapPrefs>,
    pub keymap_notice: Option<KeymapNotice>,
    pub clip_colors: Option<BTreeMap<String, String>>,
    pub clip_palette: Option<String>,
    pub layout: Option<LayoutPrefs>,
    pub vertical_suggested: Option<Vec<String>>,
    pub aspect_chosen: Option<Vec<String>>,
    pub aspect_prompt: Option<bool>,
    pub background_mode: Option<bool>,
    pub background_notice_shown: Option<bool>,
    pub theme: Option<String>,
    pub last_seen_version: Option<String>,
    /// Empty: Claude's own sign-in again.
    pub claude_profile: Option<String>,
}

impl Preferences {
    /// Applies a change; true when the preferences are different afterwards.
    pub fn apply(&mut self, patch: PreferencesPatch) -> bool {
        let before = self.clone();
        if let Some(v) = patch.language {
            self.language = if v.trim().is_empty() { "system".into() } else { v.trim().to_string() };
        }
        if let Some(v) = patch.notifications {
            self.notifications = v;
        }
        if let Some(v) = patch.crash_reports {
            self.crash_reports = v;
        }
        if let Some(v) = patch.keymap {
            self.keymap = v;
        }
        if let Some(v) = patch.keymap_notice {
            self.keymap_notice = v;
        }
        if let Some(v) = patch.clip_colors {
            self.clip_colors = v.into_iter().filter(|(_, c)| is_hex_colour(c)).collect();
        }
        if let Some(v) = patch.clip_palette {
            self.clip_palette = v;
        }
        if let Some(v) = patch.layout {
            self.layout = LayoutPrefs {
                preset: if v.preset.trim().is_empty() { "edit".into() } else { v.preset },
                sizes: v.sizes.into_iter().map(|(k, s)| (k, s.clamped())).collect(),
            };
        }
        if let Some(v) = patch.vertical_suggested {
            self.vertical_suggested = keep_last(v);
        }
        if let Some(v) = patch.aspect_chosen {
            self.aspect_chosen = keep_last(v);
        }
        if let Some(v) = patch.aspect_prompt {
            self.aspect_prompt = v;
        }
        if let Some(v) = patch.background_mode {
            self.background_mode = v;
        }
        if let Some(v) = patch.background_notice_shown {
            self.background_notice_shown = v;
        }
        if let Some(v) = patch.theme {
            self.theme = if matches!(v.as_str(), "dark" | "light" | "system") { v } else { "dark".into() };
        }
        if let Some(v) = patch.last_seen_version {
            self.last_seen_version = Some(v);
        }
        if let Some(v) = patch.claude_profile {
            self.claude_profile = Some(v).filter(|v| !v.is_empty());
        }
        self.version = VERSION;
        *self != before
    }
}

fn is_hex_colour(s: &str) -> bool {
    s.len() == 7 && s.starts_with('#') && s[1..].chars().all(|c| c.is_ascii_hexdigit())
}

/// The old web-storage values, as the window read them (raw strings; `None` when the key was not there).
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase", default)]
pub struct WebStorageValues {
    /// `ove.shortcuts`: a JSON object of action id to a single key (`""` meant unbound).
    pub shortcuts: Option<String>,
    /// `ove.crashReports`: `"on"` or `"off"`.
    pub crash_reports: Option<String>,
}

/// Moves the old web-storage values in, once. `older_install`: the app ran before (an onboarding file exists), so the
/// changed default keys deserve the notice even when the person never rebound a key. True when anything changed.
pub fn migrate(prefs: &mut Preferences, web: &WebStorageValues, older_install: bool) -> bool {
    if prefs.web_storage_migrated {
        return false;
    }
    if let Some(raw) = &web.shortcuts {
        match serde_json::from_str::<serde_json::Map<String, serde_json::Value>>(raw) {
            Ok(map) => {
                for (id, v) in map {
                    match v.as_str() {
                        Some("") => {
                            prefs.keymap.overrides.insert(id, None);
                        }
                        Some(k) if k.chars().count() <= 12 => {
                            let k = if k.chars().count() == 1 { k.to_lowercase() } else { k.to_string() };
                            prefs.keymap.overrides.insert(id, Some(Chord::plain(&k)));
                        }
                        _ => tracing::warn!(action = %id, "an old shortcut has an invalid key; it uses the default"),
                    }
                }
            }
            Err(e) => tracing::warn!(error = %e, "the old shortcut settings are unreadable; defaults apply"),
        }
    }
    match web.crash_reports.as_deref() {
        Some("on") => prefs.crash_reports = true,
        Some("off") => prefs.crash_reports = false,
        Some(other) => tracing::warn!(value = %other, "the old crash-report choice is unreadable; it stays off"),
        None => {}
    }
    if (web.shortcuts.is_some() || older_install) && prefs.keymap_notice == KeymapNotice::NotNeeded {
        prefs.keymap_notice = KeymapNotice::Pending;
    }
    prefs.web_storage_migrated = true;
    prefs.version = VERSION;
    true
}

/// The app's configuration folder (`preferences.json`, the welcome's state, the assistant's settings, the window
/// state, the compositing choice): `OVE_CONFIG_DIR` when set (the end-to-end suite and a clean-profile first run keep
/// the person's profile out, as for the settings the app and `ove` share), else the app configuration folder.
pub fn config_dir(app_config_dir: Option<PathBuf>) -> Option<PathBuf> {
    std::env::var_os("OVE_CONFIG_DIR").filter(|v| !v.is_empty()).map(PathBuf::from).or(app_config_dir)
}

/// What reading the file found.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Loaded {
    /// No file yet: defaults.
    Missing,
    Read(Box<Preferences>),
    /// The file did not parse; it was kept at this path and defaults apply.
    Invalid {
        kept: Option<PathBuf>,
    },
}

/// Reads the file. An invalid file is renamed to `preferences.invalid-<seconds>.json` so the next save cannot lose it.
pub fn load(path: &Path) -> Loaded {
    let Ok(text) = std::fs::read_to_string(path) else { return Loaded::Missing };
    match serde_json::from_str::<Preferences>(&text) {
        Ok(mut p) => {
            p.version = VERSION;
            Loaded::Read(Box::new(p))
        }
        Err(e) => {
            let secs = std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map(|d| d.as_secs())
                .unwrap_or_default();
            let kept = path.with_file_name(format!("preferences.invalid-{secs}.json"));
            tracing::warn!(path = %path.display(), error = %e, kept = %kept.display(), "preferences are unreadable; defaults apply");
            let kept = std::fs::rename(path, &kept).ok().map(|_| kept);
            Loaded::Invalid { kept }
        }
    }
}

static TMP_SEQ: AtomicU64 = AtomicU64::new(0);

/// Writes atomically: a temporary file unique to this process and write, then a rename over the old file.
pub fn save(path: &Path, prefs: &Preferences) -> std::io::Result<()> {
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir)?;
    }
    let n = TMP_SEQ.fetch_add(1, Ordering::Relaxed);
    let tmp = path.with_extension(format!("json.{}-{n}.tmp", std::process::id()));
    std::fs::write(&tmp, serde_json::to_vec_pretty(prefs).map_err(std::io::Error::other)?)?;
    std::fs::rename(&tmp, path).inspect_err(|_| {
        let _ = std::fs::remove_file(&tmp);
    })
}

/// What the window reads at start.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct PreferencesView {
    pub preferences: Preferences,
    /// Set once after an unreadable file was replaced by defaults: where its copy is kept (`""` when it could not be
    /// kept). The next read returns `None`.
    pub recovered_from: Option<String>,
}

/// Every window hears each change, with the preferences as they are now.
#[derive(Debug, Clone, Serialize, Deserialize, Type, Event)]
pub struct PreferencesChanged(pub Preferences);

struct Inner {
    prefs: Preferences,
    recovered: Option<String>,
}

/// The preferences and their file. Managed by Tauri; read from disk on first use.
pub struct PreferencesStore {
    /// `None` when the platform gave no configuration folder: preferences then last until the app closes.
    path: Option<PathBuf>,
    inner: Mutex<Option<Inner>>,
}

impl PreferencesStore {
    pub fn new(config_dir: Option<PathBuf>) -> Self {
        PreferencesStore { path: config_dir.map(|d| d.join(FILE_NAME)), inner: Mutex::new(None) }
    }

    fn with<T>(&self, f: impl FnOnce(&mut Inner) -> T) -> T {
        let mut g = relock(&self.inner);
        let inner = g.get_or_insert_with(|| match self.path.as_deref().map(load) {
            Some(Loaded::Read(prefs)) => Inner { prefs: *prefs, recovered: None },
            Some(Loaded::Invalid { kept }) => Inner {
                prefs: Preferences::default(),
                recovered: Some(kept.map(|k| k.display().to_string()).unwrap_or_default()),
            },
            Some(Loaded::Missing) | None => Inner { prefs: Preferences::default(), recovered: None },
        });
        f(inner)
    }

    fn persist(&self, prefs: &Preferences) {
        if let Some(path) = &self.path
            && let Err(e) = save(path, prefs)
        {
            tracing::warn!(path = %path.display(), error = %e, "could not save preferences");
        }
    }

    /// The preferences now.
    pub fn get(&self) -> Preferences {
        self.with(|i| i.prefs.clone())
    }

    /// The preferences and, once, where an unreadable file was kept.
    pub fn view(&self) -> PreferencesView {
        self.with(|i| PreferencesView { preferences: i.prefs.clone(), recovered_from: i.recovered.take() })
    }

    /// Applies a change and saves it; returns the preferences and whether they changed. A failed save is logged and
    /// the change still holds for this run.
    pub fn update(&self, patch: PreferencesPatch) -> (Preferences, bool) {
        self.with(|i| {
            let changed = i.prefs.apply(patch);
            if changed {
                self.persist(&i.prefs);
            }
            (i.prefs.clone(), changed)
        })
    }

    /// Moves the old web-storage values in once (see [`migrate`]).
    pub fn migrate_web(&self, web: &WebStorageValues, older_install: bool) -> (Preferences, bool) {
        self.with(|i| {
            let changed = migrate(&mut i.prefs, web, older_install);
            if changed {
                self.persist(&i.prefs);
            }
            (i.prefs.clone(), changed)
        })
    }
}

fn store(app: &AppHandle) -> Option<tauri::State<'_, PreferencesStore>> {
    app.try_state::<PreferencesStore>()
}

/// The preferences, and once after an unreadable file, where its copy is kept.
#[tauri::command]
#[specta::specta]
pub async fn preferences_get(app: AppHandle) -> AppResult<PreferencesView> {
    worker::blocking("preferences_get", move || {
        Ok(store(&app)
            .map(|s| s.view())
            .unwrap_or_else(|| PreferencesView { preferences: Preferences::default(), recovered_from: None }))
    })
    .await
}

/// Changes preferences; every window hears the change.
#[tauri::command]
#[specta::specta]
pub async fn preferences_update(app: AppHandle, patch: PreferencesPatch) -> AppResult<Preferences> {
    worker::blocking("preferences_update", move || {
        let Some(s) = store(&app) else { return Ok(Preferences::default()) };
        let (prefs, changed) = s.update(patch);
        if changed {
            on_changed(&app, &prefs);
        }
        Ok(prefs)
    })
    .await
}

/// Moves the old web-storage values in (once; later calls change nothing). The window deletes its keys after this.
#[tauri::command]
#[specta::specta]
pub async fn preferences_migrate_web(app: AppHandle, web: WebStorageValues) -> AppResult<Preferences> {
    worker::blocking("preferences_migrate_web", move || {
        let Some(s) = store(&app) else { return Ok(Preferences::default()) };
        let older_install =
            config_dir(app.path().app_config_dir().ok()).is_some_and(|d| d.join(crate::onboarding::FILE_NAME).exists());
        let (prefs, changed) = s.migrate_web(&web, older_install);
        if changed {
            on_changed(&app, &prefs);
        }
        Ok(prefs)
    })
    .await
}

/// Keymap files are small; anything larger is not one.
const KEYMAP_FILE_MAX: u64 = 256 * 1024;

/// Saves a keymap file the window wrote (Settings → Shortcuts → Export keymap). `None`: the person cancelled.
#[tauri::command]
#[specta::specta]
pub async fn keymap_file_save(app: AppHandle, text: String) -> AppResult<Option<String>> {
    use tauri_plugin_dialog::DialogExt;
    worker::blocking("keymap_file_save", move || {
        let name = "keymap.ove-keymap.json";
        let picked = match crate::scripted_dialogs::save(name) {
            Some(scripted) => scripted,
            None => app
                .dialog()
                .file()
                .add_filter("Keymap", &["json"])
                .set_file_name(name)
                .blocking_save_file()
                .and_then(|p| p.into_path().ok()),
        };
        let Some(path) = picked else { return Ok(None) };
        std::fs::write(&path, text).map_err(|e| {
            crate::error::AppError::new(crate::error::ErrorCode::Io, format!("Could not save the keymap: {e}"))
        })?;
        Ok(Some(path.display().to_string()))
    })
    .await
}

/// Reads a keymap file the person picks (Settings → Shortcuts → Import keymap); the window checks its contents.
/// `None`: the person cancelled.
#[tauri::command]
#[specta::specta]
pub async fn keymap_file_open(app: AppHandle) -> AppResult<Option<String>> {
    use tauri_plugin_dialog::DialogExt;
    worker::blocking("keymap_file_open", move || {
        let picked = match crate::scripted_dialogs::open() {
            Some(paths) => paths.into_iter().next(),
            None => app
                .dialog()
                .file()
                .add_filter("Keymap", &["json"])
                .blocking_pick_file()
                .and_then(|p| p.into_path().ok()),
        };
        let Some(path) = picked else { return Ok(None) };
        let io = |e: std::io::Error| {
            crate::error::AppError::new(crate::error::ErrorCode::Io, format!("Could not read the keymap: {e}"))
        };
        if std::fs::metadata(&path).map_err(io)?.len() > KEYMAP_FILE_MAX {
            // Too large to be a keymap: the window reports "not a keymap".
            return Ok(Some(String::new()));
        }
        Ok(Some(std::fs::read_to_string(&path).unwrap_or_default()))
    })
    .await
}

fn on_changed(app: &AppHandle, prefs: &Preferences) {
    // The Claude sign-in chosen, before anyone hears of the change: the next Claude the app starts uses it.
    crate::agents::use_claude_profile(prefs.claude_profile.as_deref());
    let _ = PreferencesChanged(prefs.clone()).emit(app);
    // Native strings follow the language at once: the app menu is rebuilt, with no restart.
    crate::app_menu::language_preference_changed(app, &prefs.language);
    // Background mode turned on or off: the tray icon follows.
    crate::keep_running::preference_changed(app);
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tmp_store() -> (tempfile::TempDir, PreferencesStore) {
        let dir = tempfile::tempdir().unwrap();
        let store = PreferencesStore::new(Some(dir.path().to_path_buf()));
        (dir, store)
    }

    #[test]
    fn a_missing_file_gives_defaults_and_is_not_created_by_reading() {
        let (dir, store) = tmp_store();
        assert_eq!(store.get(), Preferences::default());
        assert_eq!(store.get().language, "system");
        assert!(store.get().notifications);
        assert!(!dir.path().join(FILE_NAME).exists());
    }

    #[test]
    fn workspace_preferences_default_off_and_round_trip() {
        let (dir, store) = tmp_store();
        let p = store.get();
        assert!(!p.background_mode, "background mode is off by default");
        assert_eq!((p.layout.preset.as_str(), p.theme.as_str()), ("edit", "dark"));
        assert!(p.aspect_prompt && p.last_seen_version.is_none());
        let sizes = BTreeMap::from([("assistant".into(), PanelSizes { panel: 200, chat: 4000, timeline: 250 })]);
        store.update(PreferencesPatch {
            layout: Some(LayoutPrefs { preset: "assistant".into(), sizes }),
            vertical_suggested: Some((0..SEEN_LIMIT + 3).map(|i| format!("p{i}")).collect()),
            theme: Some("sepia".into()),
            background_mode: Some(true),
            ..Default::default()
        });
        let again = PreferencesStore::new(Some(dir.path().to_path_buf())).get();
        assert_eq!(again.layout.preset, "assistant");
        // Sizes are clamped; the list keeps the newest ids; an unknown theme falls back to dark.
        assert_eq!(again.layout.sizes["assistant"], PanelSizes { panel: 200, chat: 900, timeline: 250 });
        assert_eq!(again.vertical_suggested.len(), SEEN_LIMIT);
        assert_eq!(again.vertical_suggested[0], "p3");
        assert_eq!(again.theme, "dark");
        assert!(again.background_mode);
    }

    #[test]
    fn a_write_round_trips_and_a_new_launch_reloads_it() {
        let (dir, store) = tmp_store();
        let mut keymap = KeymapPrefs { preset: "resolve".into(), ..Default::default() };
        keymap.overrides.insert(
            "export".into(),
            Some(Chord { key: "x".into(), code: Some("KeyX".into()), mod_key: true, shift: true, alt: false }),
        );
        keymap.overrides.insert("muteSelected".into(), None);
        let (_, changed) = store.update(PreferencesPatch {
            language: Some("de".into()),
            keymap: Some(keymap.clone()),
            clip_colors: Some(BTreeMap::from([("audio".into(), "#00ff00".into()), ("video".into(), "red".into())])),
            ..Default::default()
        });
        assert!(changed);
        // The same change again changes nothing and does not rewrite.
        assert!(!store.update(PreferencesPatch { language: Some("de".into()), ..Default::default() }).1);

        let again = PreferencesStore::new(Some(dir.path().to_path_buf())).get();
        assert_eq!(again.language, "de");
        assert_eq!(again.keymap, keymap);
        // Only valid colours are kept.
        assert_eq!(again.clip_colors, BTreeMap::from([("audio".into(), "#00ff00".into())]));

        let json: serde_json::Value =
            serde_json::from_str(&std::fs::read_to_string(dir.path().join(FILE_NAME)).unwrap()).unwrap();
        assert_eq!(json["version"], VERSION);
        assert_eq!(json["keymap"]["overrides"]["export"]["mod"], true);
        assert_eq!(json["keymap"]["overrides"]["muteSelected"], serde_json::Value::Null);
        // No temporary file is left behind.
        let leftovers: Vec<_> = std::fs::read_dir(dir.path())
            .unwrap()
            .filter_map(|e| e.ok())
            .filter(|e| e.file_name().to_string_lossy().ends_with(".tmp"))
            .collect();
        assert!(leftovers.is_empty());
    }

    #[test]
    fn a_corrupt_file_gives_defaults_keeps_a_copy_and_says_so_once() {
        for junk in ["", "not json", "[1, 2]", r#"{"language": 7}"#, r#"{"keymap": {"overrides": 3}}"#] {
            let (dir, store) = tmp_store();
            let path = dir.path().join(FILE_NAME);
            std::fs::write(&path, junk).unwrap();
            let first = store.view();
            assert_eq!(first.preferences, Preferences::default(), "{junk:?}");
            let kept = first.recovered_from.expect("a notice the first time");
            assert_eq!(std::fs::read_to_string(&kept).unwrap(), junk, "the invalid file is kept as it was");
            assert!(!path.exists(), "the invalid file is moved out of the way");
            // The notice shows once.
            assert_eq!(store.view().recovered_from, None);
            // The next save writes a good file; the kept copy stays.
            store.update(PreferencesPatch { language: Some("fr".into()), ..Default::default() });
            assert!(matches!(load(&path), Loaded::Read(p) if p.language == "fr"));
            assert!(Path::new(&kept).exists());
        }
    }

    #[test]
    fn fields_a_file_lacks_take_defaults_and_unknown_fields_are_ignored() {
        let (dir, store) = tmp_store();
        std::fs::write(dir.path().join(FILE_NAME), r#"{"language": "ja", "somethingNewer": {"a": 1}}"#).unwrap();
        let p = store.get();
        assert_eq!(p.language, "ja");
        assert_eq!(p.keymap, KeymapPrefs::default());
        assert!(p.notifications);
    }

    #[test]
    fn concurrent_writes_to_different_preferences_all_hold() {
        let (dir, store) = tmp_store();
        let store = std::sync::Arc::new(store);
        let threads: Vec<_> = (0..8)
            .map(|n| {
                let store = store.clone();
                std::thread::spawn(move || {
                    for _ in 0..20 {
                        match n % 3 {
                            0 => store.update(PreferencesPatch { language: Some("de".into()), ..Default::default() }),
                            1 => store.update(PreferencesPatch { notifications: Some(false), ..Default::default() }),
                            _ => store.update(PreferencesPatch { crash_reports: Some(true), ..Default::default() }),
                        };
                    }
                })
            })
            .collect();
        for t in threads {
            t.join().unwrap();
        }
        let reloaded = PreferencesStore::new(Some(dir.path().to_path_buf())).get();
        assert_eq!(reloaded.language, "de");
        assert!(!reloaded.notifications);
        assert!(reloaded.crash_reports);
        assert!(matches!(load(&dir.path().join(FILE_NAME)), Loaded::Read(_)));
    }

    #[test]
    fn two_stores_on_one_file_never_leave_a_torn_file() {
        // Two processes (two app builds) write the same file: each write is whole.
        let dir = tempfile::tempdir().unwrap();
        let a = std::sync::Arc::new(PreferencesStore::new(Some(dir.path().to_path_buf())));
        let b = std::sync::Arc::new(PreferencesStore::new(Some(dir.path().to_path_buf())));
        let ta = {
            let a = a.clone();
            std::thread::spawn(move || {
                for i in 0..50 {
                    a.update(PreferencesPatch { language: Some(format!("a{i}")), ..Default::default() });
                }
            })
        };
        let tb = {
            let b = b.clone();
            std::thread::spawn(move || {
                for i in 0..50 {
                    b.update(PreferencesPatch { clip_palette: Some(format!("b{i}")), ..Default::default() });
                }
            })
        };
        ta.join().unwrap();
        tb.join().unwrap();
        assert!(matches!(load(&dir.path().join(FILE_NAME)), Loaded::Read(_)));
    }

    #[test]
    fn without_a_configuration_folder_preferences_last_for_the_run() {
        let store = PreferencesStore::new(None);
        store.update(PreferencesPatch { language: Some("es".into()), ..Default::default() });
        assert_eq!(store.get().language, "es");
    }

    #[test]
    fn migration_moves_valid_old_values_once() {
        let (dir, store) = tmp_store();
        let web = WebStorageValues {
            shortcuts: Some(r#"{"split":"X","addMarker":"","pause":"Space"}"#.into()),
            crash_reports: Some("on".into()),
        };
        let (p, changed) = store.migrate_web(&web, false);
        assert!(changed);
        assert!(p.web_storage_migrated);
        assert!(p.crash_reports);
        assert_eq!(p.keymap.overrides["split"], Some(Chord::plain("x")));
        assert_eq!(p.keymap.overrides["addMarker"], None);
        assert_eq!(p.keymap.overrides["pause"], Some(Chord::plain("Space")));
        // Old shortcut settings mean an older install: the changed-keys notice is due.
        assert_eq!(p.keymap_notice, KeymapNotice::Pending);
        // It is in the file.
        assert!(matches!(load(&dir.path().join(FILE_NAME)), Loaded::Read(f) if *f == p));
        // A second call (another window, the next start) changes nothing, even with other values.
        let (again, changed) = store.migrate_web(
            &WebStorageValues { shortcuts: Some(r#"{"split":"q"}"#.into()), crash_reports: Some("off".into()) },
            true,
        );
        assert!(!changed);
        assert_eq!(again, p);
    }

    #[test]
    fn migration_with_nothing_to_move_on_a_new_install() {
        let (_dir, store) = tmp_store();
        let (p, changed) = store.migrate_web(&WebStorageValues::default(), false);
        assert!(changed, "the migration is marked done");
        assert!(p.web_storage_migrated);
        assert!(!p.crash_reports);
        assert!(p.keymap.overrides.is_empty());
        assert_eq!(p.keymap_notice, KeymapNotice::NotNeeded);
    }

    #[test]
    fn migration_with_corrupt_old_values_falls_back_to_defaults() {
        for shortcuts in ["not json", "[1,2]", r#"{"split": 3, "pause": "a-very-long-key-name"}"#] {
            let (_dir, store) = tmp_store();
            let web = WebStorageValues { shortcuts: Some(shortcuts.into()), crash_reports: Some("maybe".into()) };
            let (p, _) = store.migrate_web(&web, false);
            assert!(p.keymap.overrides.is_empty(), "{shortcuts}");
            assert!(!p.crash_reports);
            assert!(p.web_storage_migrated);
            // Corrupt old shortcuts still mean an older install.
            assert_eq!(p.keymap_notice, KeymapNotice::Pending);
        }
    }

    #[test]
    fn an_older_install_without_rebinds_gets_the_notice_once() {
        let (dir, store) = tmp_store();
        // An onboarding file exists: the app ran before, with the old default keys.
        let (p, _) = store.migrate_web(&WebStorageValues::default(), true);
        assert_eq!(p.keymap_notice, KeymapNotice::Pending);
        // The person answers; a later start never shows it again.
        store.update(PreferencesPatch { keymap_notice: Some(KeymapNotice::Done), ..Default::default() });
        let next = PreferencesStore::new(Some(dir.path().to_path_buf()));
        let (p, changed) = next.migrate_web(&WebStorageValues::default(), true);
        assert!(!changed);
        assert_eq!(p.keymap_notice, KeymapNotice::Done);
    }

    #[test]
    fn an_existing_preferences_file_without_migration_still_gets_the_notice_once() {
        // A preferences file written before the migration ran (an earlier build of this change).
        let (dir, _) = tmp_store();
        std::fs::write(dir.path().join(FILE_NAME), r#"{"version": 1, "language": "en"}"#).unwrap();
        let store = PreferencesStore::new(Some(dir.path().to_path_buf()));
        let (p, _) = store.migrate_web(&WebStorageValues::default(), true);
        assert_eq!(p.language, "en");
        assert_eq!(p.keymap_notice, KeymapNotice::Pending);
        store.update(PreferencesPatch { keymap_notice: Some(KeymapNotice::Done), ..Default::default() });
        assert_eq!(store.migrate_web(&WebStorageValues::default(), true).0.keymap_notice, KeymapNotice::Done);
    }

    #[test]
    fn the_chosen_claude_sign_in_is_kept_and_an_empty_one_goes_back() {
        let (dir, store) = tmp_store();
        assert_eq!(store.get().claude_profile, None);
        store.update(PreferencesPatch { claude_profile: Some("/a/profile".into()), ..Default::default() });
        let again = PreferencesStore::new(Some(dir.path().to_path_buf()));
        assert_eq!(again.get().claude_profile.as_deref(), Some("/a/profile"));
        again.update(PreferencesPatch { claude_profile: Some(String::new()), ..Default::default() });
        assert_eq!(again.get().claude_profile, None);
    }
}
