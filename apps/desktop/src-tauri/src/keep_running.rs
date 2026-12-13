//! Background mode (add-workspace-modes-and-background-access D3, D4): "Keep running when the window is closed".
//!
//! - Off by default, and only the person turns it on (Settings → General). With it off, closing the window quits as
//!   before, and `--background` opens the window as usual.
//! - With it on, closing the window destroys the web view (its memory goes) and keeps the native process, the control
//!   link and the open project, so `ove app …` and agents keep working. A tray icon shows the app is running: Open,
//!   Recent projects, the project an agent is editing, Pause agent access and Quit. The first close says so in one
//!   OS notification.
//! - Pause agent access makes the control link refuse every request that changes something ([`is_write`]) with
//!   `agent.paused` until the person resumes; reads go on. It lasts for this run.
//! - Nothing here sends anything off the computer: the control link listens on loopback only.
//!
//! - macOS: with no window the app leaves the Dock and the app switcher (the accessory activation policy) and lives in
//!   the menu bar only; it comes back when its window opens again (task 3.1b).

use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, Ordering};

use serde::{Deserialize, Serialize};
use specta::Type;
use tauri::menu::{CheckMenuItem, Menu, MenuItem, PredefinedMenuItem, Submenu};
use tauri::tray::{TrayIcon, TrayIconBuilder};
use tauri::{AppHandle, Manager};
use tauri_specta::Event;

use crate::error::{AppError, AppResult, ErrorCode};
use crate::worker::relock;

/// The command-line switch `ove app start --background` passes.
pub const BACKGROUND_ARG: &str = "--background";
const TRAY_ID: &str = "ove-background";
const RECENT_LIMIT: usize = 8;

/// The state of agent access, for the editor.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct AgentAccess {
    pub paused: bool,
    /// The project an agent changed while no window was open (shown in the tray).
    pub agent_project: Option<String>,
}

/// Agent access changed (paused or resumed from the tray or the editor).
#[derive(Debug, Clone, Serialize, Deserialize, Type, Event)]
pub struct AgentAccessChanged(pub AgentAccess);

#[derive(Default)]
pub struct KeepRunning {
    paused: AtomicBool,
    agent_project: Mutex<Option<String>>,
    tray: Mutex<Option<TrayIcon>>,
}

/// Whether background mode is on (the person's preference).
pub fn enabled(app: &AppHandle) -> bool {
    app.try_state::<crate::preferences::PreferencesStore>().is_some_and(|p| p.get().background_mode)
}

/// Whether agent access is paused.
pub fn is_paused(app: &AppHandle) -> bool {
    app.try_state::<KeepRunning>().is_some_and(|k| k.paused.load(Ordering::SeqCst))
}

/// Control-link methods that change something: refused while agent access is paused.
pub fn is_write(method: &str, params: &serde_json::Value) -> bool {
    match method {
        "open" | "apply" | "restore" | "undo" | "seek" | "play" | "pause" | "rate" | "confirm_spend" => true,
        // `tasks` lists and waits; cancelling is a change.
        "tasks" => params.get("action").and_then(serde_json::Value::as_str) == Some("cancel"),
        _ => false,
    }
}

/// The refusal a paused app gives.
pub fn paused_refusal() -> ove_control::Refusal {
    ove_control::Refusal::new(
        "agent.paused",
        "Agent access is paused in OpenVideoEditor: the person can resume it from the tray icon or the editor.",
    )
}

fn view(app: &AppHandle) -> AgentAccess {
    let Some(k) = app.try_state::<KeepRunning>() else { return AgentAccess::default() };
    AgentAccess { paused: k.paused.load(Ordering::SeqCst), agent_project: relock(&k.agent_project).clone() }
}

/// Pauses or resumes agent access, updates the tray and tells the window.
pub fn set_paused(app: &AppHandle, paused: bool) {
    if let Some(k) = app.try_state::<KeepRunning>() {
        k.paused.store(paused, Ordering::SeqCst);
    }
    tracing::info!(paused, "agent access changed");
    refresh_tray(app);
    let _ = AgentAccessChanged(view(app)).emit(app);
}

/// An agent changed a project over the control link: with no window open, the tray names it.
pub fn agent_edited(app: &AppHandle, project_name: &str) {
    if app.get_webview_window("main").is_some() {
        return;
    }
    if let Some(k) = app.try_state::<KeepRunning>() {
        let mut g = relock(&k.agent_project);
        if g.as_deref() == Some(project_name) {
            return;
        }
        *g = Some(project_name.to_string());
    }
    refresh_tray(app);
}

/// macOS: in the Dock while a window is open, menu bar only while none is. Elsewhere this does nothing.
pub fn show_in_dock(app: &AppHandle, visible: bool) {
    #[cfg(target_os = "macos")]
    {
        let policy = if visible { tauri::ActivationPolicy::Regular } else { tauri::ActivationPolicy::Accessory };
        if let Err(e) = app.set_activation_policy(policy) {
            tracing::warn!(error = %e, visible, "the Dock icon could not be changed");
        }
    }
    #[cfg(not(target_os = "macos"))]
    let _ = (app, visible);
}

/// The window is closing. In background mode the tray appears, and the first time one notice says the app runs on.
pub fn window_closing(app: &AppHandle) {
    if !enabled(app) {
        return;
    }
    ensure_tray(app);
    show_in_dock(app, false);
    let Some(store) = app.try_state::<crate::preferences::PreferencesStore>() else { return };
    if !store.get().background_notice_shown {
        let patch = crate::preferences::PreferencesPatch { background_notice_shown: Some(true), ..Default::default() };
        store.update(patch);
        crate::os_notify::still_running(app);
    }
}

/// Starts with no window (`--background` with background mode on): only the tray shows.
pub fn start_headless(app: &AppHandle) {
    ensure_tray(app);
    show_in_dock(app, false);
}

/// Opens the window again and clears the tray's agent line.
pub fn open_window(app: &AppHandle) {
    if let Some(k) = app.try_state::<KeepRunning>() {
        *relock(&k.agent_project) = None;
    }
    if let Err(e) = crate::show_main_window(app) {
        tracing::warn!(error = %e, "the window could not be opened");
    }
    refresh_tray(app);
}

/// Background mode was turned on or off in Settings: the tray follows.
pub fn preference_changed(app: &AppHandle) {
    if enabled(app) {
        ensure_tray(app);
    } else if let Some(k) = app.try_state::<KeepRunning>()
        && let Some(tray) = relock(&k.tray).take()
    {
        let _ = tray.set_visible(false);
    }
}

fn tr(app: &AppHandle, key: &str, args: &[(&str, &str)]) -> String {
    match app.try_state::<crate::i18n::NativeLanguage>() {
        Some(lang) => lang.strings().tr(key, args),
        None => key.to_string(),
    }
}

fn build_menu(app: &AppHandle) -> tauri::Result<Menu<tauri::Wry>> {
    let access = view(app);
    let menu = Menu::new(app)?;
    menu.append(&MenuItem::with_id(app, "tray.open", tr(app, "tray.open", &[]), true, None::<&str>)?)?;
    let recent = Submenu::with_id(app, "tray.recent", tr(app, "tray.recent", &[]), true)?;
    let projects = crate::projects::recent_projects(app, RECENT_LIMIT);
    if projects.is_empty() {
        recent.append(&MenuItem::with_id(
            app,
            "tray.recent.none",
            tr(app, "tray.recentNone", &[]),
            false,
            None::<&str>,
        )?)?;
    }
    for (bundle, name) in projects {
        recent.append(&MenuItem::with_id(app, format!("tray.recent:{bundle}"), name, true, None::<&str>)?)?;
    }
    menu.append(&recent)?;
    if let Some(name) = &access.agent_project {
        let line = tr(app, "tray.agentEditing", &[("name", name)]);
        menu.append(&MenuItem::with_id(app, "tray.agent", line, false, None::<&str>)?)?;
    }
    menu.append(&PredefinedMenuItem::separator(app)?)?;
    let pause = tr(app, "tray.pause", &[]);
    menu.append(&CheckMenuItem::with_id(app, "tray.pause", pause, true, access.paused, None::<&str>)?)?;
    menu.append(&PredefinedMenuItem::separator(app)?)?;
    menu.append(&MenuItem::with_id(app, "tray.quit", tr(app, "tray.quit", &[]), true, None::<&str>)?)?;
    Ok(menu)
}

fn tooltip(app: &AppHandle) -> String {
    let access = view(app);
    match (&access.agent_project, access.paused) {
        (_, true) => tr(app, "tray.tooltipPaused", &[]),
        (Some(name), false) => tr(app, "tray.agentEditing", &[("name", name)]),
        (None, false) => tr(app, "tray.tooltip", &[]),
    }
}

fn ensure_tray(app: &AppHandle) {
    let Some(k) = app.try_state::<KeepRunning>() else { return };
    let mut slot = relock(&k.tray);
    if slot.is_some() {
        drop(slot);
        refresh_tray(app);
        return;
    }
    let built = build_menu(app).and_then(|menu| {
        let mut b = TrayIconBuilder::with_id(TRAY_ID)
            .menu(&menu)
            .tooltip(tooltip(app))
            .show_menu_on_left_click(true)
            .on_menu_event(|app, e| on_menu(app, e.id().as_ref()));
        if let Some(icon) = app.default_window_icon() {
            b = b.icon(icon.clone());
        }
        b.build(app)
    });
    match built {
        Ok(tray) => *slot = Some(tray),
        Err(e) => tracing::warn!(error = %e, "the tray icon could not be shown"),
    }
}

fn refresh_tray(app: &AppHandle) {
    let Some(k) = app.try_state::<KeepRunning>() else { return };
    let g = relock(&k.tray);
    let Some(tray) = g.as_ref() else { return };
    match build_menu(app) {
        Ok(menu) => {
            let _ = tray.set_menu(Some(menu));
        }
        Err(e) => tracing::warn!(error = %e, "the tray menu could not be rebuilt"),
    }
    let _ = tray.set_tooltip(Some(tooltip(app)));
}

/// A tray menu entry was chosen.
pub fn on_menu(app: &AppHandle, id: &str) {
    match id {
        "tray.open" => open_window(app),
        "tray.pause" => set_paused(app, !is_paused(app)),
        "tray.quit" => {
            tracing::info!("quit from the tray");
            // `RunEvent::Exit` closes the open project (snapshot, flush, lock release) as a window close would.
            app.exit(0);
        }
        other => {
            if let Some(bundle) = other.strip_prefix("tray.recent:") {
                let (app, bundle) = (app.clone(), bundle.to_string());
                tauri::async_runtime::spawn(async move {
                    match crate::projects::open_project(app.clone(), bundle).await {
                        Ok(v) => {
                            open_window(&app);
                            let _ = crate::control::RemoteOpened(v).emit(&app);
                        }
                        Err(e) => tracing::warn!(error = %e.message, "the recent project did not open"),
                    }
                });
            }
        }
    }
}

/// The app end-to-end suite (a debug build run with `OVE_E2E_DIALOGS`) drives the tray menu through the control link
/// method `debug.tray`, since the OS tray cannot be clicked from WebDriver: `{"id": "tray.open" | "tray.pause" |
/// "tray.quit" | "tray.recent:<bundle>"}` runs that entry as a click would, and `{"id": "state"}` reads the tray back.
pub fn test_hooks_enabled() -> bool {
    cfg!(debug_assertions) && std::env::var_os("OVE_E2E_DIALOGS").is_some()
}

/// What the tray shows now (the end-to-end suite).
pub fn debug_state(app: &AppHandle) -> serde_json::Value {
    let access = view(app);
    let k = app.try_state::<KeepRunning>();
    let tray = k.as_ref().and_then(|k| relock(&k.tray).as_ref().map(|t| t.id().as_ref().to_string()));
    let labels: Vec<String> = build_menu(app)
        .ok()
        .and_then(|m| m.items().ok())
        .unwrap_or_default()
        .iter()
        .filter_map(|i| match i {
            tauri::menu::MenuItemKind::MenuItem(m) => m.text().ok(),
            tauri::menu::MenuItemKind::Check(c) => {
                c.text().ok().map(|t| format!("{t}{}", if access.paused { " [x]" } else { "" }))
            }
            tauri::menu::MenuItemKind::Submenu(s) => s.text().ok(),
            _ => None,
        })
        .collect();
    serde_json::json!({
        "tray": tray,
        "menu": labels,
        "tooltip": tooltip(app),
        "paused": access.paused,
        "agentProject": access.agent_project,
        "window": app.get_webview_window("main").is_some(),
    })
}

/// Agent access for the editor.
#[tauri::command]
#[specta::specta]
pub fn agent_access(app: AppHandle) -> AppResult<AgentAccess> {
    Ok(view(&app))
}

/// Pauses or resumes agent access from the editor.
#[tauri::command]
#[specta::specta]
pub fn set_agent_access(app: AppHandle, paused: bool) -> AppResult<AgentAccess> {
    if app.try_state::<KeepRunning>().is_none() {
        return Err(AppError::new(ErrorCode::Internal, "Agent access is not available yet."));
    }
    set_paused(&app, paused);
    Ok(view(&app))
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    #[test]
    fn writes_are_the_methods_that_change_something() {
        for m in ["open", "apply", "restore", "undo", "seek", "play", "pause", "rate", "confirm_spend"] {
            assert!(is_write(m, &json!({})), "{m}");
        }
        for m in ["context", "notify"] {
            assert!(!is_write(m, &json!({})), "{m}");
        }
        assert!(!is_write("tasks", &json!({"action": "list"})));
        assert!(is_write("tasks", &json!({"action": "cancel"})));
        assert_eq!(paused_refusal().code, "agent.paused");
    }
}
