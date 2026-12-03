//! A newer catalog than the embedded one (D1): a `catalog.json` and a detached ed25519 signature
//! (`catalog.json.sig`, the base64 of the 64-byte signature over the file's exact bytes).
//!
//! - A catalog is used only when its signature verifies against a trusted key: [`RELEASE_KEYS`] (compiled into the
//!   app) or a key the person added in Settings → Generation. Its schema version must be one this app reads, and its
//!   entries are checked like the embedded ones ([`super::Catalog::parse`]). Otherwise the previous catalog stays in
//!   use and a warning is logged.
//! - The verified copy is cached in the configuration folder (`catalog/`) and verified again when loaded at start, so
//!   a later start works offline and a file edited on disk is ignored.
//! - Refreshing is off by default. When the person turns it on, the app fetches at most once a day (unless the person
//!   asks) with an anonymous GET: no key, no user id and no project data. The source is a URL or a local file.
//!
//! Who holds the release signing key and where the remote catalog is hosted are the owner's decisions; until then
//! [`RELEASE_KEYS`] is empty and [`DEFAULT_URL`] is empty, so only a catalog signed by a key the person added is used.

use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use super::Catalog;
use crate::providers::{b64_decode, b64_encode};

/// Public keys (base64, 32 bytes) whose signatures the app trusts without the person adding them. Empty until the
/// owner names the release key holder (see the change's design.md, Open questions).
pub const RELEASE_KEYS: &[&str] = &[];

/// Where the remote catalog is fetched from when the person turns refresh on and sets no address. Empty until the
/// owner decides where the catalog is hosted.
pub const DEFAULT_URL: &str = "";

/// The settings file in the configuration folder (shared with the spend cap, see `ove_tools::session`).
pub const SETTINGS_FILE: &str = "generation.json";

/// The refresh found the same catalog as the cached one.
const UNCHANGED: &str = "unchanged";

/// Fetch at most this often unless the person asks.
pub const REFRESH_EVERY_MS: i64 = 24 * 60 * 60 * 1000;

/// Largest catalog read.
pub const MAX_BYTES: u64 = 4 << 20;

/// The person's catalog settings (`catalog` in `generation.json`).
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Settings {
    /// Fetch a newer catalog at most once a day. Off by default.
    pub refresh: bool,
    /// The catalog address (https); empty: [`DEFAULT_URL`].
    pub url: String,
    /// A local signed catalog file instead of an address (a studio's own catalog).
    pub file: String,
    /// Extra trusted public keys (base64, 32 bytes) the person added.
    pub trusted_keys: Vec<String>,
}

fn settings_path(config: &Path) -> PathBuf {
    config.join(SETTINGS_FILE)
}

fn read_json(path: &Path) -> Value {
    std::fs::read(path)
        .ok()
        .and_then(|b| serde_json::from_slice::<Value>(&b).ok())
        .filter(Value::is_object)
        .unwrap_or_else(|| json!({}))
}

fn write_json(path: &Path, v: &Value) -> std::io::Result<()> {
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir)?;
    }
    let tmp = path.with_extension("json.tmp");
    std::fs::write(&tmp, serde_json::to_vec_pretty(v).unwrap_or_default())?;
    std::fs::rename(tmp, path)
}

/// The catalog settings in `config`.
pub fn settings(config: &Path) -> Settings {
    serde_json::from_value(read_json(&settings_path(config))["catalog"].clone()).unwrap_or_default()
}

/// Saves the catalog settings (keeps the file's other settings). Trusted keys must be valid public keys.
pub fn save_settings(config: &Path, s: &Settings) -> Result<Settings, String> {
    for k in &s.trusted_keys {
        public_key(k)?;
    }
    if !s.url.is_empty() && !url_allowed(&s.url) {
        return Err("The catalog address must start with https://".into());
    }
    let path = settings_path(config);
    let mut v = read_json(&path);
    v["catalog"] = serde_json::to_value(s).unwrap_or(Value::Null);
    write_json(&path, &v).map_err(|e| e.to_string())?;
    Ok(s.clone())
}

/// `https`, or `http` to this machine (local stand-ins).
fn url_allowed(url: &str) -> bool {
    ove_guard::endpoint::origin(url)
        .is_some_and(|o| o.scheme == "https" || ove_guard::endpoint::is_loopback_host(&o.host))
}

fn public_key(b64: &str) -> Result<Vec<u8>, String> {
    let k = b64_decode(b64.trim()).map_err(|_| "A trusted key must be base64.".to_string())?;
    if k.len() != 32 {
        return Err("A trusted key is a 32-byte ed25519 public key in base64.".into());
    }
    Ok(k)
}

/// The keys a catalog may be signed with: [`RELEASE_KEYS`] and the person's.
pub fn trusted_keys(s: &Settings) -> Vec<String> {
    RELEASE_KEYS.iter().map(|k| k.to_string()).chain(s.trusted_keys.iter().cloned()).collect()
}

/// Whether `sig_b64` is a valid signature of `bytes` by one of `keys`.
pub fn verify(bytes: &[u8], sig_b64: &str, keys: &[String]) -> Result<(), String> {
    use ring::signature::{ED25519, UnparsedPublicKey};
    let sig = b64_decode(sig_b64.trim()).map_err(|_| "the signature is not base64".to_string())?;
    if keys.is_empty() {
        return Err("no trusted catalog key is set".into());
    }
    let ok = keys
        .iter()
        .filter_map(|k| public_key(k).ok())
        .any(|k| UnparsedPublicKey::new(&ED25519, k).verify(bytes, &sig).is_ok());
    if ok { Ok(()) } else { Err("the signature does not match a trusted key".into()) }
}

/// Verifies and checks a catalog: the signature first, then the schema and the entries.
pub fn accept(bytes: &[u8], sig_b64: &str, keys: &[String]) -> Result<(Catalog, Vec<String>), String> {
    verify(bytes, sig_b64, keys)?;
    Catalog::parse(bytes)
}

/// Signs a catalog with an ed25519 key given as its 32-byte seed in base64 (the release CI step and tests). Returns
/// the signature (base64) and the public key (base64).
pub fn sign(bytes: &[u8], seed_b64: &str) -> Result<(String, String), String> {
    use ring::signature::{Ed25519KeyPair, KeyPair};
    let seed = b64_decode(seed_b64.trim()).map_err(|_| "the signing key is not base64".to_string())?;
    let pair = Ed25519KeyPair::from_seed_unchecked(&seed).map_err(|e| format!("the signing key is not usable: {e}"))?;
    Ok((b64_encode(pair.sign(bytes).as_ref()), b64_encode(pair.public_key().as_ref())))
}

fn cache_dir(config: &Path) -> PathBuf {
    config.join("catalog")
}

/// When the last fetch was tried, and what came of it.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct State {
    pub last_check_ms: i64,
    pub last_result: String,
    pub source: String,
    /// The app version that cached the catalog; another version drops the cache.
    pub app_version: String,
}

pub fn state(config: &Path) -> State {
    serde_json::from_value(read_json(&cache_dir(config).join("state.json"))).unwrap_or_default()
}

fn save_state(config: &Path, st: &State) {
    let _ = write_json(&cache_dir(config).join("state.json"), &serde_json::to_value(st).unwrap_or(Value::Null));
}

/// The cached catalog, verified again against the keys trusted now. `None` (with a warning) when there is none or it
/// no longer verifies.
/// Also `None` when the cache was made by another app version (the cache is then deleted: the new version's own
/// catalog may be newer) or is not newer than the embedded catalog ([`Catalog::issued_at`]).
pub fn load_cached(config: &Path) -> Option<Catalog> {
    let dir = cache_dir(config);
    let bytes = std::fs::read(dir.join("catalog.json")).ok()?;
    let st = state(config);
    if st.app_version != super::APP_VERSION {
        tracing::info!(cached_by = %st.app_version, "generation catalog cache from another app version dropped");
        drop_cache(config);
        return None;
    }
    let sig = std::fs::read_to_string(dir.join("catalog.json.sig")).ok()?;
    match accept(&bytes, &sig, &trusted_keys(&settings(config))) {
        Ok((c, _)) if c.issued_at <= super::embedded().issued_at => {
            tracing::warn!(
                issued_at = c.issued_at,
                "cached generation catalog ignored: it is not newer than the app's own catalog"
            );
            None
        }
        Ok((c, warnings)) => {
            for w in warnings {
                tracing::warn!("cached generation catalog: {w}");
            }
            Some(c)
        }
        Err(e) => {
            tracing::warn!("cached generation catalog ignored: {e}");
            None
        }
    }
}

/// Deletes the cached catalog (its signature and the app version that cached it go with it).
fn drop_cache(config: &Path) {
    let dir = cache_dir(config);
    let _ = std::fs::remove_file(dir.join("catalog.json"));
    let _ = std::fs::remove_file(dir.join("catalog.json.sig"));
    let mut st = state(config);
    st.app_version = super::APP_VERSION.into();
    save_state(config, &st);
}

/// What a refresh did.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Refreshed {
    /// `disabled`, `notDue`, `noSource`, `updated`, `unchanged` or `rejected`.
    pub status: String,
    pub message: String,
    /// Entries left out of an accepted catalog, with why.
    pub warnings: Vec<String>,
    pub models: usize,
}

fn outcome(status: &str, message: impl Into<String>) -> Refreshed {
    Refreshed {
        status: status.into(),
        message: message.into(),
        warnings: vec![],
        models: super::current().models.len(),
    }
}

/// Reads a source: a local file (and `<file>.sig`) or a URL (and `<url>.sig`) fetched without any key or identity.
fn read_source(s: &Settings) -> Result<(String, Vec<u8>, String), String> {
    if !s.file.is_empty() {
        let p = Path::new(&s.file);
        let bytes = std::fs::read(p).map_err(|e| format!("{}: {e}", p.display()))?;
        let sig_path = PathBuf::from(format!("{}.sig", s.file));
        let sig = std::fs::read_to_string(&sig_path).map_err(|e| format!("{}: {e}", sig_path.display()))?;
        return Ok((s.file.clone(), bytes, sig));
    }
    let url = if s.url.is_empty() { DEFAULT_URL } else { s.url.as_str() };
    if url.is_empty() {
        return Err("no catalog address is set".into());
    }
    if !url_allowed(url) {
        return Err(format!("{url} is not an https address"));
    }
    let agent = crate::providers::download_agent();
    let get = |u: &str| -> Result<Vec<u8>, String> {
        use std::io::Read;
        let r = agent.get(u).call().map_err(|e| format!("{u}: {e}"))?;
        let mut b = Vec::new();
        r.into_reader().take(MAX_BYTES + 1).read_to_end(&mut b).map_err(|e| format!("{u}: {e}"))?;
        if b.len() as u64 > MAX_BYTES {
            return Err(format!("{u} is larger than {} MiB", MAX_BYTES >> 20));
        }
        Ok(b)
    };
    let bytes = get(url)?;
    let sig = String::from_utf8_lossy(&get(&format!("{url}.sig"))?).to_string();
    Ok((url.to_string(), bytes, sig))
}

/// Refreshes the catalog when the person turned refresh on and the last try is a day old, or always when `force`
/// (the person asked: `ove generate models --refresh`, or Settings). A catalog that does not verify or check keeps
/// the previous one in use and logs a warning.
pub fn refresh(config: &Path, now_ms: i64, force: bool) -> Refreshed {
    let s = settings(config);
    if !force && !s.refresh {
        return outcome("disabled", "catalog refresh is off (Settings → Generation)");
    }
    if s.file.is_empty() && s.url.is_empty() && DEFAULT_URL.is_empty() {
        return outcome("noSource", "no catalog address or file is set; the embedded catalog is in use");
    }
    let mut st = state(config);
    if !force && st.last_check_ms > 0 && now_ms - st.last_check_ms < REFRESH_EVERY_MS {
        return outcome("notDue", "the catalog was checked less than a day ago");
    }
    st.last_check_ms = now_ms;
    let cached = load_cached(config);
    let cached_bytes = std::fs::read(cache_dir(config).join("catalog.json")).ok().filter(|_| cached.is_some());
    let floor = cached.as_ref().map_or(0, |c| c.issued_at).max(super::embedded().issued_at);
    let res = read_source(&s).and_then(|(source, bytes, sig)| {
        if cached_bytes.as_deref() == Some(bytes.as_slice()) {
            return Err(UNCHANGED.to_string());
        }
        let (c, warnings) = accept(&bytes, &sig, &trusted_keys(&s))?;
        // No rollback: an older catalog, even one validly signed, never replaces a newer one.
        if c.issued_at <= floor {
            return Err(format!(
                "it was issued at {} and is not newer than the catalog in use (issued at {floor})",
                c.issued_at
            ));
        }
        let dir = cache_dir(config);
        std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
        std::fs::write(dir.join("catalog.json"), &bytes).map_err(|e| e.to_string())?;
        std::fs::write(dir.join("catalog.json.sig"), sig.trim()).map_err(|e| e.to_string())?;
        Ok((source, c, warnings))
    });
    match res {
        Ok((source, c, warnings)) => {
            for w in &warnings {
                tracing::warn!("generation catalog: {w}");
            }
            let n = c.models.len();
            super::set_current(c);
            st.last_result = "updated".into();
            st.source = source.clone();
            st.app_version = super::APP_VERSION.into();
            save_state(config, &st);
            Refreshed {
                status: "updated".into(),
                message: format!("catalog from {source}: {n} models"),
                warnings,
                models: n,
            }
        }
        Err(e) if e == UNCHANGED => {
            st.last_result = "unchanged".into();
            save_state(config, &st);
            outcome("unchanged", "the catalog has not changed")
        }
        Err(e) => {
            tracing::warn!("generation catalog not updated, the previous one stays in use: {e}");
            st.last_result = format!("rejected: {e}");
            save_state(config, &st);
            outcome("rejected", format!("the catalog was not used: {e}"))
        }
    }
}
