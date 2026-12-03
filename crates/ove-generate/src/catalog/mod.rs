//! The model catalog (extend-ai-generation-actions D1, D2): each model's provider, modes (with their endpoint, request
//! template and output pointer), limits, price rules, action tags and typed settings.
//!
//! The app ships a catalog embedded in the binary ([`EMBEDDED_JSON`]). A newer copy can replace it only when it is
//! signed by a trusted key ([`remote`]); [`init`] loads the verified cached copy at start without any network call,
//! so the app works offline with the embedded or cached catalog. A `fal:<endpoint>` id that is not listed is passed
//! through, so new fal models work without an update.

pub mod remote;
pub mod template;

use std::collections::BTreeMap;
use std::sync::{Arc, OnceLock, PoisonError, RwLock};

use serde::{Deserialize, Serialize};
use serde_json::Value;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Kind {
    Image,
    Video,
    Voice,
    Music,
    Sfx,
}

impl Kind {
    pub fn as_str(self) -> &'static str {
        match self {
            Kind::Image => "image",
            Kind::Video => "video",
            Kind::Voice => "voice",
            Kind::Music => "music",
            Kind::Sfx => "sfx",
        }
    }

    /// Item type of the clip it makes.
    pub fn item_type(self) -> &'static str {
        match self {
            Kind::Image => "image",
            Kind::Video => "video",
            _ => "audio",
        }
    }

    pub fn parse(s: &str) -> Option<Kind> {
        Some(match s {
            "image" => Kind::Image,
            "video" => Kind::Video,
            "voice" => Kind::Voice,
            "music" => Kind::Music,
            "sfx" => Kind::Sfx,
            _ => return None,
        })
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Provider {
    Fal,
    OpenAi,
    ElevenLabs,
    /// Stock photos and video (search and download; free with a key, no generation).
    Pexels,
}

impl Provider {
    pub const ALL: [Provider; 4] = [Provider::Fal, Provider::OpenAi, Provider::ElevenLabs, Provider::Pexels];

    pub fn id(self) -> &'static str {
        match self {
            Provider::Fal => "fal",
            Provider::OpenAi => "openai",
            Provider::ElevenLabs => "elevenlabs",
            Provider::Pexels => "pexels",
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Provider::Fal => "fal.ai",
            Provider::OpenAi => "OpenAI",
            Provider::ElevenLabs => "ElevenLabs",
            Provider::Pexels => "Pexels",
        }
    }

    /// Where people create a key.
    pub fn key_url(self) -> &'static str {
        match self {
            Provider::Fal => "https://fal.ai/dashboard/keys",
            Provider::OpenAi => "https://platform.openai.com/api-keys",
            Provider::ElevenLabs => "https://elevenlabs.io/app/settings/api-keys",
            Provider::Pexels => "https://www.pexels.com/api/",
        }
    }

    /// Where the person sees what the provider actually billed (the spend ledger holds estimates only).
    pub fn usage_url(self) -> &'static str {
        match self {
            Provider::Fal => "https://fal.ai/dashboard/usage-billing",
            Provider::OpenAi => "https://platform.openai.com/usage",
            Provider::ElevenLabs => "https://elevenlabs.io/app/usage",
            Provider::Pexels => "https://www.pexels.com/api/",
        }
    }

    /// What the app uses the provider for, for settings screens.
    pub fn used_for(self) -> &'static str {
        match self {
            Provider::Fal => "Images and video clips",
            Provider::OpenAi => "Images",
            Provider::ElevenLabs => "Voice-over, voice cloning, music and sound effects",
            Provider::Pexels => "Free stock photos and video",
        }
    }

    /// The domains the provider's key may be sent to (https only). A catalog endpoint outside them is rejected.
    pub fn api_domains(self) -> &'static [&'static str] {
        match self {
            Provider::Fal => crate::providers::fal::API_DOMAINS,
            Provider::OpenAi => &["api.openai.com"],
            Provider::ElevenLabs => &["api.elevenlabs.io"],
            Provider::Pexels => &["api.pexels.com"],
        }
    }

    pub fn parse(s: &str) -> Option<Provider> {
        Provider::ALL.into_iter().find(|p| p.id() == s.to_ascii_lowercase())
    }
}

/// What a price rule counts.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Per {
    /// Per generated image.
    Image,
    /// Per second of output.
    Second,
    /// Per 1000 characters of text.
    KiloChar,
    /// A fixed amount per request.
    Flat,
    /// Not known (a passed-through model).
    #[default]
    Unknown,
}

/// How a model is priced, for the estimate shown before spending (list prices; the provider's bill is what counts).
/// See [`crate::spend::estimate`].
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Price {
    pub per: Per,
    /// USD per unit; absent when unknown.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub usd: Option<f64>,
    /// USD per unit at a given output resolution (`720p`, `1080p`, …), replacing `usd`.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub by_resolution: BTreeMap<String, f64>,
    /// USD per unit when the model's audio is turned off.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub audio_off_usd: Option<f64>,
    /// USD per unit for a draft (see [`Draft`]).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub draft_usd: Option<f64>,
}

impl Price {
    pub fn new(per: Per, usd: f64) -> Price {
        Price { per, usd: Some(usd), ..Default::default() }
    }

    /// `$0.025/image`, `$0.4/s`, … (`?` when unknown).
    pub fn text(&self) -> String {
        let Some(usd) = self.usd else { return "?".into() };
        match self.per {
            Per::Image => format!("${usd}/image"),
            Per::Second => format!("${usd}/s"),
            Per::KiloChar => format!("${usd}/1k chars"),
            Per::Flat => format!("${usd} each"),
            Per::Unknown => "?".into(),
        }
    }
}

/// How a request uses its inputs.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum ModeKind {
    /// Prompt only.
    Text,
    /// A first frame (image to video).
    FirstFrame,
    /// A first and a last frame.
    FirstLast,
    /// Image, video or audio references addressed in the prompt.
    References,
    /// A source video to change (upscale, reframe, lip sync, edit, video to audio).
    SourceVideo,
    /// A source audio to change (dubbing, voice cleanup, voice changer).
    SourceAudio,
}

impl ModeKind {
    pub fn as_str(self) -> &'static str {
        match self {
            ModeKind::Text => "text",
            ModeKind::FirstFrame => "firstFrame",
            ModeKind::FirstLast => "firstLast",
            ModeKind::References => "references",
            ModeKind::SourceVideo => "sourceVideo",
            ModeKind::SourceAudio => "sourceAudio",
        }
    }
}

/// One way to call a model: the provider endpoint, the request template and where the result is.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Mode {
    pub mode: ModeKind,
    /// A path under the provider's API root (`fal-ai/flux/dev`, `v1/music`, `v1/text-to-speech/{voice}`), or an
    /// https URL on one of the provider's API domains.
    pub endpoint: String,
    /// The request body: JSON with placeholders ([`template`]).
    pub body: Value,
    /// Where the output is in the reply: a JSON pointer to its URL (`/video/url`), `base64:<pointer>` for inline
    /// data, or `body` when the reply is the file itself. Absent: the provider's usual places.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub output: Option<String>,
    /// Asynchronous jobs that are polled by id (dubbing): the status path, with `{id}`, and the download path.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub poll: Option<Poll>,
}

/// A provider job polled by its id (not fal's queue, which hands out its own URLs).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Poll {
    /// JSON pointer to the job id in the submit reply.
    pub id: String,
    /// Status path with `{id}`.
    pub status: String,
    /// JSON pointer to the status word in the status reply.
    pub state: String,
    /// Status words that mean done and failed.
    pub done: Vec<String>,
    pub failed: Vec<String>,
    /// Download path with `{id}` (and `{language}`).
    pub download: String,
}

/// Limits of a source input.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct SourceLimits {
    /// Longest source in seconds (0: no limit).
    pub max_seconds: f64,
    /// Largest short side in pixels (0: no limit); bigger sources are downscaled.
    pub max_short_side: u32,
    /// What the model accepts: `h264` (MP4), `aac` (M4A), `wav`, `png` or `jpeg`.
    pub encoding: String,
}

/// A cheaper draft and how to finish it.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Draft {
    pub resolution: String,
    /// `rerun` (same seed, the full resolution) or `upscale:<model id>`.
    pub enhance: String,
}

/// What a model accepts beyond the prompt.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Caps {
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub resolutions: Vec<String>,
    pub max_images: u32,
    pub max_videos: u32,
    pub max_audios: u32,
    /// How the provider names references in a prompt, with `{n}` for the number (`@image{n}`); absent: ours
    /// (`@Image1`) are sent as they are.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub ref_tag: Option<String>,
    /// First / last frames and references cannot be used together.
    pub frames_exclude_refs: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub source_video: Option<SourceLimits>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub source_audio: Option<SourceLimits>,
    /// The model's sound can be turned off (priced lower).
    pub audio_toggle: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub draft: Option<Draft>,
}

/// A typed setting the Generate panel shows as a form field; its value is the template variable `setting.<key>`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Setting {
    pub key: String,
    pub label: String,
    /// `number`, `integer`, `boolean`, `select` or `text`.
    #[serde(rename = "type")]
    pub ty: String,
    #[serde(default, skip_serializing_if = "Value::is_null")]
    pub default: Value,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub min: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub max: Option<f64>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub options: Vec<String>,
}

/// Action tags a catalog entry may carry (D2).
pub const ACTION_TAGS: &[&str] = &[
    "upscale",
    "reframe",
    "lipsync",
    "edit",
    "v2sfx",
    "v2music",
    "dub",
    "cleanup",
    "voicechange",
    "voiceclone",
    "transition",
];

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Model {
    /// Our id: `<provider>:<name>`.
    pub id: String,
    pub provider: Provider,
    pub kind: Kind,
    pub label: String,
    /// The provider's model / endpoint id.
    pub remote: String,
    /// For image-to-video: the provider endpoint that takes a first frame.
    #[serde(default)]
    pub remote_from_image: Option<String>,
    /// Allowed durations in seconds (video); empty = free choice within `max_seconds`.
    #[serde(default)]
    pub durations: Vec<f64>,
    #[serde(default)]
    pub max_seconds: f64,
    #[serde(default)]
    pub aspects: Vec<String>,
    #[serde(default)]
    pub price: Price,
    /// The default for its kind.
    #[serde(default)]
    pub default: bool,
    #[serde(default)]
    pub modes: Vec<Mode>,
    #[serde(default)]
    pub caps: Caps,
    /// Action tags ([`ACTION_TAGS`]).
    #[serde(default)]
    pub actions: Vec<String>,
    #[serde(default)]
    pub settings: Vec<Setting>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub min_app_version: Option<String>,
    /// When the prices were last checked (the catalog's date when absent).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub price_as_of: Option<String>,
}

impl Model {
    pub fn mode(&self, k: ModeKind) -> Option<&Mode> {
        self.modes.iter().find(|m| m.mode == k)
    }

    pub fn supports(&self, k: ModeKind) -> bool {
        self.mode(k).is_some()
    }

    pub fn has_action(&self, tag: &str) -> bool {
        self.actions.iter().any(|a| a == tag)
    }
}

fn m(id: &str, provider: Provider, kind: Kind, label: &str, remote: &str) -> Model {
    Model {
        id: id.into(),
        provider,
        kind,
        label: label.into(),
        remote: remote.into(),
        remote_from_image: None,
        durations: vec![],
        max_seconds: 0.0,
        aspects: vec![],
        price: Price::default(),
        default: false,
        modes: vec![],
        caps: Caps::default(),
        actions: vec![],
        settings: vec![],
        min_app_version: None,
        price_as_of: None,
    }
}

/// A whole catalog document.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Catalog {
    pub schema_version: u32,
    /// When the list prices were last checked.
    #[serde(default)]
    pub price_as_of: String,
    /// Our own prompt texts for actions (transition, reframe, …), tunable and translatable with the catalog.
    #[serde(default)]
    pub prompts: BTreeMap<String, String>,
    pub models: Vec<Model>,
}

/// The highest catalog format this app reads.
pub const SCHEMA_VERSION: u32 = 1;

/// The catalog compiled into the app.
pub const EMBEDDED_JSON: &str = include_str!("embedded.json");

/// Why an endpoint may not be used for `provider`, or `None` when it may: a plain path under the provider's API root
/// (no scheme, `..`, `//`, `@` or `\`), or an https URL on one of [`Provider::api_domains`].
pub fn endpoint_refusal(provider: Provider, endpoint: &str) -> Option<String> {
    if endpoint.contains("://") {
        let ok = ove_guard::endpoint::origin(endpoint)
            .is_some_and(|o| o.scheme == "https" && provider.api_domains().iter().any(|d| o.host_within(d)));
        return (!ok).then(|| {
            format!("{endpoint} is not on {}'s API domains ({})", provider.label(), provider.api_domains().join(", "))
        });
    }
    let plain = !endpoint.is_empty()
        && !endpoint.starts_with('/')
        && !endpoint.contains("..")
        && !endpoint.contains("//")
        && endpoint.chars().all(|c| c.is_ascii_alphanumeric() || matches!(c, '/' | '-' | '_' | '.' | '{' | '}'));
    (!plain).then(|| format!("{endpoint:?} is not a plain path under {}'s API", provider.label()))
}

/// `a.b.c` numbers (a pre-release suffix is ignored), for `minAppVersion`.
fn version(v: &str) -> Vec<u64> {
    v.split(['-', '+']).next().unwrap_or("").split('.').map(|p| p.parse().unwrap_or(0)).collect()
}

/// This app's version.
pub const APP_VERSION: &str = env!("CARGO_PKG_VERSION");

/// Whether an entry needs a newer app.
pub fn needs_newer_app(min: &str) -> bool {
    version(min) > version(APP_VERSION)
}

/// Why an entry cannot be used, or `None`.
fn entry_refusal(m: &Model) -> Option<String> {
    let prefix = format!("{}:", m.provider.id());
    if !m.id.starts_with(&prefix) || m.id.len() == prefix.len() {
        return Some(format!("its id must start with {prefix}"));
    }
    if m.provider == Provider::Pexels {
        return Some("Pexels has stock media, not models".into());
    }
    if m.modes.is_empty() {
        return Some("it has no modes".into());
    }
    if let Some(min) = m.min_app_version.as_deref().filter(|v| needs_newer_app(v)) {
        return Some(format!("it needs app version {min} or later"));
    }
    if let Some(e) = m.actions.iter().find(|a| !ACTION_TAGS.contains(&a.as_str())) {
        return Some(format!("unknown action tag {e}"));
    }
    for mode in &m.modes {
        if let Some(why) = endpoint_refusal(m.provider, &mode.endpoint) {
            return Some(why);
        }
        if let Some(p) = &mode.poll
            && let Some(why) =
                endpoint_refusal(m.provider, &p.status).or_else(|| endpoint_refusal(m.provider, &p.download))
        {
            return Some(why);
        }
    }
    None
}

impl Catalog {
    /// Parses and checks a catalog document. A document whose schema version is above [`SCHEMA_VERSION`] or that
    /// does not parse is refused; entries that cannot be used (an endpoint off the provider's domains, a newer app
    /// needed, a duplicate id, …) are left out, each with a warning, and the others load.
    pub fn parse(bytes: &[u8]) -> Result<(Catalog, Vec<String>), String> {
        let raw: Value = serde_json::from_slice(bytes).map_err(|e| format!("the catalog does not parse: {e}"))?;
        let schema = raw.get("schemaVersion").and_then(Value::as_u64).ok_or("the catalog has no schemaVersion")?;
        if schema > u64::from(SCHEMA_VERSION) {
            return Err(format!("the catalog's schema version {schema} is newer than this app reads ({SCHEMA_VERSION})"));
        }
        let mut warnings = Vec::new();
        let mut models: Vec<Model> = Vec::new();
        for (n, entry) in raw.get("models").and_then(Value::as_array).ok_or("the catalog has no models")?.iter().enumerate()
        {
            let id = entry.get("id").and_then(Value::as_str).unwrap_or("?").to_string();
            match serde_json::from_value::<Model>(entry.clone()) {
                Err(e) => warnings.push(format!("model {n} ({id}) left out: {e}")),
                Ok(m) => match entry_refusal(&m) {
                    Some(why) => warnings.push(format!("model {id} left out: {why}")),
                    None if models.iter().any(|x| x.id == m.id) => {
                        warnings.push(format!("model {id} left out: the id is listed twice"));
                    }
                    None => models.push(m),
                },
            }
        }
        let price_as_of = raw.get("priceAsOf").and_then(Value::as_str).unwrap_or_default().to_string();
        let prompts = raw
            .get("prompts")
            .and_then(|p| serde_json::from_value::<BTreeMap<String, String>>(p.clone()).ok())
            .unwrap_or_default();
        for m in &mut models {
            if m.price_as_of.is_none() && !price_as_of.is_empty() {
                m.price_as_of = Some(price_as_of.clone());
            }
        }
        Ok((Catalog { schema_version: schema as u32, price_as_of, prompts, models }, warnings))
    }

    /// The model `id`.
    pub fn model(&self, id: &str) -> Option<&Model> {
        self.models.iter().find(|m| m.id == id)
    }

    /// One of our prompt texts (`transition`, `reframe`, `upscale`).
    pub fn prompt(&self, key: &str) -> String {
        self.prompts.get(key).cloned().unwrap_or_default()
    }
}

/// The embedded catalog, parsed once.
pub fn embedded() -> Arc<Catalog> {
    static EMBEDDED: OnceLock<Arc<Catalog>> = OnceLock::new();
    EMBEDDED
        .get_or_init(|| match Catalog::parse(EMBEDDED_JSON.as_bytes()) {
            Ok((c, warnings)) => {
                for w in warnings {
                    tracing::error!("embedded generation catalog: {w}");
                }
                Arc::new(c)
            }
            Err(e) => {
                tracing::error!("embedded generation catalog: {e}");
                Arc::new(Catalog { schema_version: SCHEMA_VERSION, ..Default::default() })
            }
        })
        .clone()
}

fn slot() -> &'static RwLock<Option<Arc<Catalog>>> {
    static CURRENT: RwLock<Option<Arc<Catalog>>> = RwLock::new(None);
    &CURRENT
}

/// The catalog in use: a verified newer copy once one was loaded ([`init`], [`remote::refresh`]), else the embedded
/// one.
pub fn current() -> Arc<Catalog> {
    slot().read().unwrap_or_else(PoisonError::into_inner).clone().unwrap_or_else(embedded)
}

/// Replaces the catalog in use (only with a verified, checked catalog).
pub(crate) fn set_current(c: Catalog) {
    *slot().write().unwrap_or_else(PoisonError::into_inner) = Some(Arc::new(c));
}

/// Goes back to the embedded catalog (tests, and when the person removes a trusted key).
pub fn reset() {
    *slot().write().unwrap_or_else(PoisonError::into_inner) = None;
}

/// Loads the verified cached catalog from the configuration folder, if there is one (no network). Call once at start.
pub fn init(config: Option<&std::path::Path>) {
    if let Some(dir) = config
        && let Some(c) = remote::load_cached(dir)
    {
        set_current(c);
    }
}

/// The listed models.
pub fn models() -> Vec<Model> {
    current().models.clone()
}

/// A model by our id, or a passed-through `fal:<endpoint>` for `kind`.
pub fn find(id: Option<&str>, kind: Kind) -> Result<Model, String> {
    let all = models();
    match id {
        None => all
            .into_iter()
            .find(|m| m.kind == kind && m.default)
            .ok_or_else(|| format!("no default {} model", kind.as_str())),
        Some(q) => {
            if let Some(found) = all.iter().find(|m| m.id == q || m.remote == q) {
                if found.kind != kind {
                    return Err(format!("{q} makes {}, not {}", found.kind.as_str(), kind.as_str()));
                }
                return Ok(found.clone());
            }
            match q.strip_prefix("fal:") {
                Some(endpoint)
                    if matches!(kind, Kind::Image | Kind::Video)
                        && endpoint.contains('/')
                        && endpoint_refusal(Provider::Fal, endpoint).is_none() =>
                {
                    Ok(Model { max_seconds: 30.0, ..passthrough(q, kind, endpoint) })
                }
                _ => Err(format!(
                    "unknown model {q} (`ove generate models` lists them; any fal endpoint works as fal:<owner>/<model>)"
                )),
            }
        }
    }
}

/// A fal endpoint that is not listed: the usual fal fields, one text and one first-frame / reference mode.
fn passthrough(id: &str, kind: Kind, endpoint: &str) -> Model {
    let mut body = serde_json::json!({"prompt": "{prompt}", "seed": "{seed}", "negative_prompt": "{negative}"});
    if kind == Kind::Video {
        body["duration"] = serde_json::json!({"$var": "duration", "default": 5, "round": true, "format": "{}"});
    }
    body["aspect_ratio"] = "{aspect}".into();
    let mut with_image = body.clone();
    with_image["image_url"] = if kind == Kind::Video { "{firstFrame}" } else { "{image1}" }.into();
    let second = if kind == Kind::Video { ModeKind::FirstFrame } else { ModeKind::References };
    Model {
        modes: vec![
            Mode { mode: ModeKind::Text, endpoint: endpoint.into(), body, output: None, poll: None },
            Mode { mode: second, endpoint: endpoint.into(), body: with_image, output: None, poll: None },
        ],
        caps: Caps { max_images: 1, ..Default::default() },
        ..m(id, Provider::Fal, kind, endpoint, endpoint)
    }
}

/// Estimated cost in USD for a request, when the model's price is known.
pub fn estimate(model: &Model, seconds: f64, chars: usize, count: u32) -> Option<f64> {
    crate::spend::estimate(
        &model.price,
        &crate::spend::Units { seconds, chars, count, ..Default::default() },
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_embedded_catalog_loads_without_warnings() {
        let (c, warnings) = Catalog::parse(EMBEDDED_JSON.as_bytes()).unwrap();
        assert!(warnings.is_empty(), "{warnings:?}");
        assert_eq!(c.schema_version, SCHEMA_VERSION);
        for k in [Kind::Image, Kind::Video, Kind::Voice, Kind::Music, Kind::Sfx] {
            assert_eq!(c.models.iter().filter(|m| m.kind == k && m.default).count(), 1, "{k:?}");
        }
        assert!(c.models.iter().all(|m| m.price_as_of.is_some()));
    }

    #[test]
    fn endpoints_stay_on_the_providers_domains() {
        assert!(endpoint_refusal(Provider::Fal, "fal-ai/flux/dev").is_none());
        assert!(endpoint_refusal(Provider::Fal, "https://queue.fal.run/fal-ai/x").is_none());
        assert!(endpoint_refusal(Provider::Fal, "https://rest.alpha.fal.ai/storage").is_none());
        assert!(endpoint_refusal(Provider::ElevenLabs, "v1/text-to-speech/{voice}").is_none());
        for bad in [
            "https://evil.example/fal-ai/x",
            "http://queue.fal.run/x",
            "https://fal.run.evil.example/x",
            "https://user@fal.run/x",
            "/etc/passwd",
            "../x",
            "a//b",
            "a?b=c",
            "",
        ] {
            assert!(endpoint_refusal(Provider::Fal, bad).is_some(), "{bad}");
        }
        assert!(endpoint_refusal(Provider::OpenAi, "https://fal.run/x").is_some());
    }

    #[test]
    fn versions_compare_by_number() {
        assert!(needs_newer_app("999.0.0"));
        assert!(!needs_newer_app("0.0.1"));
        assert!(!needs_newer_app(APP_VERSION));
    }
}
