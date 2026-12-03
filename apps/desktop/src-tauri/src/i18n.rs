//! Native strings (add-preferences-i18n-and-keymaps D3): menus, dialogs and notifications read the same
//! `locales/<tag>.json` files as the window, with `{name}` substitution only. Plural and select forms belong to the
//! window's ICU runtime; a native key that uses them is refused by `native_keys_are_simple` below.
//!
//! The interface language is the preference (`language`), or for "Same as system" the system language the window
//! reports at start (WebView2 and WKWebView know the OS language; the shell needs no extra dependency for it).

use std::collections::BTreeMap;
use std::sync::{Mutex, OnceLock};

use crate::worker::relock;

/// Locale files compiled into the app: `(tag, JSON)`. Add a reviewed locale here and in `ui/src/i18n`.
const LOCALES: &[(&str, &str)] = &[("en", include_str!("../../locales/en.json"))];

/// Key prefixes the native shell reads. They must be plain text with `{name}` placeholders.
pub const NATIVE_PREFIXES: &[&str] = &["menu.", "dialog.", "notification.", "tray."];

/// One language's messages.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Catalog {
    pub tag: String,
    messages: BTreeMap<String, String>,
}

impl Catalog {
    /// Parses a locale file; `None` when it is not a JSON object of strings.
    pub fn parse(tag: &str, json: &str) -> Option<Catalog> {
        let messages: BTreeMap<String, String> = serde_json::from_str(json).ok()?;
        Some(Catalog { tag: tag.to_string(), messages })
    }

    pub fn get(&self, key: &str) -> Option<&str> {
        self.messages.get(key).map(String::as_str)
    }

    pub fn keys(&self) -> impl Iterator<Item = &str> {
        self.messages.keys().map(String::as_str)
    }
}

fn shipped() -> &'static Vec<Catalog> {
    static S: OnceLock<Vec<Catalog>> = OnceLock::new();
    S.get_or_init(|| {
        LOCALES
            .iter()
            .filter_map(|(tag, json)| {
                let c = Catalog::parse(tag, json);
                if c.is_none() {
                    tracing::error!(locale = tag, "a shipped locale file does not parse");
                }
                c
            })
            .collect()
    })
}

fn english() -> &'static Catalog {
    // English ships with the app (a test checks it parses); an empty catalog keeps a broken build from panicking.
    static EMPTY: OnceLock<Catalog> = OnceLock::new();
    shipped().iter().find(|c| c.tag == "en").unwrap_or_else(|| EMPTY.get_or_init(Catalog::default))
}

/// The tag of a shipped catalog a preference means: the tag, its base language, then the system language, then `en`.
pub fn resolve(pref: &str, system: Option<&str>) -> String {
    let pick = |tag: &str| -> Option<String> {
        let tags: Vec<&str> = shipped().iter().map(|c| c.tag.as_str()).collect();
        if tags.contains(&tag) {
            return Some(tag.to_string());
        }
        let base = tag.split(['-', '_']).next().unwrap_or(tag);
        tags.contains(&base).then(|| base.to_string())
    };
    if pref != "system"
        && !pref.is_empty()
        && let Some(t) = pick(pref)
    {
        return t;
    }
    system.and_then(pick).unwrap_or_else(|| "en".into())
}

/// Replaces `{name}` placeholders; unknown placeholders stay as written.
pub fn substitute(template: &str, args: &[(&str, &str)]) -> String {
    let mut out = template.to_string();
    for (name, value) in args {
        out = out.replace(&format!("{{{name}}}"), value);
    }
    out
}

/// Strings in one language, English where it has no text of its own.
#[derive(Debug, Clone)]
pub struct Strings {
    lang: Catalog,
}

impl Strings {
    pub fn new(lang: Catalog) -> Self {
        Strings { lang }
    }

    /// Shipped strings for a language tag (English when the tag has no catalog).
    pub fn for_tag(tag: &str) -> Self {
        let lang = shipped().iter().find(|c| c.tag == tag).unwrap_or_else(|| english()).clone();
        Strings { lang }
    }

    pub fn tag(&self) -> &str {
        &self.lang.tag
    }

    /// The text of a key with `{name}` placeholders filled. A key missing in both languages gives an empty string
    /// (never the key name), and is a bug the tests catch.
    pub fn tr(&self, key: &str, args: &[(&str, &str)]) -> String {
        let text = self.lang.get(key).or_else(|| english().get(key)).unwrap_or_default();
        substitute(text, args)
    }
}

/// A language's English name for the assistant's reply hint (agent-facing text stays English); the tag itself when
/// the name is not known.
pub fn english_name(tag: &str) -> String {
    let name = match tag {
        "en" => "English",
        "es" => "Spanish",
        "pt-BR" => "Brazilian Portuguese",
        "pt" => "Portuguese",
        "de" => "German",
        "fr" => "French",
        "ja" => "Japanese",
        "zh-Hans" => "Simplified Chinese",
        "zh" => "Chinese",
        "ar" => "Arabic",
        "pl" => "Polish",
        "it" => "Italian",
        "ko" => "Korean",
        other => other,
    };
    name.to_string()
}

/// The live interface language of the native shell.
#[derive(Default)]
pub struct NativeLanguage {
    inner: Mutex<(String, Option<String>)>,
}

impl NativeLanguage {
    /// Sets the preference and/or the system language the window reported; true when the resolved language changed.
    pub fn set(&self, pref: Option<&str>, system: Option<&str>) -> bool {
        let mut g = relock(&self.inner);
        let before = resolve(if g.0.is_empty() { "system" } else { &g.0 }, g.1.as_deref());
        if let Some(p) = pref {
            g.0 = p.to_string();
        }
        if let Some(s) = system {
            g.1 = Some(s.to_string());
        }
        let after = resolve(if g.0.is_empty() { "system" } else { &g.0 }, g.1.as_deref());
        before != after
    }

    /// The resolved tag now (`en` until a language is set).
    pub fn tag(&self) -> String {
        let g = relock(&self.inner);
        resolve(if g.0.is_empty() { "system" } else { &g.0 }, g.1.as_deref())
    }

    pub fn strings(&self) -> Strings {
        Strings::for_tag(&self.tag())
    }

    /// The language the assistant should reply in: its English name, or `None` for English (the model's default).
    pub fn reply_language(&self) -> Option<String> {
        let tag = self.tag();
        (tag != "en").then(|| english_name(&tag))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn english_ships_and_parses() {
        let en = Strings::for_tag("en");
        assert_eq!(en.tag(), "en");
        assert_eq!(en.tr("menu.file", &[]), "File");
        assert_eq!(en.tr("menu.app.quit", &[("app", "OpenVideoEditor")]), "Quit OpenVideoEditor");
    }

    #[test]
    fn substitution_fills_named_placeholders_only() {
        assert_eq!(substitute("Quit {app} {app}", &[("app", "X")]), "Quit X X");
        assert_eq!(substitute("Keep {unknown}", &[("app", "X")]), "Keep {unknown}");
    }

    #[test]
    fn a_missing_translation_falls_back_to_english_never_the_key() {
        let de = Catalog::parse("de", r#"{"menu.file": "Ablage"}"#).unwrap();
        let s = Strings::new(de);
        assert_eq!(s.tr("menu.file", &[]), "Ablage");
        assert_eq!(s.tr("menu.edit", &[]), "Edit");
        assert_eq!(s.tr("menu.does.not.exist", &[]), "");
    }

    #[test]
    fn the_language_resolves_from_preference_then_system_then_english() {
        assert_eq!(resolve("en", None), "en");
        assert_eq!(resolve("en-GB", None), "en");
        assert_eq!(resolve("system", Some("en-US")), "en");
        // Languages without a reviewed catalog yet fall back to English.
        assert_eq!(resolve("ja", Some("de-DE")), "en");
        assert_eq!(resolve("system", None), "en");
    }

    #[test]
    fn the_native_language_reports_changes() {
        let n = NativeLanguage::default();
        assert_eq!(n.strings().tag(), "en");
        assert!(!n.set(Some("en"), Some("en-US")), "English to English is no change");
        assert!(!n.set(Some("fr"), None), "an unshipped language resolves to English");
    }

    /// D3: native keys are plain text with `{name}` placeholders; plural and select forms are the window's.
    #[test]
    fn native_keys_are_simple() {
        for c in shipped() {
            for key in c.keys().filter(|k| NATIVE_PREFIXES.iter().any(|p| k.starts_with(p))) {
                let text = c.get(key).unwrap();
                assert!(
                    !text.contains(", plural,") && !text.contains(", select,") && !text.contains(", selectordinal,"),
                    "{}: {key} uses ICU forms the native shell cannot format",
                    c.tag
                );
                // Every brace opens a simple `{name}`.
                let mut rest = text;
                while let Some(i) = rest.find('{') {
                    let end = rest[i..].find('}').map(|e| i + e).expect("closed placeholder");
                    let name = &rest[i + 1..end];
                    assert!(name.chars().all(|ch| ch.is_ascii_alphanumeric() || ch == '_'), "{key}: {{{name}}}");
                    rest = &rest[end + 1..];
                }
            }
        }
    }
}
