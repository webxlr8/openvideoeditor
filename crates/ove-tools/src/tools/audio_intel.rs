//! Audio intelligence tools (add-audio-intelligence): `sync_items` aligns recordings by timecode or sound, as one
//! revision or a dry run. They need the `media` feature (sound sync decodes audio).

use crate::ctx::ToolCtx;
use crate::fail::Fail;
use crate::receipt::Receipt;
use crate::spec::Args;

#[cfg(not(feature = "media"))]
const NO_MEDIA: &str = "this build of ove cannot read media; build it with `--features media`";

#[cfg(not(feature = "media"))]
pub fn sync_items(_: &mut dyn ToolCtx, _: &Args) -> Result<Receipt, Fail> {
    Err(Fail::new("media.unavailable", NO_MEDIA))
}

#[cfg(feature = "media")]
pub(crate) use imp::bundle_audio;
#[cfg(feature = "media")]
pub use imp::sync_items;

#[cfg(feature = "media")]
pub use bake_imp::{BakeStats, bake_denoise, clean_for_export, wet_path};

/// Speech clean-up bake (design D8): the media's sound through DeepFilterNet3, delay-compensated, written once to
/// `cache/audio/<contentId>_dfn3.flac`.
#[cfg(feature = "media")]
mod bake_imp {
    use std::path::{Path, PathBuf};

    use ove_analyze::denoise::{self, DF_BINS, DF_ORDER, EMB, ERB_BANDS, Model};
    use ove_models::infer::{Session, Tensor};

    use super::*;

    /// Where a media file's cleaned sound is cached (the mixer reads it from there).
    pub fn wet_path(bundle: &Path, content_id: &str) -> PathBuf {
        ove_render::audio::clean_sound_path(bundle, content_id)
    }

    /// What one bake measured.
    #[derive(Debug, Clone, Copy, PartialEq)]
    pub struct BakeStats {
        /// Seconds of sound cleaned.
        pub seconds: f64,
        /// Wall-clock seconds the model and signal processing took (decode and file writing not included).
        pub compute_seconds: f64,
    }

    struct Dfn3 {
        enc: Box<dyn Session>,
        erb: Box<dyn Session>,
        df: Box<dyn Session>,
    }

    fn named(out: Vec<Tensor>, names: &[&str]) -> Result<Vec<Vec<f32>>, ove_analyze::Error> {
        names
            .iter()
            .enumerate()
            .map(|(i, n)| {
                out.iter()
                    .find(|t| t.name == *n)
                    .or_else(|| out.get(i))
                    .and_then(|t| t.as_f32())
                    .map(<[f32]>::to_vec)
                    .ok_or_else(|| ove_analyze::Error::Invalid(format!("the denoise model gave no {n}")))
            })
            .collect()
    }

    fn infer_err(e: ove_models::ModelError) -> ove_analyze::Error {
        ove_analyze::Error::Invalid(e.to_string())
    }

    impl Model for Dfn3 {
        fn encode(&mut self, t: usize, feat_erb: &[f32], feat_spec: &[f32]) -> ove_analyze::Result<Vec<Vec<f32>>> {
            let out = self
                .enc
                .run(&[
                    Tensor::f32("feat_erb", &[1, 1, t, ERB_BANDS], feat_erb.to_vec()),
                    Tensor::f32("feat_spec", &[1, 2, t, DF_BINS], feat_spec.to_vec()),
                ])
                .map_err(infer_err)?;
            named(out, &["e0", "e1", "e2", "e3", "emb", "c0"])
        }

        fn erb_gains(&mut self, t: usize, enc: &[Vec<f32>]) -> ove_analyze::Result<Vec<f32>> {
            let input = |name: &str, i: usize, shape: &[usize]| Tensor::f32(name, shape, enc[i].clone());
            let out = self
                .erb
                .run(&[
                    input("emb", 4, &[1, t, EMB]),
                    input("e3", 3, &[1, 64, t, 8]),
                    input("e2", 2, &[1, 64, t, 8]),
                    input("e1", 1, &[1, 64, t, 16]),
                    input("e0", 0, &[1, 64, t, 32]),
                ])
                .map_err(infer_err)?;
            Ok(named(out, &["m"])?.remove(0))
        }

        fn df_coefs(&mut self, t: usize, enc: &[Vec<f32>]) -> ove_analyze::Result<Vec<f32>> {
            let out = self
                .df
                .run(&[
                    Tensor::f32("emb", &[1, t, EMB], enc[4].clone()),
                    Tensor::f32("c0", &[1, 64, t, DF_BINS], enc[5].clone()),
                ])
                .map_err(infer_err)?;
            let c = named(out, &["coefs"])?.remove(0);
            if c.len() != t * DF_BINS * DF_ORDER * 2 {
                return Err(ove_analyze::Error::Invalid(format!("unexpected deep-filter output size {}", c.len())));
            }
            Ok(c)
        }
    }

    /// The installed model graphs (downloaded on first use from their pinned location; 8.6 MB, below the consent
    /// limit).
    fn load_model(progress: &mut dyn FnMut(f64) -> bool) -> Result<Dfn3, Fail> {
        let store = crate::tools::models::open_store()?;
        // The models run in the shared model worker (add-model-runtime D5); the runtime is checked here so a missing
        // one is reported before anything downloads or starts.
        ove_models::runtime::library_path(&store)?;
        let cancel = std::sync::atomic::AtomicBool::new(false);
        let paths = match store.ensure_installed(
            ove_models::manifest::DFN3_ID,
            ove_models::Origin::Feature,
            &mut |p| {
                if p.total > 0 && !progress(0.05 * p.done as f64 / p.total as f64) {
                    cancel.store(true, std::sync::atomic::Ordering::Relaxed);
                }
            },
            &cancel,
        )? {
            ove_models::Ensure::Ready(p) => p,
            ove_models::Ensure::NeedsConsent(n) => return Err(Fail::new("model.consent", n.message)),
        };
        let file = |name: &str| {
            paths
                .iter()
                .find(|p| p.file_name().is_some_and(|f| f == name))
                .cloned()
                .ok_or_else(|| Fail::new("model.unknown", format!("the denoise model has no {name}")))
        };
        let session = crate::tools::models::worker_session;
        Ok(Dfn3 {
            enc: session(&file("enc.onnx")?),
            erb: session(&file("erb_dec.onnx")?),
            df: session(&file("df_dec.onnx")?),
        })
    }

    /// Mono 48 kHz samples of a file (all channels summed by the resampler).
    pub(crate) fn decode_mono(path: &Path) -> Result<Vec<f32>, Fail> {
        use ove_media::{AudioDecoder, AudioOutputSpec, SampleFormat, Samples};
        ove_media::init();
        let unreadable = |e: ove_media::MediaError| Fail::new("media.unreadable", format!("{}: {e}", path.display()));
        let spec = AudioOutputSpec { sample_rate: denoise::RATE, channels: 1, format: SampleFormat::F32 };
        let mut dec = AudioDecoder::open(path, spec).map_err(unreadable)?;
        let mut x = Vec::new();
        while let Some(c) = dec.next_chunk().map_err(unreadable)? {
            if let Samples::F32(s) = c.samples {
                x.extend_from_slice(&s);
            }
        }
        Ok(x)
    }

    /// Cleans the sound of `source` and writes it to `out` (FLAC, 24-bit, mono 48 kHz), through a part file.
    /// `progress` gets the fraction done and returns false to cancel (then `Ok(None)` and nothing is written).
    pub fn bake_denoise(
        source: &Path,
        out: &Path,
        progress: &mut dyn FnMut(f64) -> bool,
    ) -> Result<Option<BakeStats>, Fail> {
        let x = decode_mono(source)?;
        let mut model = load_model(progress)?;
        let t0 = std::time::Instant::now();
        let clean = denoise::enhance(&x, &mut model, &mut |f| progress(0.05 + 0.85 * f))
            .map_err(|e| Fail::new("denoise.failed", format!("{}: {e}", source.display())))?;
        let Some(clean) = clean else { return Ok(None) };
        let compute_seconds = t0.elapsed().as_secs_f64();
        let dir = out.parent().ok_or_else(|| Fail::new("internal", "no cache folder"))?;
        std::fs::create_dir_all(dir).map_err(|e| Fail::new("io", e.to_string()))?;
        let seconds = clean.len() as f64 / denoise::RATE as f64;
        // Our own FLAC writer: the app's LGPL FFmpeg build decodes FLAC but cannot encode it. The part file is this
        // process's own: the app and an export worker may clean the same file at once.
        let part = out.with_extension(format!("flac.{}.part", std::process::id()));
        let written = (|| -> std::io::Result<()> {
            let mut f = std::io::BufWriter::new(std::fs::File::create(&part)?);
            ove_analyze::flac::write(&mut f, &clean, 1, denoise::RATE)?;
            std::io::Write::flush(&mut f)?;
            drop(f);
            match std::fs::rename(&part, out) {
                // Another process finished the same copy first (and it may be open for playback).
                Err(_) if out.is_file() => std::fs::remove_file(&part),
                r => r,
            }
        })();
        if let Err(e) = written {
            let _ = std::fs::remove_file(&part);
            return Err(Fail::new("denoise.failed", format!("could not write {}: {e}", out.display())));
        }
        progress(1.0);
        Ok(Some(BakeStats { seconds, compute_seconds }))
    }

    /// Makes the cleaned copies an export of `doc` with `settings` needs before it renders (design D9): every
    /// audible item in the export's range with a denoise amount and no cleaned copy. `progress` gets the fraction
    /// done and what is being cleaned, and returns false to cancel (then `export.cancelled`). A copy that cannot be
    /// made fails with `export.denoise`, naming the item, unless the settings allow unprocessed sound: then the item
    /// is skipped, and the export lists it as unprocessed.
    pub fn clean_for_export(
        doc: &ove_core::Document,
        bundle: &Path,
        settings: &ove_render::ExportSettings,
        progress: &mut dyn FnMut(f64, &str) -> bool,
    ) -> Result<(), Fail> {
        // Settings the export refuses anyway are left to it, with its own message.
        let Ok(p) = ove_render::export::prepare(doc, Some(bundle), settings) else { return Ok(()) };
        if p.plan.audio.is_none() {
            return Ok(());
        }
        let missing = ove_render::audio::uncleaned(doc, Some(bundle), p.start, p.end);
        let mut todo: Vec<(PathBuf, Vec<&ove_render::audio::Uncleaned>)> = Vec::new();
        for u in &missing {
            let Some(clean) = &u.clean else {
                if settings.allow_unprocessed {
                    continue;
                }
                return Err(unprocessed(
                    doc,
                    u,
                    "its media file has not been identified yet (open the project in the app once)",
                ));
            };
            match todo.iter_mut().find(|(c, _)| c == clean) {
                Some((_, items)) => items.push(u),
                None => todo.push((clean.clone(), vec![u])),
            }
        }
        let n = todo.len().max(1) as f64;
        for (k, (clean, items)) in todo.iter().enumerate() {
            let u = items[0];
            let Some(source) = ove_render::sources::media_path(doc, Some(bundle), &u.media_id) else { continue };
            let name = file_name(doc, u);
            let step = format!("Cleaning the sound of {name}");
            if !progress(k as f64 / n, &step) {
                return Err(Fail::new("export.cancelled", "the export was cancelled"));
            }
            match bake_denoise(&source, clean, &mut |f| progress((k as f64 + f) / n, &step)) {
                Ok(Some(_)) => {}
                Ok(None) => return Err(Fail::new("export.cancelled", "the export was cancelled")),
                Err(e) if settings.allow_unprocessed => {
                    tracing::warn!(item = %u.item, error = %e.message, "exporting the original sound");
                }
                Err(e) => return Err(unprocessed(doc, u, &e.message)),
            }
        }
        Ok(())
    }

    fn file_name(doc: &ove_core::Document, u: &ove_render::audio::Uncleaned) -> String {
        doc.project.media.get(&u.media_id).and_then(|m| m.file_name()).unwrap_or(&u.media_id).to_string()
    }

    fn unprocessed(doc: &ove_core::Document, u: &ove_render::audio::Uncleaned, why: &str) -> Fail {
        Fail::new(
            "export.denoise",
            format!(
                "the sound of item {} (“{}”) could not be cleaned: {why}; export again with unprocessed sound allowed \
                 (--allow-unprocessed) to use its original sound",
                u.item,
                file_name(doc, u)
            ),
        )
        .details(serde_json::json!({"item": u.item, "mediaId": u.media_id}))
    }
}

#[cfg(not(feature = "media"))]
pub fn detect_beats(_: &mut dyn ToolCtx, _: &Args) -> Result<Receipt, Fail> {
    Err(Fail::new("media.unavailable", NO_MEDIA))
}

#[cfg(feature = "media")]
pub use beats_imp::{MediaBeats, detect_beats, media_beats};

#[cfg(feature = "media")]
mod beats_imp {
    use std::path::{Path, PathBuf};

    use ove_analyze::beats::{self, Activations, BeatAnalysis, MELS, MODEL_ID, PINS};
    use ove_models::infer::Tensor;
    use serde_json::{Value, json};
    use sha2::{Digest, Sha256};

    use super::*;

    /// The model files in the store, when both are present with their pinned size and hash.
    fn model_files(root: &Path) -> Option<Vec<PathBuf>> {
        PINS.iter()
            .map(|pin| {
                let p = root.join(MODEL_ID).join(pin.name);
                let bytes = std::fs::read(&p).ok()?;
                let ok = bytes.len() as u64 == pin.bytes && format!("{:x}", Sha256::digest(&bytes)) == pin.sha256;
                ok.then_some(p)
            })
            .collect()
    }

    fn output(out: &[Tensor], index: usize, what: &str) -> Result<Vec<f32>, Fail> {
        out.iter()
            .find(|t| t.name == what)
            .or_else(|| out.get(index))
            .and_then(|t| t.as_f32())
            .map(<[f32]>::to_vec)
            .ok_or_else(|| Fail::new("model.inference", format!("the beat model gave no {what}")))
    }

    fn infer(path: &Path, files: &[PathBuf]) -> Result<BeatAnalysis, Fail> {
        use ove_media::{AudioDecoder, AudioOutputSpec, SampleFormat, Samples};
        // Both graphs run in the shared model worker (add-model-runtime D5), not in this process.
        let store = crate::tools::models::open_store()?;
        ove_models::runtime::library_path(&store)?;
        let mut front = crate::tools::models::worker_session(&files[0]);
        let mut net = crate::tools::models::worker_session(&files[1]);
        ove_media::init();
        let spec = AudioOutputSpec { sample_rate: beats::MODEL_RATE, channels: 1, format: SampleFormat::F32 };
        let unreadable = |e: ove_media::MediaError| Fail::new("media.unreadable", e.to_string());
        let mut dec = AudioDecoder::open(path, spec).map_err(unreadable)?;
        let mut samples = Vec::new();
        while let Some(c) = dec.next_chunk().map_err(unreadable)? {
            if let Samples::F32(s) = c.samples {
                samples.extend_from_slice(&s);
            }
        }
        let mut run_front = |seg: &[f32]| -> Result<Vec<f32>, Fail> {
            let out = front.run(&[Tensor::f32("samples", &[1, seg.len()], seg.to_vec())])?;
            output(&out, 0, "spect")
        };
        let mut run_net = |chunk: &[f32], frames: usize| -> Result<Activations, Fail> {
            let out = net.run(&[Tensor::f32("spect", &[1, frames, MELS], chunk.to_vec())])?;
            Ok(Activations { beat: output(&out, 0, "beat")?, downbeat: output(&out, 1, "downbeat")? })
        };
        let act = beats::run_pipeline(&samples, &mut run_front, &mut run_net)?;
        let (b, d) = beats::pick(&act);
        Ok(beats::analyse(&b, &d, MODEL_ID))
    }

    fn within(v: &[f64], from: Option<f64>, to: Option<f64>) -> Vec<f64> {
        v.iter().copied().filter(|t| from.is_none_or(|f| *t >= f) && to.is_none_or(|e| *t <= e)).collect()
    }

    fn not_installed(root: &Path) -> Receipt {
        let bytes: u64 = PINS.iter().map(|p| p.bytes).sum();
        let folder = root.join(MODEL_ID);
        let files: Vec<Value> =
            PINS.iter().map(|p| json!({"name": p.name, "bytes": p.bytes, "sha256": p.sha256})).collect();
        let v = json!({"status": "modelNotInstalled", "model": MODEL_ID, "bytes": bytes,
            "folder": folder.display().to_string(), "files": files});
        let text = format!(
            "the beat model is not installed ({:.1} MB); nothing was downloaded. Its files go in {} (see tools/notices/beat-this.md)",
            bytes as f64 / 1e6,
            folder.display()
        );
        Receipt::new(v, text)
    }

    /// A media file's beats: from the cache, else from the installed model (and then cached).
    pub enum MediaBeats {
        Ready {
            analysis: BeatAnalysis,
            cached: bool,
        },
        /// The model files are not in `<root>/beat-this-small/`.
        NotInstalled {
            root: PathBuf,
        },
    }

    /// The beats of media `media` of `doc`. Never downloads.
    pub fn media_beats(doc: &ove_core::Document, bundle: &Path, media: &str) -> Result<MediaBeats, Fail> {
        let path = crate::tools::media::media_file(doc, bundle, media)?;
        let key = crate::tools::transcript::content_id(doc, media).or_else(|| {
            path.is_file()
                .then(|| ove_store::media::identity_fields(&path))
                .and_then(|f| f.get("contentId")?.as_str().map(str::to_string))
        });
        if let Some(c) = key.as_deref().and_then(|k| beats::load(bundle, k)) {
            return Ok(MediaBeats::Ready { analysis: c, cached: true });
        }
        let root = ove_models::default_root()
            .ok_or_else(|| Fail::new("model.store", "could not find the app data folder (set OVE_MODELS_DIR)"))?;
        let Some(files) = model_files(&root) else { return Ok(MediaBeats::NotInstalled { root }) };
        if !path.is_file() {
            return Err(Fail::new("media.offline", format!("{} is offline", path.display())));
        }
        let r = infer(&path, &files)?;
        if let Some(k) = &key {
            let _ = beats::store(bundle, k, &r);
        }
        Ok(MediaBeats::Ready { analysis: r, cached: false })
    }

    /// `detect_beats`: beats, downbeats, bars, meter and tempo of a media file or an item, from the cache or the
    /// local beat model. Never downloads.
    pub fn detect_beats(ctx: &mut dyn ToolCtx, a: &Args) -> Result<Receipt, Fail> {
        let q = a.req_str("target")?.to_string();
        let (from, to) = (a.f64("from"), a.f64("to"));
        let bundle = ctx.bundle(a.project())?;
        let (doc, bundle, _) = crate::ctx::snapshot(ctx, &bundle)?;
        let item = doc.item(&q).cloned();
        let media = match &item {
            Some(i) => i
                .media_id()
                .filter(|_| matches!(i.kind.as_str(), "audio" | "video"))
                .map(str::to_string)
                .ok_or_else(|| Fail::new("item.noSound", format!("item {q} has no sound")))?,
            None => crate::tools::media::find_media(&doc, &bundle, &q)?,
        };
        let (analysis, was_cached) = match media_beats(&doc, &bundle, &media)? {
            MediaBeats::Ready { analysis, cached } => (analysis, cached),
            MediaBeats::NotInstalled { root } => return Ok(not_installed(&root)),
        };
        let (sf, st) = if item.is_some() { (None, None) } else { (from, to) };
        let mut v = json!({
            "status": "ready",
            "media": media,
            "model": analysis.model,
            "cached": was_cached,
            "meter": analysis.meter,
            "bpm": analysis.bpm,
            "beats": within(&analysis.beats, sf, st),
            "downbeats": within(&analysis.downbeats, sf, st),
            "bars": analysis.bars,
            "tempo": analysis.tempo,
        });
        let mut text = format!(
            "{} beats, {} downbeats{}{}",
            analysis.beats.len(),
            analysis.downbeats.len(),
            analysis.meter.map(|m| format!(", {m} beats per bar")).unwrap_or_default(),
            analysis.bpm.map(|b| format!(", {b} BPM")).unwrap_or_default()
        );
        if let Some(i) = &item {
            let speed = i.fields.get("playbackSpeed").and_then(Value::as_f64).unwrap_or(1.0).max(0.01);
            let tb = within(&beats::to_timeline(i, &analysis.beats), from, to);
            let td = within(&beats::to_timeline(i, &analysis.downbeats), from, to);
            v["item"] = json!(i.id);
            v["timelineBeats"] = json!(tb);
            v["timelineDownbeats"] = json!(td);
            v["timelineBpm"] = json!(analysis.bpm.map(|b| (b * speed * 100.0).round() / 100.0));
            text = format!("{text}; {} beats on the timeline for item {}", tb.len(), i.id);
        }
        Ok(Receipt::new(v, text))
    }
}

/// What every denoise receipt says: how the amount takes effect (add-audio-intelligence D8, D9).
pub const DENOISE_NOTE: &str = "the cleaned sound is made once per media file in the background (the app, or the export before it renders); until it is ready, playback uses the original sound";

/// `denoise_audio`: sets the denoise amount (0–100) of video and audio items, or clears it with `off`, as one
/// revision.
pub fn denoise_audio(ctx: &mut dyn ToolCtx, a: &Args) -> Result<Receipt, Fail> {
    use serde_json::{Value, json};
    let off = a.bool("off");
    let amount = match (a.f64("amount"), off) {
        (_, true) => 0.0,
        (Some(v), false) if (0.0..=100.0).contains(&v) => v,
        (Some(v), false) => return Err(Fail::new("argument.invalid", format!("`amount` must be 0–100, got {v}"))),
        (None, false) => return Err(Fail::new("argument.missing", "denoise_audio needs `amount` (0–100) or `off`")),
    };
    let bundle = ctx.bundle(a.project())?;
    crate::ctx::edit(ctx, &bundle, |w| {
        let doc = w.doc().clone();
        let ids = item_names(&doc, a, "items")?;
        let mut ops = Vec::new();
        for id in &ids {
            let item = doc.item(id).ok_or_else(|| Fail::new("item.unknown", format!("no item {id}")))?;
            if !matches!(item.kind.as_str(), "video" | "audio") {
                return Err(Fail::new(
                    "item.noSound",
                    format!("item {id} is a {} item, not video or audio", item.kind),
                ));
            }
            if amount == 0.0 {
                ops.push(ove_core::Op::UnsetItemFields { id: id.clone(), fields: vec!["denoise".into()] });
            } else {
                let mut set = serde_json::Map::new();
                set.insert("denoise".into(), Value::from(amount));
                ops.push(ove_core::Op::UpdateItem { id: id.clone(), set });
            }
        }
        let what = if amount == 0.0 { "off".to_string() } else { format!("{amount}") };
        let rev = w.apply(ops, format!("denoise {what} on {}", crate::fail::plural(ids.len(), "item")))?;
        let v = json!({"rev": rev, "items": ids, "amount": amount, "applied": true, "note": DENOISE_NOTE});
        let text = format!(
            "rev {rev}: denoise {what} on {}{}; {DENOISE_NOTE}",
            crate::fail::plural(ids.len(), "item"),
            crate::ctx::via(w)
        );
        Ok(Receipt::new(v, text))
    })
}

/// Item ids named directly or through a track (id or name, any case), from a JSON list or a comma-separated string.
pub fn item_names(doc: &ove_core::model::Document, a: &Args, k: &str) -> Result<Vec<String>, Fail> {
    let list = crate::tools::audio::names(a, k)?;
    let mut out = Vec::new();
    for n in list {
        if doc.item(&n).is_some() {
            out.push(n);
        } else if let Some(t) = doc.project.tracks.iter().find(|t| t.id == n || t.name.eq_ignore_ascii_case(&n)) {
            out.extend(doc.items_on_track(&t.id).iter().map(|i| i.id.clone()));
        } else {
            return Err(Fail::new("item.unknown", format!("no item or track {n}")));
        }
    }
    Ok(out)
}

#[cfg(feature = "media")]
mod imp {
    use std::collections::BTreeMap;

    use ove_analyze::sync::SyncParams;
    use ove_analyze::sync_place::{self, BundleAudio, Mode};
    use serde_json::json;

    use super::*;
    use crate::ctx::{edit, via};
    use crate::fail::plural;

    /// Media files of the document, with their content ids.
    pub(crate) fn bundle_audio(doc: &ove_core::model::Document, bundle: &std::path::Path) -> BundleAudio {
        let files = doc
            .registry
            .iter()
            .map(|(id, e)| {
                let path = ove_store::media::resolve_media_path(bundle, &e.native_path);
                let key = e.fields.get("contentId").and_then(|v| v.as_str()).map(str::to_string);
                (id.clone(), (path, key))
            })
            .collect::<BTreeMap<_, _>>();
        BundleAudio::new(bundle, files)
    }

    pub fn sync_items(ctx: &mut dyn ToolCtx, a: &Args) -> Result<Receipt, Fail> {
        let reference = a.req_str("reference")?.to_string();
        let mode = Mode::parse(a.str("mode").unwrap_or("auto"))
            .ok_or_else(|| Fail::new("argument.invalid", "`mode` is auto, timecode or audio"))?;
        let min_confidence = a.f64("minConfidence").unwrap_or(SyncParams::default().min_confidence);
        if !(0.0..=1.0).contains(&min_confidence) {
            return Err(Fail::new("argument.invalid", format!("`minConfidence` must be 0–1, got {min_confidence}")));
        }
        let window_s = a.f64("window").filter(|w| *w > 0.0);
        let drift = match a.str("drift").unwrap_or("auto") {
            "auto" => true,
            "off" => false,
            d => return Err(Fail::new("argument.invalid", format!("`drift` is auto or off, not {d}"))),
        };
        let params = SyncParams { min_confidence, window_s, drift, ..SyncParams::default() };
        let dry = a.bool("dryRun");
        let bundle = ctx.bundle(a.project())?;
        edit(ctx, &bundle, |w| {
            let doc = w.doc().clone();
            if doc.item(&reference).is_none() {
                return Err(Fail::new("item.unknown", format!("no item {reference}")));
            }
            let targets: Vec<String> =
                item_names(&doc, a, "targets")?.into_iter().filter(|t| *t != reference).collect();
            if targets.is_empty() {
                return Err(Fail::new("argument.invalid", "`targets` names no item other than the reference"));
            }
            let mut media = bundle_audio(&doc, w.bundle());
            let plan = sync_place::plan(&doc, &reference, &targets, mode, &params, &mut media)
                .map_err(|e| Fail::new(e.code(), e.to_string()))?;
            let mut v = json!({
                "reference": plan.reference,
                "targets": plan.targets,
                "groupShift": plan.group_shift,
                "placed": plan.placed,
                "dryRun": dry,
            });
            let not_placed: Vec<String> = plan
                .targets
                .iter()
                .filter(|t| t.status != "placed")
                .map(|t| format!("{} ({})", t.item, t.reason.as_deref().unwrap_or(t.status)))
                .collect();
            if plan.placed == 0 {
                v["rev"] = w.rev().into();
                return Err(Fail::new(
                    "sync.unmatched",
                    format!("no target was synced to {reference}: {}", not_placed.join("; ")),
                )
                .details(v));
            }
            let what = format!(
                "{} to {reference}{}",
                plural(plan.placed, "item"),
                if not_placed.is_empty() { String::new() } else { format!("; not synced: {}", not_placed.join("; ")) }
            );
            if dry {
                v["rev"] = w.rev().into();
                return Ok(Receipt::new(v, format!("would sync {what}")));
            }
            if plan.ops.is_empty() {
                v["rev"] = w.rev().into();
                return Ok(Receipt::new(v, format!("already in sync: {what}")));
            }
            let rev = w.apply(plan.ops.clone(), format!("sync {} to {reference}", plural(plan.placed, "item")))?;
            v["rev"] = rev.into();
            Ok(Receipt::new(v, format!("rev {rev}: synced {what}{}", via(w))))
        })
    }
}
