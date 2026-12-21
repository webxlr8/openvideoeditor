//! Integrations (add-integrations-marketplace): skill packs and MCP tool servers other developers publish in a public
//! registry, installed with every byte checked against the registry's hashes.
//!
//! - [`parse_index`] reads the registry's index (format 1) or an older skills catalog (skills only).
//! - [`install`] plans and performs an all-or-nothing install into `<config>/integrations/<id>/`; skills go to the
//!   skill store with [`crate::skills::Origin::Integration`].
//! - [`extract`] unpacks tool server archives under the strict rules of design "Security review" 2.
//! - [`secrets`] keeps declared secrets in the system keychain.

pub mod chat;
pub mod extract;
mod install;
pub mod secrets;
pub mod serve;
pub mod settings;
#[cfg(test)]
mod tests;

use std::collections::BTreeMap;
use std::io::Read;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::fail::Fail;
use crate::skills::catalog::{self, Fetch};

pub use install::{
    Installed, ManifestDiff, Plan, RemoveReport, SignatureCheck, apply_revocations, check_signature, diff, install,
    plan, remove, server_program, set_connected, set_dont_ask, set_enabled, update,
};

/// The index format this app reads.
pub const INDEX_FORMAT: u64 = 1;
/// Largest index read, in bytes.
pub const MAX_INDEX_BYTES: usize = 4 * 1024 * 1024;
/// The public registry (webxlr8/openvideoeditor-integrations).
pub const DEFAULT_REGISTRY: &str =
    "https://raw.githubusercontent.com/webxlr8/openvideoeditor-integrations/main/index/v1.json";
/// Overrides the registry address (tests, managed installs, a builder's local registry). Wins over the skills
/// catalog's `OVE_SKILLS_CATALOG`.
pub const REGISTRY_ENV: &str = "OVE_INTEGRATIONS_REGISTRY";
/// The platforms a download may be offered for.
pub const PLATFORMS: [&str; 2] = ["macos-arm64", "windows-x64"];

/// The Node.js program on this computer, for Node.js tool servers: an absolute path, never a `.cmd` or `.bat` shim on
/// Windows (design "Security review" 11).
pub fn find_node() -> Option<PathBuf> {
    let env = ove_agents::Env::from_process();
    ove_agents::find_program(&["node"], &env)
        .filter(|p| p.is_absolute())
        .filter(|p| !cfg!(windows) || p.extension().is_some_and(|e| e.eq_ignore_ascii_case("exe")))
}

/// This computer's platform key, as manifests name it.
pub fn this_platform() -> &'static str {
    if cfg!(target_os = "windows") { "windows-x64" } else { "macos-arm64" }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Publisher {
    pub name: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub url: Option<String>,
}

/// A Node.js tool server: a package file pinned by its SHA-512 (`sha512-<base64>`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct NodePin {
    pub package: String,
    pub version: String,
    pub tarball: String,
    pub integrity: String,
    pub bin: String,
}

/// A native tool server for one platform: a file pinned by its SHA-256.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DownloadPin {
    pub url: String,
    pub sha256: String,
    pub bin: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub macos_team_id: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Server {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub node: Option<NodePin>,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub download: BTreeMap<String, DownloadPin>,
    pub tools: Vec<String>,
    /// Tools that upload, publish or spend: the person is asked on every call.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub asks_always: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Permissions {
    #[serde(default)]
    pub network: Vec<String>,
    /// `none`, `own` (the integration's output folder) or `any`.
    pub files: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SecretDecl {
    pub env: String,
    pub label: String,
    pub url: String,
}

/// An integration's manifest (`integration.json`, schema `integration.v1.json` in the registry).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Manifest {
    pub id: String,
    pub name: String,
    pub version: String,
    pub description: String,
    pub publisher: Publisher,
    pub licence: String,
    pub homepage: String,
    #[serde(default)]
    pub skills: Vec<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub server: Option<Server>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub permissions: Option<Permissions>,
    #[serde(default)]
    pub secrets: Vec<SecretDecl>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SkillPin {
    pub path: String,
    pub sha256: String,
}

/// One integration in the index.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Entry {
    pub manifest: Manifest,
    /// The manifest file, relative to the registry's root (empty for an older catalog's skill).
    pub manifest_path: String,
    pub manifest_sha256: String,
    pub skills: Vec<SkillPin>,
    pub reviewed: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Revoked {
    pub id: String,
    pub reason: String,
}

/// A fetched, checked registry.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Registry {
    pub url: String,
    pub entries: Vec<Entry>,
    pub revoked: Vec<Revoked>,
    /// Entries left out, with why.
    pub skipped: Vec<String>,
    /// The address served an older skills catalog: skills only, no manifests.
    pub legacy: bool,
}

impl Registry {
    pub fn entry(&self, id: &str) -> Option<&Entry> {
        self.entries.iter().find(|e| e.manifest.id == id)
    }

    /// The address of a file the index names: relative to the registry's root (the folder holding `index/`), or to
    /// an older catalog's folder.
    pub fn file_url(&self, path: &str) -> String {
        let base = self.url.split(['?', '#']).next().unwrap_or(&self.url);
        match base.strip_suffix("index/v1.json") {
            Some(root) if !self.legacy => format!("{root}{path}"),
            _ => catalog::entry_url(&self.url, path),
        }
    }
}

fn is_hex(s: &str, len: usize) -> bool {
    s.len() == len && s.bytes().all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
}

/// Lowercase letters, digits and single hyphens, 2–64 characters.
/// A letter used in Latin-script names: ASCII, Latin-1, Latin Extended-A and -B, and Latin Extended Additional
/// (accented letters). IPA, phonetic and small-capital letters are left out: they pass for ASCII ones (`ᴏ`, `ɪ`).
fn latin_letter(c: char) -> bool {
    matches!(c as u32, 0x41..=0x5A | 0x61..=0x7A | 0xC0..=0xD6 | 0xD8..=0xF6 | 0xF8..=0x24F | 0x1E00..=0x1EFF)
}

/// IPA, phonetic, small-capital and other Latin letters that pass for ASCII ones; never in a name.
fn phonetic_letter(c: char) -> bool {
    matches!(c as u32, 0x250..=0x2AF | 0x1D00..=0x1DBF | 0x2C60..=0x2C7F | 0xA720..=0xA7FF | 0xAB30..=0xAB6F)
}

/// A name that could pass for another (design "Security review" 13): it changes under NFKC (full-width, mathematical,
/// enclosed or letterlike forms), or it mixes Latin letters with letters of another script (`Ехample` with a
/// Cyrillic `Е`). A name wholly in one other script is allowed.
pub fn lookalike(s: &str) -> bool {
    use unicode_normalization::UnicodeNormalization;
    if s.nfkc().collect::<String>() != s {
        return true;
    }
    s.chars().any(phonetic_letter)
        || (s.chars().any(|c| c.is_ascii_alphabetic()) && s.chars().any(|c| c.is_alphabetic() && !latin_letter(c)))
}

/// Folds a name for comparing against reserved names: NFKC, lowercase, common Cyrillic and Greek lookalikes and
/// digits read as letters (`0`→o, `1`→l, `3`→e, `5`→s), then letters only.
fn fold(name: &str) -> String {
    use unicode_normalization::UnicodeNormalization;
    // NFKD, then accents dropped (`Ópen` is `Open`).
    name.nfkd()
        .filter(|c| !unicode_normalization::char::is_combining_mark(*c))
        .flat_map(char::to_lowercase)
        .map(|c| match c {
            'а' | 'α' | '@' => 'a',
            'с' | 'ϲ' => 'c',
            'е' | 'ε' | '3' => 'e',
            'і' | 'ι' | 'ı' | '1' | '|' | '!' => 'l',
            'о' | 'ο' | 'σ' | '0' => 'o',
            'р' | 'ρ' => 'p',
            'ѕ' | '5' | '$' => 's',
            'ν' | 'ѵ' => 'v',
            'у' | 'γ' => 'y',
            'х' | 'χ' => 'x',
            'ԁ' => 'd',
            'т' | 'τ' => 't',
            other => other,
        })
        .map(|c| if c == 'i' { 'l' } else { c })
        .filter(|c| c.is_alphanumeric())
        .collect()
}

/// Names only the registry's maintainers may use (on reviewed entries): anything containing the app's own name, or
/// exactly its short name, as a publisher or an integration name.
pub fn reserved_publisher(name: &str) -> bool {
    let n = fold(name);
    n.contains(&fold("openvideoeditor")) || n == fold("ove")
}

pub fn valid_id(id: &str) -> bool {
    (2..=64).contains(&id.len())
        && id.split('-').all(|p| !p.is_empty() && p.bytes().all(|b| b.is_ascii_lowercase() || b.is_ascii_digit()))
}

fn valid_tool(t: &str) -> bool {
    (2..=64).contains(&t.len())
        && t.as_bytes()[0].is_ascii_lowercase()
        && t.bytes().all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'_')
}

/// A relative path inside the integration (no leading `/`, no `..`, `.` or empty segment, no `\` or `:`).
pub fn valid_rel_path(p: &str) -> bool {
    !p.is_empty()
        && p.len() <= 200
        && !p.starts_with('/')
        && !p.contains(['\\', ':'])
        && p.split('/').all(|s| !s.is_empty() && s != "." && s != "..")
}

/// Secret names an integration may not use: they would change how its server or the program loader runs (design
/// "Security review" 1).
pub fn reserved_secret_name(env: &str) -> bool {
    env == "PATH" || ["NODE_", "DYLD_", "LD_", "OVE_"].iter().any(|p| env.starts_with(p))
}

fn valid_env(env: &str) -> bool {
    (3..=64).contains(&env.len())
        && env.as_bytes()[0].is_ascii_uppercase()
        && env.bytes().all(|b| b.is_ascii_uppercase() || b.is_ascii_digit() || b == b'_')
        && !reserved_secret_name(env)
}

fn https(u: &str) -> bool {
    u.strip_prefix("https://").is_some_and(|r| !r.is_empty() && !r.starts_with('/') && !r.contains(char::is_whitespace))
}

/// A file a server is fetched from: https, or http to this computer (a builder's local registry; the public
/// registry's checks require https).
fn fetchable(u: &str) -> bool {
    https(u) || (catalog::check_url(u).is_ok() && !u.contains(char::is_whitespace))
}

/// A registry on this computer (`file://`, or http to this computer): a builder's, whose servers may be served the
/// same way. Any other registry's servers must be fetched over https (security review L6 of task 5.2).
fn local_registry(url: &str) -> bool {
    url.starts_with("file://") || (!https(url) && catalog::check_url(url).is_ok())
}

/// The addresses a manifest's tool server is fetched from.
fn server_urls(m: &Manifest) -> Vec<&str> {
    let Some(s) = &m.server else { return vec![] };
    s.node.iter().map(|n| n.tarball.as_str()).chain(s.download.values().map(|d| d.url.as_str())).collect()
}

/// A manifest's own rules, the ones the app relies on (the registry checks the rest).
/// Whether `c` is a character that could rewrite what a terminal or a text view shows: C0 and C1 controls (escape
/// sequences, carriage return, bell) and the marks that reorder text (bidirectional overrides and isolates).
pub fn hides_text(c: char) -> bool {
    c.is_control()
        || matches!(
            c,
            '\u{200e}' | '\u{200f}' | '\u{061c}' | '\u{2028}' | '\u{2029}' | '\u{202a}'..='\u{202e}' | '\u{2066}'..='\u{2069}'
        )
}

/// `s` with every [`hides_text`] character except a line break written out as an escape, for showing registry text.
pub fn shown(s: &str) -> String {
    s.chars().map(|c| if c != '\n' && hides_text(c) { c.escape_unicode().to_string() } else { c.to_string() }).collect()
}

/// Every string in `v` (keys too) passed through [`shown`], for printing JSON built from registry text.
pub fn shown_json(v: serde_json::Value) -> serde_json::Value {
    use serde_json::Value;
    match v {
        Value::String(s) => Value::String(shown(&s)),
        Value::Array(a) => Value::Array(a.into_iter().map(shown_json).collect()),
        Value::Object(o) => Value::Object(o.into_iter().map(|(k, v)| (shown(&k), shown_json(v))).collect()),
        other => other,
    }
}

/// The first field of `m` (as a JSON path) holding a [`hides_text`] character.
fn hidden_text_field(m: &Manifest) -> Option<String> {
    fn walk(v: &serde_json::Value, at: &str) -> Option<String> {
        match v {
            serde_json::Value::String(s) => s.chars().any(hides_text).then(|| at.to_string()),
            serde_json::Value::Array(a) => a.iter().enumerate().find_map(|(i, v)| walk(v, &format!("{at}[{i}]"))),
            serde_json::Value::Object(o) => o.iter().find_map(|(k, v)| {
                if k.chars().any(hides_text) {
                    return Some(format!("{at}.(a key)"));
                }
                walk(v, &format!("{at}.{k}"))
            }),
            _ => None,
        }
    }
    walk(&serde_json::to_value(m).ok()?, "manifest")
}

pub fn validate(m: &Manifest) -> Result<(), String> {
    let bad = |what: String| Err(what);
    // First, so no message below echoes text that could rewrite the screen it is shown on.
    if let Some(at) = hidden_text_field(m) {
        return bad(format!("{at} holds a control or text-direction character"));
    }
    if !valid_id(&m.id) {
        return bad(format!("id `{}` is not lowercase letters, digits and hyphens", m.id));
    }
    for (what, text) in [("name", &m.name), ("publisher", &m.publisher.name)] {
        if lookalike(text) {
            return bad(format!("its {what} mixes Latin letters with lookalike letters from another script"));
        }
    }
    let semver = |v: &str| {
        let core = v.split('-').next().unwrap_or("");
        core.split('.').count() == 3 && core.split('.').all(|n| !n.is_empty() && n.bytes().all(|b| b.is_ascii_digit()))
    };
    if !semver(&m.version) {
        return bad(format!("version `{}` is not exact (major.minor.patch)", m.version));
    }
    if !https(&m.homepage) || m.publisher.url.as_deref().is_some_and(|u| !https(u)) {
        return bad("homepage and publisher addresses must be https".into());
    }
    if let Some(p) = m.skills.iter().find(|p| !valid_rel_path(p)) {
        return bad(format!("skill path `{p}` leaves the integration's folder"));
    }
    for s in &m.secrets {
        if !valid_env(&s.env) {
            return bad(format!("secret `{}` has a name the app does not pass on", s.env));
        }
        if !https(&s.url) {
            return bad(format!("secret `{}`'s address must be https", s.env));
        }
    }
    if let Some(p) = &m.permissions
        && !matches!(p.files.as_str(), "none" | "own" | "any")
    {
        return bad(format!("file access `{}` is not none, own or any", p.files));
    }
    if let Some(s) = &m.server {
        if s.tools.is_empty() || s.tools.iter().any(|t| !valid_tool(t)) {
            return bad("the server's tools must be named with lowercase letters, digits and _".into());
        }
        if let Some(t) = s.asks_always.iter().find(|t| !s.tools.contains(t)) {
            return bad(format!("asksAlways names `{t}`, which is not one of the tools"));
        }
        match (&s.node, s.download.is_empty()) {
            (Some(n), true) => {
                let b64 = n.integrity.strip_prefix("sha512-").unwrap_or("");
                if b64.len() != 88 || !fetchable(&n.tarball) || !valid_rel_path(&n.bin) || !semver(&n.version) {
                    return bad(
                        "the Node.js server's package file is not pinned (https address, sha512, exact version)".into(),
                    );
                }
            }
            (None, false) => {
                for (platform, d) in &s.download {
                    if !PLATFORMS.contains(&platform.as_str()) {
                        return bad(format!("`{platform}` is not a platform the app runs on"));
                    }
                    if !fetchable(&d.url) || !is_hex(&d.sha256, 64) || !valid_rel_path(&d.bin) {
                        return bad(format!("the {platform} download is not pinned (https address, sha256, bin)"));
                    }
                }
            }
            _ => return bad("a server is either node or download".into()),
        }
    }
    Ok(())
}

/// Accepts `https://`, `http://` to this computer, and `file://` (a builder's local registry).
pub fn check_registry_url(url: &str) -> Result<(), Fail> {
    if url.starts_with("file://") {
        return Ok(());
    }
    catalog::check_url(url).map_err(|_| {
        Fail::new(
            "integrations.url",
            format!("{url:?} is not an HTTPS address (http only to this computer, or file://)"),
        )
    })
}

/// Fetches over HTTPS (through the skills catalog's checks) or reads a `file://` address.
pub struct Net;

/// The local path of a `file://` address (`file:///Users/…`, `file:///C:/…`).
fn file_path(url: &str) -> Option<PathBuf> {
    let rest = url.strip_prefix("file://")?;
    let rest = rest.strip_prefix("localhost").unwrap_or(rest);
    let decoded = rest.replace("%20", " ");
    if cfg!(windows) { Some(PathBuf::from(decoded.trim_start_matches('/'))) } else { Some(PathBuf::from(decoded)) }
}

impl Fetch for Net {
    fn get(&self, url: &str, max_bytes: usize) -> Result<Vec<u8>, Fail> {
        if let Some(path) = file_path(url) {
            let f = std::fs::File::open(&path).map_err(|e| {
                Fail::new("integrations.unreachable", format!("could not read {}: {e}", path.display()))
            })?;
            let mut bytes = Vec::new();
            f.take(max_bytes as u64 + 1).read_to_end(&mut bytes).map_err(|e| {
                Fail::new("integrations.unreachable", format!("could not read {}: {e}", path.display()))
            })?;
            if bytes.len() > max_bytes {
                return Err(Fail::new("integrations.tooLarge", format!("{} is too large", path.display())));
            }
            return Ok(bytes);
        }
        catalog::Http.get(url, max_bytes)
    }
}

/// Reads an index (format 1) or an older skills catalog (`{"skills": [...]}`, skills only). Entries whose manifest the
/// app cannot use are skipped with the reason; an index of a newer format is refused (`integrations.newerFormat`).
pub fn parse_index(url: &str, bytes: &[u8]) -> Result<Registry, Fail> {
    if bytes.len() > MAX_INDEX_BYTES {
        return Err(Fail::new(
            "integrations.tooLarge",
            format!("the registry's index is over {} MB", MAX_INDEX_BYTES >> 20),
        ));
    }
    let v: Value = serde_json::from_slice(bytes)
        .map_err(|e| Fail::new("integrations.index", format!("the registry's index is not JSON: {e}")))?;
    let Some(format) = v.get("format") else {
        // An older skills catalog: every entry is a skill-only integration.
        let c = catalog::parse(url, bytes)?;
        let entries = c
            .entries
            .into_iter()
            .map(|e| Entry {
                manifest: Manifest {
                    id: e.id,
                    name: e.name,
                    version: "0.0.0".into(),
                    description: e.description,
                    publisher: Publisher { name: "catalog".into(), url: None },
                    licence: String::new(),
                    homepage: url.into(),
                    skills: vec![e.path.clone()],
                    server: None,
                    permissions: None,
                    secrets: vec![],
                },
                manifest_path: String::new(),
                manifest_sha256: String::new(),
                skills: vec![SkillPin { path: e.path, sha256: e.sha256 }],
                reviewed: false,
            })
            .collect();
        return Ok(Registry { url: url.into(), entries, revoked: vec![], skipped: c.skipped, legacy: true });
    };
    let format = format.as_u64().unwrap_or(u64::MAX);
    if format != INDEX_FORMAT {
        return Err(Fail::new(
            "integrations.newerFormat",
            format!("the registry's index has format {format}; this app reads format {INDEX_FORMAT}: update the app"),
        ));
    }
    let mut entries = Vec::new();
    let mut skipped = Vec::new();
    for raw in v.get("integrations").and_then(Value::as_array).cloned().unwrap_or_default() {
        match serde_json::from_value::<Entry>(raw) {
            Ok(e) => match validate(&e.manifest) {
                Ok(()) if is_hex(&e.manifest_sha256, 64) && valid_rel_path(&e.manifest_path) => {
                    if entries.iter().any(|x: &Entry| x.manifest.id == e.manifest.id) {
                        skipped.push(format!("{}: listed twice", e.manifest.id));
                    } else if !local_registry(url) && server_urls(&e.manifest).iter().any(|u| !https(u)) {
                        skipped.push(format!(
                            "{}: its server is fetched over http, which only a registry on this computer may do",
                            e.manifest.id
                        ));
                    } else if !e.reviewed
                        && (reserved_publisher(&e.manifest.publisher.name) || reserved_publisher(&e.manifest.name))
                    {
                        skipped
                            .push(format!("{}: its name or publisher is reserved for reviewed entries", e.manifest.id));
                    } else if e.skills.iter().any(|s| !is_hex(&s.sha256, 64) || !valid_rel_path(&s.path)) {
                        skipped.push(format!("{}: a skill is not pinned", e.manifest.id));
                    } else {
                        entries.push(e);
                    }
                }
                Ok(()) => skipped.push(format!("{}: its manifest is not pinned", e.manifest.id)),
                Err(why) => skipped.push(format!("{}: {why}", e.manifest.id)),
            },
            Err(err) => skipped.push(format!("an entry the app cannot read: {err}")),
        }
    }
    // A revocation always applies, entry by entry: one the app cannot fully read still revokes its id (security
    // review L3 of task 5.2). Its text is kept to one plain line.
    let revoked: Vec<Revoked> = v
        .get("revoked")
        .and_then(Value::as_array)
        .map(|list| {
            list.iter()
                .filter_map(|r| {
                    let id = r.get("id").and_then(Value::as_str).filter(|id| valid_id(id))?;
                    let reason = r.get("reason").and_then(Value::as_str).unwrap_or("no reason was given");
                    Some(Revoked { id: id.to_string(), reason: shown(&reason.replace('\n', " ")) })
                })
                .collect()
        })
        .unwrap_or_default();
    Ok(Registry { url: url.into(), entries, revoked, skipped, legacy: false })
}

/// Fetches and reads the registry at `url`.
pub fn fetch_registry(url: &str, net: &dyn Fetch) -> Result<Registry, Fail> {
    check_registry_url(url)?;
    parse_index(url, &net.get(url, MAX_INDEX_BYTES)?)
}

/// The registry address in use: `OVE_INTEGRATIONS_REGISTRY`, else the setting, else `OVE_SKILLS_CATALOG`, else the
/// public registry.
pub fn registry_url(setting: Option<&str>) -> String {
    let env = |k: &str| std::env::var(k).ok().map(|v| v.trim().to_string()).filter(|v| !v.is_empty());
    env(REGISTRY_ENV)
        .or_else(|| setting.map(str::trim).filter(|s| !s.is_empty()).map(str::to_string))
        .or_else(|| env(catalog::CATALOG_ENV))
        .unwrap_or_else(|| DEFAULT_REGISTRY.to_string())
}

/// Installed integrations: `<config>/integrations/<id>/` with `integration.json`, `ledger.json`, `server/` and `out/`.
#[derive(Debug, Clone)]
pub struct IntegrationStore {
    pub root: PathBuf,
}

impl IntegrationStore {
    pub fn new(root: impl Into<PathBuf>) -> IntegrationStore {
        IntegrationStore { root: root.into() }
    }

    /// `<config dir>/integrations`.
    pub fn in_config(config_dir: &Path) -> IntegrationStore {
        IntegrationStore::new(config_dir.join("integrations"))
    }

    /// The store the app and `ove` share: in the configuration folder (`OVE_CONFIG_DIR`, else the app's data folder).
    pub fn shared() -> Option<IntegrationStore> {
        crate::session::config_dir().map(|d| IntegrationStore::in_config(&d))
    }

    pub fn dir(&self, id: &str) -> PathBuf {
        self.root.join(id)
    }

    /// The folder a tool server writes its results to (`OVE_INTEGRATION_OUT`).
    pub fn out_dir(&self, id: &str) -> PathBuf {
        self.dir(id).join("out")
    }

    fn ledger_path(&self, id: &str) -> PathBuf {
        self.dir(id).join("ledger.json")
    }

    /// The installed integration `id`, if any.
    pub fn get(&self, id: &str) -> Option<Installed> {
        if !valid_id(id) {
            return None;
        }
        let bytes = std::fs::read(self.ledger_path(id)).ok()?;
        serde_json::from_slice(&bytes)
            .map_err(|e| tracing::warn!(id, error = %e, "an integration's ledger could not be read"))
            .ok()
    }

    /// Every installed integration, by id.
    pub fn list(&self) -> Vec<Installed> {
        let Ok(dir) = std::fs::read_dir(&self.root) else { return vec![] };
        let mut out: Vec<Installed> = dir
            .flatten()
            .filter_map(|e| e.file_name().to_str().map(str::to_string))
            .filter(|n| !n.starts_with('.'))
            .filter_map(|id| self.get(&id))
            .collect();
        out.sort_by(|a, b| a.manifest.id.cmp(&b.manifest.id));
        out
    }

    pub(crate) fn save(&self, i: &Installed) -> Result<(), Fail> {
        write_json(&self.ledger_path(&i.manifest.id), i)
    }
}

pub(crate) fn write_json(path: &Path, v: &impl Serialize) -> Result<(), Fail> {
    static N: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
    let bytes = serde_json::to_vec_pretty(v).map_err(|e| Fail::new("integrations.io", e.to_string()))?;
    // A temporary name of its own per process and write, so the app and `ove` writing at once never mix their files.
    let n = N.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    let tmp = path.with_extension(format!("json.{}.{n}.tmp", std::process::id()));
    std::fs::write(&tmp, bytes).and_then(|()| std::fs::rename(&tmp, path)).map_err(|e| {
        let _ = std::fs::remove_file(&tmp);
        Fail::new("integrations.io", format!("could not write {}: {e}", path.display()))
    })
}
