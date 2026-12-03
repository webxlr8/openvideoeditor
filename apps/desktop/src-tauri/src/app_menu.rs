//! The app menu (add-preferences-i18n-and-keymaps D3, D12): native on macOS, in-window on Windows.
//!
//! The menu model is built here from the native strings (`i18n`) and the keymap's accelerators, which the window
//! sends (`app_menu_sync`) because the keymap registry lives in the UI. On macOS the model is installed as the menu
//! bar and rebuilt whenever the language or the keymap changes, with no restart. Windows has no menu bar: the
//! in-window menus (`Menu.tsx`, `HelpMenu.tsx`) show the same labels and chords from the same sources.
//!
//! Only chords with Command (Ctrl) become native accelerators: a plain-key accelerator would take that key from text
//! fields. Edit items are the system's own (undo, cut, copy, paste, select all), so text fields keep working.

use std::collections::BTreeMap;
use std::sync::Mutex;

use serde::{Deserialize, Serialize};
use specta::Type;
use tauri::AppHandle;
use tauri_specta::Event;

use crate::error::AppResult;
use crate::i18n::{NativeLanguage, Strings};
use crate::worker::{self, relock};

/// One entry of a submenu.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Entry {
    /// Runs a keymap action in the window (`MenuAction`).
    Action {
        action: String,
        label: String,
        accelerator: Option<String>,
    },
    /// The system's own item, with a translated label.
    System {
        kind: SystemItem,
        label: String,
    },
    Separator,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SystemItem {
    About,
    Hide,
    HideOthers,
    ShowAll,
    Quit,
    Undo,
    Redo,
    Cut,
    Copy,
    Paste,
    SelectAll,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Submenu {
    pub label: String,
    pub entries: Vec<Entry>,
}

/// The whole menu bar, in order.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MenuModel {
    pub submenus: Vec<Submenu>,
}

impl MenuModel {
    /// Every action entry, as `(action, label, accelerator)` (tests, and the record of what a rebuild changed).
    pub fn actions(&self) -> Vec<(&str, &str, Option<&str>)> {
        self.submenus
            .iter()
            .flat_map(|s| &s.entries)
            .filter_map(|e| match e {
                Entry::Action { action, label, accelerator } => {
                    Some((action.as_str(), label.as_str(), accelerator.as_deref()))
                }
                _ => None,
            })
            .collect()
    }
}

/// The menu in one language with the keymap's accelerators (`action id` to `CmdOrCtrl+…`).
pub fn build_model(s: &Strings, accelerators: &BTreeMap<String, String>, app_name: &str) -> MenuModel {
    let action = |id: &str, key: &str| Entry::Action {
        action: id.to_string(),
        label: s.tr(key, &[]),
        accelerator: accelerators.get(id).filter(|a| a.contains("CmdOrCtrl")).cloned(),
    };
    let sys = |kind: SystemItem, key: &str| Entry::System { kind, label: s.tr(key, &[("app", app_name)]) };
    MenuModel {
        submenus: vec![
            Submenu {
                label: app_name.to_string(),
                entries: vec![
                    sys(SystemItem::About, "menu.app.about"),
                    Entry::Separator,
                    Entry::Action {
                        action: "openSettings".into(),
                        label: s.tr("menu.app.settings", &[]),
                        accelerator: Some("CmdOrCtrl+Comma".into()),
                    },
                    Entry::Separator,
                    sys(SystemItem::Hide, "menu.app.hide"),
                    sys(SystemItem::HideOthers, "menu.app.hideOthers"),
                    sys(SystemItem::ShowAll, "menu.app.showAll"),
                    Entry::Separator,
                    sys(SystemItem::Quit, "menu.app.quit"),
                ],
            },
            Submenu {
                label: s.tr("menu.file", &[]),
                entries: vec![
                    action("importMedia", "menu.file.import"),
                    Entry::Separator,
                    action("export", "menu.file.export"),
                    action("exportFrame", "menu.file.exportFrame"),
                ],
            },
            Submenu {
                label: s.tr("menu.edit", &[]),
                entries: vec![
                    sys(SystemItem::Undo, "menu.edit.undo"),
                    sys(SystemItem::Redo, "menu.edit.redo"),
                    Entry::Separator,
                    sys(SystemItem::Cut, "menu.edit.cut"),
                    sys(SystemItem::Copy, "menu.edit.copy"),
                    sys(SystemItem::Paste, "menu.edit.paste"),
                    sys(SystemItem::SelectAll, "menu.edit.selectAll"),
                ],
            },
            Submenu {
                label: s.tr("menu.view", &[]),
                entries: vec![
                    action("toggleLeftPanel", "menu.view.leftPanel"),
                    action("toggleTimeline", "menu.view.timeline"),
                    action("toggleChat", "menu.view.chat"),
                    Entry::Separator,
                    action("toggleFullscreen", "menu.view.fullscreen"),
                    // Layout presets and maximise (add-workspace-modes-and-background-access D1).
                    Entry::Separator,
                    action("layoutEdit", "action.layoutEdit"),
                    action("layoutAssistant", "action.layoutAssistant"),
                    action("layoutReview", "action.layoutReview"),
                    action("layoutVertical", "action.layoutVertical"),
                    action("maximizePanel", "action.maximizePanel"),
                ],
            },
            Submenu { label: s.tr("menu.help", &[]), entries: vec![action("help", "menu.help.shortcuts")] },
        ],
    }
}

/// The window asks for a keymap action from the app menu.
#[derive(Debug, Clone, Serialize, Deserialize, Type, Event)]
#[serde(rename_all = "camelCase")]
pub struct MenuAction {
    pub action: String,
}

/// What the menu is built from now.
#[derive(Default)]
pub struct AppMenu {
    accelerators: Mutex<BTreeMap<String, String>>,
    /// The model last built (what the menu bar shows on macOS).
    built: Mutex<Option<MenuModel>>,
}

impl AppMenu {
    /// Builds the model from the current language and accelerators, keeps it, and installs it on macOS.
    pub fn rebuild(&self, app: &AppHandle, lang: &NativeLanguage) -> MenuModel {
        let accelerators = relock(&self.accelerators).clone();
        let model = build_model(&lang.strings(), &accelerators, &app.package_info().name);
        #[cfg(target_os = "macos")]
        install(app, &model);
        #[cfg(not(target_os = "macos"))]
        let _ = app;
        *relock(&self.built) = Some(model.clone());
        model
    }

    /// Replaces the accelerators; true when they changed.
    pub fn set_accelerators(&self, next: BTreeMap<String, String>) -> bool {
        let mut g = relock(&self.accelerators);
        let changed = *g != next;
        *g = next;
        changed
    }

    pub fn built(&self) -> Option<MenuModel> {
        relock(&self.built).clone()
    }
}

#[cfg(target_os = "macos")]
fn install(app: &AppHandle, model: &MenuModel) {
    use tauri::menu::{MenuBuilder, MenuItem, SubmenuBuilder};
    let build = || -> tauri::Result<tauri::menu::Menu<tauri::Wry>> {
        let mut bar = MenuBuilder::new(app);
        for sub in &model.submenus {
            let mut b = SubmenuBuilder::new(app, &sub.label);
            for e in &sub.entries {
                b = match e {
                    Entry::Separator => b.separator(),
                    Entry::Action { action, label, accelerator } => {
                        let item = MenuItem::with_id(app, action.as_str(), label, true, accelerator.as_deref())?;
                        b.item(&item)
                    }
                    Entry::System { kind, label } => match kind {
                        SystemItem::About => b.about_with_text(label, None),
                        SystemItem::Hide => b.hide_with_text(label),
                        SystemItem::HideOthers => b.hide_others_with_text(label),
                        SystemItem::ShowAll => b.show_all_with_text(label),
                        SystemItem::Quit => b.quit_with_text(label),
                        SystemItem::Undo => b.undo_with_text(label),
                        SystemItem::Redo => b.redo_with_text(label),
                        SystemItem::Cut => b.cut_with_text(label),
                        SystemItem::Copy => b.copy_with_text(label),
                        SystemItem::Paste => b.paste_with_text(label),
                        SystemItem::SelectAll => b.select_all_with_text(label),
                    },
                };
            }
            bar = bar.item(&b.build()?);
        }
        bar.build()
    };
    match build().and_then(|m| app.set_menu(m)) {
        Ok(_) => tracing::debug!("app menu rebuilt"),
        Err(e) => tracing::warn!(error = %e, "could not build the app menu"),
    }
}

/// Native menu clicks go to the window as `MenuAction` (macOS; Windows has no native menu).
pub fn on_menu_event(app: &AppHandle, id: &str) {
    // The tray menu handles its own entries (keep_running.rs).
    if id.starts_with("tray.") {
        return;
    }
    let _ = MenuAction { action: id.to_string() }.emit(app);
}

/// The language preference changed: native strings and the app menu follow it.
pub fn language_preference_changed(app: &AppHandle, pref: &str) {
    use tauri::Manager;
    if let (Some(menu), Some(lang)) = (app.try_state::<AppMenu>(), app.try_state::<NativeLanguage>())
        && lang.set(Some(pref), None)
    {
        menu.rebuild(app, &lang);
    }
}

/// The window reports the keymap's accelerators and the system language; the app menu follows them.
#[tauri::command]
#[specta::specta]
pub async fn app_menu_sync(
    app: AppHandle,
    accelerators: BTreeMap<String, String>,
    system_language: Option<String>,
) -> AppResult<()> {
    worker::blocking("app_menu_sync", move || {
        use tauri::Manager;
        let (Some(menu), Some(lang)) = (app.try_state::<AppMenu>(), app.try_state::<NativeLanguage>()) else {
            return Ok(());
        };
        let lang_changed = lang.set(None, system_language.as_deref());
        if menu.set_accelerators(accelerators) || lang_changed || menu.built().is_none() {
            menu.rebuild(&app, &lang);
        }
        Ok(())
    })
    .await
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::i18n::Catalog;

    fn accels() -> BTreeMap<String, String> {
        BTreeMap::from([
            ("export".to_string(), "CmdOrCtrl+E".to_string()),
            ("importMedia".to_string(), "CmdOrCtrl+I".to_string()),
            // A plain key never becomes a native accelerator.
            ("toggleChat".to_string(), "BracketRight".to_string()),
        ])
    }

    #[test]
    fn the_menu_has_the_english_labels_and_the_keymap_accelerators() {
        let m = build_model(&Strings::for_tag("en"), &accels(), "OpenVideoEditor");
        let labels: Vec<&str> = m.submenus.iter().map(|s| s.label.as_str()).collect();
        assert_eq!(labels, ["OpenVideoEditor", "File", "Edit", "View", "Help"]);
        let actions = m.actions();
        assert!(actions.contains(&("export", "Export…", Some("CmdOrCtrl+E"))));
        assert!(actions.contains(&("importMedia", "Import media…", Some("CmdOrCtrl+I"))));
        assert!(actions.contains(&("toggleChat", "Chat panel", None)));
        assert!(actions.contains(&("exportFrame", "Export frame…", None)), "no chord sent: no accelerator");
        // Every label has text (no key fell through to an empty string).
        for s in &m.submenus {
            for e in &s.entries {
                match e {
                    Entry::Action { label, .. } | Entry::System { label, .. } => {
                        assert!(!label.is_empty(), "{e:?}")
                    }
                    Entry::Separator => {}
                }
            }
        }
        let quit = m.submenus[0].entries.iter().find_map(|e| match e {
            Entry::System { kind: SystemItem::Quit, label } => Some(label.clone()),
            _ => None,
        });
        assert_eq!(quit.as_deref(), Some("Quit OpenVideoEditor"));
    }

    #[test]
    fn a_rebind_changes_the_accelerator_of_the_next_build() {
        let menu = AppMenu::default();
        assert!(menu.set_accelerators(accels()));
        assert!(!menu.set_accelerators(accels()), "the same keymap is no change");
        let mut rebound = accels();
        rebound.insert("export".into(), "CmdOrCtrl+Shift+X".into());
        assert!(menu.set_accelerators(rebound.clone()));
        let m = build_model(&Strings::for_tag("en"), &rebound, "OpenVideoEditor");
        assert!(m.actions().contains(&("export", "Export…", Some("CmdOrCtrl+Shift+X"))));
    }

    #[test]
    fn a_language_change_relabels_the_menu_without_a_restart() {
        // A reviewed German catalog is not shipped yet; a fixture stands in for it.
        let de = Catalog::parse(
            "de",
            r#"{"menu.file": "Ablage", "menu.file.export": "Exportieren …", "menu.app.quit": "{app} beenden"}"#,
        )
        .unwrap();
        let en = build_model(&Strings::for_tag("en"), &accels(), "OpenVideoEditor");
        let german = build_model(&Strings::new(de), &accels(), "OpenVideoEditor");
        assert_eq!(german.submenus[1].label, "Ablage");
        assert!(german.actions().contains(&("export", "Exportieren …", Some("CmdOrCtrl+E"))));
        // Untranslated entries fall back to English; accelerators are the same.
        assert_eq!(german.submenus[2].label, "Edit");
        assert_eq!(
            en.actions().iter().map(|a| (a.0, a.2)).collect::<Vec<_>>(),
            german.actions().iter().map(|a| (a.0, a.2)).collect::<Vec<_>>()
        );
        assert!(
            german.submenus[0]
                .entries
                .contains(&Entry::System { kind: SystemItem::Quit, label: "OpenVideoEditor beenden".into() })
        );
    }
}
