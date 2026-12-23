//! Which FFmpeg encoder and muxer write a validated [`Plan`] on this computer (design D2).
//!
//! Each codec has an ordered candidate list. The list is filtered by what this FFmpeg build contains (the
//! [`Inventory`]); the first candidate that opens is used, and the ones that did not open are reported as fallbacks.
//! HEVC and AV1 come only from the operating system's or the graphics vendor's encoders: there is no software
//! fallback, so a computer without one is refused before rendering with a suggestion. The licence rule keeps GPL
//! encoders out of shipped builds (the build script and `check-license.sh` refuse them); `libx264` stays in the H.264
//! list only for development builds that have it.
//!
//! A build can contain a vendor encoder whose graphics card is not in this computer (NVENC without an NVIDIA card).
//! The hardware probe (design D2a) test-encodes a few small frames with each hardware encoder of the build, each for
//! at most [`PROBE_TIMEOUT`], once per session; [`Inventory::usable`] is the build's inventory without
//! the encoders that failed. The app starts the probe after its window shows; the export dialog, the preset lists and
//! the HEVC and AV1 export checks use its result.
//!
//! An export never waits for the probe for a codec with a software or operating-system encoder (H.264): it reads the
//! probe's result if it is there ([`Inventory::for_export`]). Until then it leaves out the graphics vendors' encoders,
//! so it never opens an encoder that has not passed a test encode on this computer.

use std::collections::{BTreeMap, BTreeSet};
use std::ffi::CStr;
use std::ptr;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, OnceLock, mpsc};
use std::time::{Duration, Instant};

use ffmpeg_the_third::ffi;

use super::settings::{AudioCodec, AudioPlan, Chroma, Container, Plan, SettingsError, VideoCodec, VideoPlan};

/// The encoders and muxers an FFmpeg build contains.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Inventory {
    pub encoders: BTreeSet<String>,
    pub muxers: BTreeSet<String>,
    /// The pixel formats (FFmpeg names) an encoder declares it takes; encoders that declare none are absent.
    pub pixel_formats: BTreeMap<String, BTreeSet<String>>,
}

impl Inventory {
    /// An inventory from names (tests).
    pub fn from_names<'a>(
        encoders: impl IntoIterator<Item = &'a str>,
        muxers: impl IntoIterator<Item = &'a str>,
    ) -> Self {
        Inventory {
            encoders: encoders.into_iter().map(str::to_string).collect(),
            muxers: muxers.into_iter().map(str::to_string).collect(),
            pixel_formats: BTreeMap::new(),
        }
    }

    /// What the FFmpeg libraries this process loaded contain (read once).
    pub fn current() -> &'static Inventory {
        static INV: OnceLock<Inventory> = OnceLock::new();
        INV.get_or_init(|| {
            ove_media::init();
            let mut inv = Inventory::default();
            // SAFETY: the iterators walk FFmpeg's static codec and muxer tables; `opaque` is the iteration state they
            // own, starting null. Every returned pointer is to a static entry whose `name` is a NUL-terminated
            // static string.
            unsafe {
                let mut opaque: *mut libc::c_void = ptr::null_mut();
                loop {
                    let c = ffi::av_codec_iterate(&mut opaque);
                    if c.is_null() {
                        break;
                    }
                    if ffi::av_codec_is_encoder(c) != 0 && !(*c).name.is_null() {
                        let name = CStr::from_ptr((*c).name).to_string_lossy().into_owned();
                        if let Some(list) = super::supported::<ffi::AVPixelFormat>(c, ffi::AVCodecConfig::PIX_FORMAT) {
                            let names = list
                                .into_iter()
                                .filter_map(|f| {
                                    let n = ffi::av_get_pix_fmt_name(f);
                                    (!n.is_null()).then(|| CStr::from_ptr(n).to_string_lossy().into_owned())
                                })
                                .collect();
                            inv.pixel_formats.insert(name.clone(), names);
                        }
                        inv.encoders.insert(name);
                    }
                }
                let mut opaque: *mut libc::c_void = ptr::null_mut();
                loop {
                    let m = ffi::av_muxer_iterate(&mut opaque);
                    if m.is_null() {
                        break;
                    }
                    if !(*m).name.is_null() {
                        // Some muxers list several names ("mov,mp4"): keep each.
                        for n in CStr::from_ptr((*m).name).to_string_lossy().split(',') {
                            inv.muxers.insert(n.to_string());
                        }
                    }
                }
            }
            inv
        })
    }

    pub fn has_encoder(&self, name: &str) -> bool {
        self.encoders.contains(name)
    }

    /// Whether encoder `name` takes one of `formats` (true when it does not declare its formats).
    pub fn takes(&self, name: &str, formats: &[&str]) -> bool {
        self.pixel_formats.get(name).is_none_or(|have| formats.iter().any(|f| have.contains(*f)))
    }

    pub fn has_muxer(&self, name: &str) -> bool {
        self.muxers.contains(name)
    }

    /// The test encodes this inventory needs: one for each platform hardware encoder of the build, and a 10-bit one
    /// for each HEVC and AV1 hardware encoder that declares 10-bit 4:2:0 pictures (a card can write HEVC 8-bit and
    /// not 10-bit).
    pub fn probe_cases(&self) -> Vec<ProbeCase> {
        let mut out: Vec<ProbeCase> = Vec::new();
        for codec in VideoCodec::ALL {
            for encoder in video_candidates(codec, false) {
                if !is_hardware_encoder(encoder)
                    || !self.has_encoder(encoder)
                    || out.iter().any(|c| c.encoder == encoder)
                {
                    continue;
                }
                out.push(ProbeCase { encoder, codec, ten_bit: false });
                let deep = matches!(codec, VideoCodec::Hevc | VideoCodec::Av1)
                    && self.pixel_formats.get(encoder).is_some_and(|f| TEN_BIT_420.iter().any(|t| f.contains(*t)));
                if deep {
                    out.push(ProbeCase { encoder, codec, ten_bit: true });
                }
            }
        }
        out
    }

    /// This inventory as the probe found it: an encoder whose 8-bit test failed or timed out is left out, and one whose
    /// 10-bit test failed no longer takes 10-bit 4:2:0 pictures. VideoToolbox stays when its test only timed out: every
    /// Mac has it, so a slow answer means a busy computer, and an export that finds it stuck gives up on it anyway.
    pub fn after_probe(&self, results: &[ProbeResult]) -> Inventory {
        let mut inv = self.clone();
        for ProbeResult { case, outcome, .. } in results {
            let only_slow = *outcome == ProbeOutcome::TimedOut && case.encoder.ends_with("_videotoolbox");
            if *outcome == ProbeOutcome::Works || only_slow {
                continue;
            }
            if case.ten_bit {
                if let Some(formats) = inv.pixel_formats.get_mut(case.encoder) {
                    formats.retain(|f| !TEN_BIT_420.contains(&f.as_str()));
                }
            } else {
                inv.encoders.remove(case.encoder);
            }
        }
        inv
    }

    /// What this computer can use: [`Inventory::current`] without the hardware encoders that failed their test encode.
    /// The first call runs the probe (at most [`PROBE_TIMEOUT`] per encoder); a call made while it runs waits for it, and later
    /// calls return the same result at once.
    pub fn usable() -> &'static Inventory {
        &hardware_probe().inventory
    }

    /// The inventory an export picks its encoder list from. After the hardware probe it is [`Inventory::usable`].
    /// Before the probe has finished it is [`Inventory::current`] without the graphics vendors' encoders (NVENC,
    /// Quick Sync, AMF): none of them has passed a test encode yet, and on a computer without the card opening them
    /// can stop for minutes (B9g). Then the operating system's encoder (Media Foundation's H.264 on Windows) or a
    /// software encoder comes first. `wait` waits for the probe; otherwise its state is read without waiting.
    /// Encoders that stopped responding earlier in this session are left out either way.
    pub fn for_export(wait: bool) -> Inventory {
        let probe = if wait { Some(hardware_probe()) } else { finished_probe() };
        let stalled = stalled_encoders();
        match probe {
            Some(p) => p.inventory.for_export_after(true, &stalled),
            None => Inventory::current().for_export_after(false, &stalled),
        }
    }

    /// This inventory as an export uses it: without the encoders in `stalled`, and without the graphics vendors'
    /// encoders unless `probed` (this inventory is the probe's).
    pub fn for_export_after(&self, probed: bool, stalled: &BTreeSet<String>) -> Inventory {
        let mut inv = self.clone();
        inv.encoders.retain(|n| !stalled.contains(n) && (probed || !is_vendor_encoder(n)));
        inv
    }

    /// Runs the hardware probe on a thread of its own (the app calls this once its window shows), so that the export
    /// dialog does not wait for it.
    pub fn probe_in_background() {
        let spawned = std::thread::Builder::new().name("encoder-probe".into()).spawn(|| {
            hardware_probe();
        });
        if let Err(e) = spawned {
            tracing::warn!(error = %e, "could not start the hardware encoder probe; it runs when first needed");
        }
    }
}

/// The 10-bit 4:2:0 pixel formats of [`pixel_formats`] (FFmpeg names).
const TEN_BIT_420: [&str; 2] = ["p010le", "yuv420p10le"];

/// How long one hardware encoder's test encode may take before it counts as failed.
pub const PROBE_TIMEOUT: Duration = Duration::from_secs(2);

/// One test encode of the hardware probe: a hardware encoder with 8-bit or 10-bit 4:2:0 pictures.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ProbeCase {
    pub encoder: &'static str,
    pub codec: VideoCodec,
    pub ten_bit: bool,
}

/// What a test encode found.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ProbeOutcome {
    Works,
    /// Why it failed.
    Failed(String),
    /// No answer within [`PROBE_TIMEOUT`].
    TimedOut,
}

/// One case of the probe and what it found.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ProbeResult {
    pub case: ProbeCase,
    pub outcome: ProbeOutcome,
    /// How long the test encode took (until it timed out, for one that did).
    pub took: Duration,
}

/// A test encode: `Err` says why it failed. The flag is set when the probe has stopped waiting for it.
pub type ProbeFn = dyn Fn(ProbeCase, &AtomicBool) -> Result<(), String> + Send + Sync;

/// The session's hardware probe.
#[derive(Debug, Clone)]
pub struct HardwareProbe {
    /// Each case and what its test encode found, in [`Inventory::probe_cases`] order.
    pub results: Vec<ProbeResult>,
    /// [`Inventory::current`] after the probe.
    pub inventory: Inventory,
    /// How long the probe took.
    pub took: Duration,
}

static PROBE: OnceLock<HardwareProbe> = OnceLock::new();

/// The session's hardware probe when it has finished, without waiting for it or starting it.
pub fn finished_probe() -> Option<&'static HardwareProbe> {
    PROBE.get()
}

/// Encoders that stopped responding in this session (see [`mark_stalled`]).
static STALLED: Mutex<BTreeSet<String>> = Mutex::new(BTreeSet::new());

/// Records that opening `encoder` stopped responding: later exports of this session leave it out of their encoder
/// list (a forced encoder is still tried).
pub fn mark_stalled(encoder: &str) {
    STALLED.lock().unwrap_or_else(|e| e.into_inner()).insert(encoder.to_string());
}

/// The encoders that stopped responding in this session.
pub fn stalled_encoders() -> BTreeSet<String> {
    STALLED.lock().unwrap_or_else(|e| e.into_inner()).clone()
}

/// The session's hardware probe, run on first use (see [`Inventory::usable`]).
pub fn hardware_probe() -> &'static HardwareProbe {
    PROBE.get_or_init(|| {
        let inv = Inventory::current();
        super::remove_stale_probe_files();
        let start = Instant::now();
        let results = run_probes(&inv.probe_cases(), Arc::new(super::probe_encoder), PROBE_TIMEOUT);
        let took = start.elapsed();
        for r in &results {
            tracing::info!(
                encoder = r.case.encoder,
                ten_bit = r.case.ten_bit,
                outcome = ?r.outcome,
                ms = r.took.as_millis() as u64,
                "hardware encoder probed"
            );
        }
        tracing::info!(ms = took.as_millis() as u64, cases = results.len(), "hardware encoder probe finished");
        HardwareProbe { inventory: inv.after_probe(&results), results, took }
    })
}

/// The vendor API of a hardware encoder ("nvenc" for `hevc_nvenc`): the probe tests one encoder per API at a time.
fn vendor(encoder: &str) -> &str {
    encoder.split_once('_').map_or(encoder, |(_, v)| v)
}

/// The test encode that runs now for one vendor API.
struct Running {
    index: usize,
    started: Instant,
    stop: Arc<AtomicBool>,
}

/// Runs `probe` for every case. The vendor APIs are tested at the same time, and the cases of one API one after the
/// other: opening several sessions of one driver at once makes them wait for each other (NVENC did not answer within
/// 2 s when its six cases started together). Each test encode runs on a thread of its own and gets `timeout` from its
/// own start; without an answer by then it counts as timed out, its flag is set, its thread is left to finish on its
/// own, and the API's next case starts.
pub fn run_probes(cases: &[ProbeCase], probe: Arc<ProbeFn>, timeout: Duration) -> Vec<ProbeResult> {
    let (tx, rx) = mpsc::channel::<(usize, Result<(), String>)>();
    let mut results: Vec<Option<ProbeResult>> = vec![None; cases.len()];
    // Per vendor API: its cases still to run (in order), and the one running.
    let mut queues: BTreeMap<&str, (std::collections::VecDeque<usize>, Option<Running>)> = BTreeMap::new();
    for (i, case) in cases.iter().enumerate() {
        queues.entry(vendor(case.encoder)).or_default().0.push_back(i);
    }
    let start_next =
        |queue: &mut std::collections::VecDeque<usize>, results: &mut Vec<Option<ProbeResult>>| -> Option<Running> {
            while let Some(index) = queue.pop_front() {
                let case = cases[index];
                let stop = Arc::new(AtomicBool::new(false));
                let (tx, probe, flag) = (tx.clone(), probe.clone(), stop.clone());
                let started = Instant::now();
                let spawned =
                    std::thread::Builder::new().name(format!("encoder-probe-{}", case.encoder)).spawn(move || {
                        let r = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| probe(case, &flag)))
                            .unwrap_or_else(|_| Err("the test encode stopped with an internal error".into()));
                        let _ = tx.send((index, r));
                    });
                match spawned {
                    Ok(_) => return Some(Running { index, started, stop }),
                    Err(e) => {
                        let outcome = ProbeOutcome::Failed(format!("could not start the test encode: {e}"));
                        results[index] = Some(ProbeResult { case, outcome, took: Duration::ZERO });
                    }
                }
            }
            None
        };
    for (queue, running) in queues.values_mut() {
        *running = start_next(queue, &mut results);
    }
    // Until no API has a test encode running: wait for an answer or the earliest deadline.
    while let Some(deadline) = queues.values().filter_map(|(_, r)| r.as_ref()).map(|r| r.started + timeout).min() {
        let answer = rx.recv_timeout(deadline.saturating_duration_since(Instant::now())).ok();
        for (queue, running) in queues.values_mut() {
            let Some(r) = running.as_ref() else { continue };
            let case = cases[r.index];
            let outcome = match &answer {
                Some((i, result)) if *i == r.index => match result {
                    Ok(()) => ProbeOutcome::Works,
                    Err(why) => ProbeOutcome::Failed(why.clone()),
                },
                _ if r.started.elapsed() >= timeout => {
                    r.stop.store(true, Ordering::Relaxed);
                    ProbeOutcome::TimedOut
                }
                _ => continue,
            };
            results[r.index] = Some(ProbeResult { case, outcome, took: r.started.elapsed() });
            *running = start_next(queue, &mut results);
        }
    }
    results.into_iter().flatten().collect()
}

/// H.264 encoder names to try, best first (the export of change 6).
pub fn h264_candidates() -> Vec<&'static str> {
    let mut v = Vec::new();
    if cfg!(target_os = "macos") {
        v.push("h264_videotoolbox");
    }
    if cfg!(windows) {
        v.extend(["h264_nvenc", "h264_qsv", "h264_amf", "h264_mf"]);
    }
    v.extend(["libopenh264", "libx264", "mpeg4"]);
    v
}

/// Encoder names for a codec on this operating system, best first, before filtering by the build.
pub fn video_candidates(codec: VideoCodec, alpha: bool) -> Vec<&'static str> {
    let mac = cfg!(target_os = "macos");
    let win = cfg!(windows);
    match codec {
        VideoCodec::H264 => h264_candidates(),
        VideoCodec::Hevc if mac => vec!["hevc_videotoolbox"],
        VideoCodec::Hevc if win => vec!["hevc_nvenc", "hevc_qsv", "hevc_amf", "hevc_mf"],
        VideoCodec::Hevc => vec![],
        // VideoToolbox first on macOS for Apple's own encoder, except with alpha, which goes through the encoder whose
        // alpha format is verified in tests.
        VideoCodec::Prores if mac && !alpha => vec!["prores_videotoolbox", "prores_ks"],
        VideoCodec::Prores => vec!["prores_ks"],
        VideoCodec::Dnxhr => vec!["dnxhd"],
        VideoCodec::Vp9 => vec!["libvpx-vp9"],
        VideoCodec::Av1 if win => vec!["av1_nvenc", "av1_qsv", "av1_amf"],
        VideoCodec::Av1 => vec![],
    }
}

/// True for the platform hardware (or operating-system) encoders.
pub fn is_hardware_encoder(name: &str) -> bool {
    ["videotoolbox", "nvenc", "qsv", "amf", "_mf", "vaapi"].iter().any(|k| name.contains(k))
}

/// True for a graphics vendor's encoder (NVENC, Quick Sync, AMF): it needs that vendor's card and driver, unlike the
/// operating system's own encoders (Media Foundation, VideoToolbox).
pub fn is_vendor_encoder(name: &str) -> bool {
    ["_nvenc", "_qsv", "_amf"].iter().any(|k| name.ends_with(k))
}

/// How an encoder is named to people: "ProRes (FFmpeg encoder)" for `prores_ks`, which is not Apple-certified.
pub fn encoder_label(name: &str) -> String {
    match name {
        "prores_ks" => "ProRes (FFmpeg encoder)".into(),
        "prores_videotoolbox" => "ProRes (Apple VideoToolbox)".into(),
        "dnxhd" => "DNxHR (FFmpeg encoder)".into(),
        "libvpx-vp9" => "VP9 (libvpx)".into(),
        n if n.ends_with("_videotoolbox") => format!("{} (Apple VideoToolbox)", codec_word(n)),
        n if n.ends_with("_nvenc") => format!("{} (NVIDIA NVENC)", codec_word(n)),
        n if n.ends_with("_qsv") => format!("{} (Intel Quick Sync)", codec_word(n)),
        n if n.ends_with("_amf") => format!("{} (AMD AMF)", codec_word(n)),
        n if n.ends_with("_mf") => format!("{} (Windows Media Foundation)", codec_word(n)),
        n => n.to_string(),
    }
}

fn codec_word(name: &str) -> &'static str {
    match name.split('_').next() {
        Some("h264") => "H.264",
        Some("hevc") => "HEVC",
        Some("av1") => "AV1",
        Some("prores") => "ProRes",
        _ => "video",
    }
}

/// The encoders of `candidates` this build has, in order; refused with a suggestion when there are none.
pub fn video_encoders(v: &VideoPlan, inv: &Inventory) -> Result<Vec<&'static str>, SettingsError> {
    let present: Vec<&'static str> =
        video_candidates(v.codec, v.alpha).into_iter().filter(|n| inv.has_encoder(n)).collect();
    // An encoder that cannot take the plan's pictures (Media Foundation's HEVC is 8-bit only) is not a choice.
    let found: Vec<&'static str> = present.iter().copied().filter(|n| inv.takes(n, pixel_formats(v))).collect();
    if !found.is_empty() {
        return Ok(found);
    }
    if !present.is_empty() {
        return Err(SettingsError::new(
            &["video.codec"],
            format!(
                "no {} encoder on this computer takes {}-bit {} pictures ({} cannot); export {} instead",
                v.codec.label(),
                v.bit_depth,
                v.chroma.label(),
                present.join(", "),
                if v.bit_depth > 8 {
                    format!("8-bit {} or ProRes", v.codec.label())
                } else {
                    "ProRes or H.264".to_string()
                }
            ),
        ));
    }
    let available = |codecs: &[VideoCodec]| -> Vec<&'static str> {
        codecs
            .iter()
            .filter(|c| video_candidates(**c, false).iter().any(|n| inv.has_encoder(n)))
            .map(|c| c.label())
            .collect()
    };
    let message = match v.codec {
        VideoCodec::Hevc => format!(
            "no HEVC encoder on this computer (HEVC is written only by the operating system's or the graphics card's \
             encoder); export {} instead",
            or_list(&available(&[VideoCodec::Prores, VideoCodec::H264]), "ProRes or H.264")
        ),
        VideoCodec::Av1 => format!(
            "no AV1 hardware encoder on this computer; export {} instead",
            or_list(&available(&[VideoCodec::Vp9, VideoCodec::H264, VideoCodec::Prores]), "VP9 or H.264")
        ),
        c => format!(
            "this build of the app has no {} encoder ({}); export {} instead",
            c.label(),
            video_candidates(c, v.alpha).join(", "),
            or_list(&available(&[VideoCodec::H264, VideoCodec::Prores]), "H.264")
        ),
    };
    Err(SettingsError::new(&["video.codec"], message))
}

fn or_list(items: &[&str], fallback: &str) -> String {
    match items {
        [] => fallback.to_string(),
        [one] => one.to_string(),
        [rest @ .., last] => format!("{} or {last}", rest.join(", ")),
    }
}

/// How the sound is written.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AudioWriter {
    /// Through an FFmpeg encoder.
    Encoder(&'static str),
    /// PCM packets packed here (no encoder needed).
    Pcm,
}

impl AudioWriter {
    pub fn name(self, bit_depth: u8) -> &'static str {
        match self {
            AudioWriter::Encoder(n) => n,
            AudioWriter::Pcm if bit_depth == 16 => "pcm_s16le",
            AudioWriter::Pcm => "pcm_s24le",
        }
    }
}

pub fn audio_writer(a: &AudioPlan, inv: &Inventory) -> Result<AudioWriter, SettingsError> {
    let name = match a.codec {
        AudioCodec::Pcm => return Ok(AudioWriter::Pcm),
        AudioCodec::Aac => "aac",
        AudioCodec::Flac => "flac",
        AudioCodec::Opus => "libopus",
    };
    if inv.has_encoder(name) {
        Ok(AudioWriter::Encoder(name))
    } else {
        Err(SettingsError::new(
            &["audio.codec"],
            format!("this build of the app has no {} encoder ({name})", a.codec.label()),
        ))
    }
}

/// How the file is written.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FileWriter {
    /// Through an FFmpeg muxer.
    Muxer(&'static str),
    /// WAV, written here.
    Wav,
}

pub fn file_writer(c: Container, inv: &Inventory) -> Result<FileWriter, SettingsError> {
    let names: &[&'static str] = match c {
        Container::Wav => return Ok(FileWriter::Wav),
        Container::Mp4 => &["mp4"],
        Container::Mov => &["mov"],
        Container::Mkv => &["matroska"],
        Container::Webm => &["webm"],
        // `ipod` writes the M4A brand; plain MP4 is the same file structure.
        Container::M4a => &["ipod", "mp4"],
        Container::Flac => &["flac"],
    };
    names.iter().find(|n| inv.has_muxer(n)).map(|n| FileWriter::Muxer(n)).ok_or_else(|| {
        SettingsError::new(
            &["container"],
            format!("this build of the app cannot write {} files ({} muxer missing)", c.label(), names.join("/")),
        )
    })
}

/// Everything an export needs from the build, chosen before rendering.
#[derive(Debug, Clone, PartialEq)]
pub struct Choice {
    pub file: FileWriter,
    /// Video encoders to try in order (empty for audio-only).
    pub video: Vec<String>,
    pub audio: Option<AudioWriter>,
}

/// Picks the muxer and encoders for `plan`, or says what this computer lacks.
pub fn choose(plan: &Plan, inv: &Inventory, forced: Option<&str>) -> Result<Choice, SettingsError> {
    let file = file_writer(plan.container, inv)?;
    let video = match (&plan.video, forced) {
        (None, _) => Vec::new(),
        // A forced encoder (tests) is tried even when the inventory does not list it: it then fails to open.
        (Some(_), Some(f)) => vec![f.to_string()],
        (Some(v), None) => video_encoders(v, inv)?.into_iter().map(str::to_string).collect(),
    };
    let audio = match &plan.audio {
        Some(a) => Some(audio_writer(a, inv)?),
        None => None,
    };
    Ok(Choice { file, video, audio })
}

/// Pixel formats (FFmpeg names) to feed the encoder, best first; the first one the encoder supports is used.
pub fn pixel_formats(v: &VideoPlan) -> &'static [&'static str] {
    if v.alpha {
        return match v.codec {
            VideoCodec::Prores => &["yuva444p10le"],
            _ => &["yuva420p"],
        };
    }
    match (v.chroma, v.bit_depth) {
        (Chroma::C420, 8) => &["yuv420p", "nv12"],
        (Chroma::C420, _) => &["p010le", "yuv420p10le"],
        (Chroma::C422, 8) => &["yuv422p", "nv16"],
        (Chroma::C422, _) => &["yuv422p10le", "p210le"],
        (Chroma::C444, 8) => &["yuv444p", "gbrp"],
        (Chroma::C444, _) => &["yuv444p10le", "gbrp10le"],
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::export::settings::{ExportSettings, VideoSettings};

    fn plan(container: Container, codec: VideoCodec) -> Plan {
        ExportSettings {
            container,
            video: Some(VideoSettings { codec, ..VideoSettings::default() }),
            audio: None,
            ..ExportSettings::default()
        }
        .validate(None)
        .unwrap()
    }

    const ALL_MUXERS: [&str; 7] = ["mp4", "mov", "matroska", "webm", "ipod", "flac", "wav"];

    #[test]
    fn mocked_inventory_picks_the_first_available_candidate() {
        let inv = Inventory::from_names(["hevc_qsv", "hevc_mf", "hevc_videotoolbox", "prores_ks", "aac"], ALL_MUXERS);
        // HEVC has encoder candidates only on Windows and macOS.
        let hevc = choose(&plan(Container::Mp4, VideoCodec::Hevc), &inv, None);
        if cfg!(windows) {
            assert_eq!(hevc.unwrap().video, ["hevc_qsv", "hevc_mf"]);
        } else if cfg!(target_os = "macos") {
            assert_eq!(hevc.unwrap().video, ["hevc_videotoolbox"]);
        }
        let c = choose(&plan(Container::Mov, VideoCodec::Prores), &inv, None).unwrap();
        assert_eq!(c.video.last().map(String::as_str), Some("prores_ks"));
        assert_eq!(c.file, FileWriter::Muxer("mov"));
    }

    /// An encoder that declares only 8-bit pictures (Media Foundation's HEVC) is no choice for a 10-bit plan: the
    /// preset is refused before rendering instead of failing in the export.
    #[test]
    fn an_encoder_that_cannot_take_10_bit_pictures_is_not_chosen_for_a_10_bit_plan() {
        if !cfg!(windows) {
            return;
        }
        let mut inv = Inventory::from_names(["hevc_mf", "prores_ks", "aac"], ALL_MUXERS);
        inv.pixel_formats.insert("hevc_mf".into(), ["nv12".to_string()].into_iter().collect());
        let ten = ExportSettings {
            container: Container::Mp4,
            video: Some(VideoSettings { codec: VideoCodec::Hevc, bit_depth: Some(10), ..VideoSettings::default() }),
            audio: None,
            ..ExportSettings::default()
        }
        .validate(None)
        .unwrap();
        let e = choose(&ten, &inv, None).unwrap_err();
        assert!(e.message.contains("takes 10-bit"), "{e}");
        assert!(e.message.contains("hevc_mf"), "{e}");
        // 8-bit HEVC still goes to it.
        assert_eq!(choose(&plan(Container::Mp4, VideoCodec::Hevc), &inv, None).unwrap().video, ["hevc_mf"]);
    }

    #[test]
    fn hevc_is_refused_without_a_permitted_encoder_and_suggests_prores_or_h264() {
        // A build with only software encoders: libx265 is never a candidate, even when present.
        let inv = Inventory::from_names(["libx265", "prores_ks", "h264_mf", "aac"], ALL_MUXERS);
        let e = choose(&plan(Container::Mp4, VideoCodec::Hevc), &inv, None).unwrap_err();
        assert_eq!(e.fields, ["video.codec"]);
        assert!(e.message.contains("no HEVC encoder"), "{e}");
        assert!(e.message.contains("ProRes"), "{e}");
        let e = choose(&plan(Container::Mp4, VideoCodec::Av1), &inv, None).unwrap_err();
        assert!(e.message.contains("no AV1 hardware encoder"), "{e}");
        assert!(!video_candidates(VideoCodec::Av1, false).iter().any(|n| n.contains("svt") || n.contains("aom")));
        assert!(!video_candidates(VideoCodec::Hevc, false).contains(&"libx265"));
    }

    #[test]
    fn missing_muxers_and_audio_encoders_are_named() {
        let inv = Inventory::from_names(["aac", "prores_ks"], ["mp4", "mov"]);
        let e = file_writer(Container::Webm, &inv).unwrap_err();
        assert!(e.message.contains("WebM"), "{e}");
        assert_eq!(file_writer(Container::M4a, &inv).unwrap(), FileWriter::Muxer("mp4"), "M4A falls back to mp4");
        assert_eq!(file_writer(Container::Wav, &inv).unwrap(), FileWriter::Wav, "WAV needs no muxer");
        let flac = AudioPlan { codec: AudioCodec::Flac, sample_rate: 48_000, bit_depth: 24, bitrate: 0 };
        assert!(audio_writer(&flac, &inv).unwrap_err().message.contains("FLAC"));
        let pcm = AudioPlan { codec: AudioCodec::Pcm, ..flac };
        assert_eq!(audio_writer(&pcm, &inv).unwrap(), AudioWriter::Pcm);
    }

    /// B9h: an H.264 export opens only encoders that passed the hardware probe. Before the probe has finished the
    /// graphics vendors' encoders are left out and Media Foundation comes first; after it, the vendor encoders that
    /// passed come back in their order; an encoder that stopped responding in this session is left out either way.
    #[test]
    fn an_h264_export_opens_only_encoders_that_passed_the_probe() {
        let inv = Inventory::from_names(
            ["h264_nvenc", "h264_qsv", "h264_amf", "h264_mf", "mpeg4", "prores_ks", "aac"],
            ALL_MUXERS,
        );
        let h264 = plan(Container::Mp4, VideoCodec::H264);
        let none = BTreeSet::new();
        let chain = |inv: &Inventory| choose(&h264, inv, None).unwrap().video;
        let before = chain(&inv.for_export_after(false, &none));
        assert!(!before.iter().any(|n| is_vendor_encoder(n)), "{before:?}");
        assert_eq!(before.last().map(String::as_str), Some("mpeg4"));
        // The probe on a computer with an NVIDIA card only: Quick Sync and AMF failed their test encode.
        let failed = |encoder| ProbeResult {
            case: case(encoder, VideoCodec::H264, false),
            outcome: ProbeOutcome::Failed("no device".into()),
            took: Duration::ZERO,
        };
        let probed = inv.after_probe(&[failed("h264_qsv"), failed("h264_amf")]);
        let after = chain(&probed.for_export_after(true, &none));
        let stalled: BTreeSet<String> = ["h264_mf".to_string()].into();
        let without_mf = chain(&probed.for_export_after(true, &stalled));
        if cfg!(windows) {
            assert_eq!(before, ["h264_mf", "mpeg4"]);
            assert_eq!(after, ["h264_nvenc", "h264_mf", "mpeg4"]);
            assert_eq!(without_mf, ["h264_nvenc", "mpeg4"]);
            assert_eq!(chain(&inv.for_export_after(false, &stalled)), ["mpeg4"]);
        }
        // Codecs without a vendor encoder are not affected.
        let prores = plan(Container::Mov, VideoCodec::Prores);
        assert_eq!(choose(&prores, &inv.for_export_after(false, &none), None).unwrap().video, ["prores_ks"]);
        assert!(is_vendor_encoder("hevc_nvenc") && is_vendor_encoder("av1_qsv") && is_vendor_encoder("h264_amf"));
        assert!(!is_vendor_encoder("h264_mf") && !is_vendor_encoder("h264_videotoolbox"));
    }

    #[test]
    fn labels_and_pixel_formats() {
        assert_eq!(encoder_label("prores_ks"), "ProRes (FFmpeg encoder)");
        assert_eq!(encoder_label("hevc_nvenc"), "HEVC (NVIDIA NVENC)");
        let p = plan(Container::Mov, VideoCodec::Prores);
        assert_eq!(pixel_formats(p.video.as_ref().unwrap())[0], "yuv422p10le");
        let h = plan(Container::Mp4, VideoCodec::H264);
        assert_eq!(pixel_formats(h.video.as_ref().unwrap())[0], "yuv420p");
    }

    /// A build with NVENC (HEVC declares 10-bit 4:2:0), Quick Sync AV1 (declares nothing), Media Foundation H.264 and
    /// the software encoders.
    fn gpu_build() -> Inventory {
        let mut inv =
            Inventory::from_names(["h264_mf", "hevc_nvenc", "av1_qsv", "prores_ks", "libvpx-vp9", "aac"], ALL_MUXERS);
        inv.pixel_formats.insert("hevc_nvenc".into(), ["nv12", "p010le", "yuv444p"].map(String::from).into());
        inv
    }

    fn case(encoder: &'static str, codec: VideoCodec, ten_bit: bool) -> ProbeCase {
        ProbeCase { encoder, codec, ten_bit }
    }

    #[test]
    fn the_probe_tests_each_hardware_encoder_and_10_bit_where_declared() {
        let cases = gpu_build().probe_cases();
        assert!(cases.iter().all(|c| is_hardware_encoder(c.encoder)), "{cases:?}");
        if cfg!(windows) {
            assert_eq!(
                cases,
                [
                    case("h264_mf", VideoCodec::H264, false),
                    case("hevc_nvenc", VideoCodec::Hevc, false),
                    case("hevc_nvenc", VideoCodec::Hevc, true),
                    case("av1_qsv", VideoCodec::Av1, false),
                ]
            );
        }
        assert!(Inventory::from_names(["prores_ks", "aac"], ALL_MUXERS).probe_cases().is_empty());
    }

    /// A fake probe: H.264 passes, HEVC 8-bit passes, HEVC 10-bit fails, Quick Sync AV1 never answers (it stops once
    /// told the probe has given up) and the Quick Sync HEVC test after it still runs and passes, AMF panics.
    #[test]
    fn a_fake_probe_passes_fails_and_times_out() {
        let cases = [
            case("h264_mf", VideoCodec::H264, false),
            case("hevc_nvenc", VideoCodec::Hevc, false),
            case("hevc_nvenc", VideoCodec::Hevc, true),
            case("av1_qsv", VideoCodec::Av1, false),
            case("hevc_qsv", VideoCodec::Hevc, false),
            case("h264_amf", VideoCodec::H264, false),
        ];
        let (told_tx, told_rx) = mpsc::channel();
        let probe: Arc<ProbeFn> = Arc::new(move |c: ProbeCase, stop: &AtomicBool| match (c.encoder, c.ten_bit) {
            ("hevc_nvenc", true) => Err("10-bit not supported by this card".into()),
            ("av1_qsv", _) => {
                while !stop.load(Ordering::Relaxed) {
                    std::thread::sleep(Duration::from_millis(5));
                }
                let _ = told_tx.send(c.encoder);
                Err("stopped".into())
            }
            ("h264_amf", _) => std::panic::panic_any("driver crashed"),
            _ => Ok(()),
        });
        let start = Instant::now();
        let results = run_probes(&cases, probe, Duration::from_millis(300));
        let took = start.elapsed();
        assert!(took >= Duration::from_millis(300) && took < Duration::from_secs(2), "{took:?}");
        let outcomes: Vec<(&str, bool, &ProbeOutcome)> =
            results.iter().map(|r| (r.case.encoder, r.case.ten_bit, &r.outcome)).collect();
        assert_eq!(
            outcomes,
            [
                ("h264_mf", false, &ProbeOutcome::Works),
                ("hevc_nvenc", false, &ProbeOutcome::Works),
                ("hevc_nvenc", true, &ProbeOutcome::Failed("10-bit not supported by this card".into())),
                ("av1_qsv", false, &ProbeOutcome::TimedOut),
                ("hevc_qsv", false, &ProbeOutcome::Works),
                ("h264_amf", false, &ProbeOutcome::Failed("the test encode stopped with an internal error".into())),
            ]
        );
        assert!(results[3].took >= Duration::from_millis(300), "{:?}", results[3].took);
        assert_eq!(told_rx.recv_timeout(Duration::from_secs(2)), Ok("av1_qsv"), "the timed-out test is told to stop");

        let inv = gpu_build().after_probe(&results);
        assert!(inv.has_encoder("h264_mf") && inv.has_encoder("hevc_nvenc"));
        assert!(!inv.has_encoder("av1_qsv"), "a timed-out encoder is not offered");
        assert!(inv.takes("hevc_nvenc", &["nv12"]) && !inv.takes("hevc_nvenc", &["p010le", "yuv420p10le"]));
        if cfg!(windows) {
            assert_eq!(choose(&plan(Container::Mp4, VideoCodec::H264), &inv, None).unwrap().video, ["h264_mf"]);
            let ten = ExportSettings {
                container: Container::Mp4,
                video: Some(VideoSettings { codec: VideoCodec::Hevc, bit_depth: Some(10), ..Default::default() }),
                audio: None,
                ..ExportSettings::default()
            };
            let e = choose(&ten.validate(None).unwrap(), &inv, None).unwrap_err();
            assert!(e.message.contains("takes 10-bit"), "{e}");
            let e = choose(&plan(Container::Mp4, VideoCodec::Av1), &inv, None).unwrap_err();
            assert!(e.message.contains("no AV1 hardware encoder"), "{e}");
            // Before the probe, the build alone offered both.
            assert!(choose(&ten.validate(None).unwrap(), &gpu_build(), None).is_ok());
            assert!(choose(&plan(Container::Mp4, VideoCodec::Av1), &gpu_build(), None).is_ok());
        }
    }

    #[test]
    fn a_failed_8_bit_test_removes_the_encoder() {
        let result = |case, outcome| ProbeResult { case, outcome, took: Duration::ZERO };
        let results = vec![
            result(case("hevc_nvenc", VideoCodec::Hevc, false), ProbeOutcome::Failed("no NVIDIA card".into())),
            result(case("hevc_nvenc", VideoCodec::Hevc, true), ProbeOutcome::Failed("no NVIDIA card".into())),
            result(case("av1_qsv", VideoCodec::Av1, false), ProbeOutcome::Works),
        ];
        let inv = gpu_build().after_probe(&results);
        assert!(!inv.has_encoder("hevc_nvenc") && inv.has_encoder("av1_qsv") && inv.has_encoder("prores_ks"));
        if cfg!(windows) {
            let e = choose(&plan(Container::Mp4, VideoCodec::Hevc), &inv, None).unwrap_err();
            assert!(e.message.contains("no HEVC encoder on this computer"), "{e}");
        }
        assert_eq!(run_probes(&[], Arc::new(|_: ProbeCase, _: &AtomicBool| Ok(())), PROBE_TIMEOUT), []);
    }

    /// On a busy Mac every test encode took over two seconds, and HEVC was "not available on this computer" for the
    /// rest of the session.
    #[test]
    fn a_slow_videotoolbox_test_keeps_the_encoder_and_a_failed_one_does_not() {
        let result = |encoder, outcome| ProbeResult {
            case: case(encoder, VideoCodec::Hevc, false),
            outcome,
            took: Duration::ZERO,
        };
        let build = Inventory::from_names(["hevc_videotoolbox", "hevc_nvenc", "aac"], ALL_MUXERS);
        let slow = build.after_probe(&[
            result("hevc_videotoolbox", ProbeOutcome::TimedOut),
            result("hevc_nvenc", ProbeOutcome::TimedOut),
        ]);
        assert!(slow.has_encoder("hevc_videotoolbox") && !slow.has_encoder("hevc_nvenc"));
        let failed = build.after_probe(&[result("hevc_videotoolbox", ProbeOutcome::Failed("no".into()))]);
        assert!(!failed.has_encoder("hevc_videotoolbox"));
    }

    #[test]
    fn the_current_inventory_has_the_baseline() {
        let inv = Inventory::current();
        assert!(inv.has_encoder("aac") && inv.has_muxer("mp4") && inv.has_muxer("mov"), "{inv:?}");
        eprintln!("encoders: {:?}", inv.encoders);
    }
}
