//! Speaker detection on this computer (add-speakers-and-caption-tools design D1–D3).
//!
//! - [`windows`]: 1.5 s windows every 0.75 s over the speech runs of the voice-activity mask;
//! - [`Analyzer`]: takes 16 kHz mono audio chunk by chunk (memory stays bounded), computes each window's filter-bank
//!   frames ([`fbank`]) and its speaker embedding through the caller's model call, in batches;
//! - [`analyse`]: clusters a file's windows ([`cluster`]) into local clusters `c0`, `c1`, … and splits each cluster
//!   in two ahead of time, so a person can split a speaker in one file later without new model work;
//! - [`word_labels`]: each word gets the cluster most of its time overlaps;
//! - [`match_files`]: matches every file's clusters to project speakers with an optimal one-to-one assignment
//!   ([`assign`]), files in a fixed order, so the result never depends on the order files were analysed;
//! - the cache (`cache/speakers/<content id>.json`), which is never written into the project document.
//!
//! Names and colours of speakers, and which project speaker each local cluster is, are document data (the project's
//! `speakers` list and each media file's `speakerMap`); this module only computes.

pub mod assign;
pub mod cluster;
pub mod der;
pub mod fbank;

use std::collections::{BTreeMap, VecDeque};
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

use cluster::{centroid, dot, normalized};
use fbank::{BANDS, Fbank, RATE, SHIFT};

/// Window length.
pub const WINDOW_US: i64 = 1_500_000;
/// Distance between window starts.
pub const HOP_US: i64 = 750_000;
/// Speech runs shorter than this get no window.
pub const MIN_RUN_US: i64 = 400_000;
/// Speech runs closer than this are one run.
pub const JOIN_US: i64 = 250_000;
/// Default cosine similarity at or above which a file's windows are one speaker.
pub const DEFAULT_THRESHOLD: f32 = 0.45;
/// Cosine similarity at or above which a file's cluster is an existing project speaker.
pub const DEFAULT_MATCH: f32 = 0.5;
/// Clusters smaller than this share of a file's windows (and fewer than [`MIN_CLUSTER`] windows) join the nearest
/// larger cluster.
pub const MIN_CLUSTER: usize = 3;
/// Windows embedded per model call.
pub const BATCH: usize = 16;
/// Version of the cached analysis.
pub const VERSION: u32 = 1;
/// Embedding length of the pinned model.
pub const DIM: usize = 512;

/// A window of speech, microseconds from the start of the audio.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Window {
    pub start_us: i64,
    pub end_us: i64,
}

/// Windows over `speech` runs: runs closer than [`JOIN_US`] join; a run of at least [`MIN_RUN_US`] and at most
/// [`WINDOW_US`] is one window; longer runs get windows every [`HOP_US`], the last one ending at the run's end.
pub fn windows(speech: &[(i64, i64)]) -> Vec<Window> {
    let mut runs: Vec<(i64, i64)> = Vec::new();
    let mut sorted: Vec<(i64, i64)> = speech.iter().copied().filter(|(a, b)| b > a).collect();
    sorted.sort();
    for (a, b) in sorted {
        match runs.last_mut() {
            Some(last) if a - last.1 < JOIN_US => last.1 = last.1.max(b),
            _ => runs.push((a, b)),
        }
    }
    let mut out = Vec::new();
    for (a, b) in runs {
        let len = b - a;
        if len < MIN_RUN_US {
            continue;
        }
        if len <= WINDOW_US {
            out.push(Window { start_us: a, end_us: b });
            continue;
        }
        let mut s = a;
        while s + WINDOW_US <= b {
            out.push(Window { start_us: s, end_us: s + WINDOW_US });
            s += HOP_US;
        }
        if out.last().is_some_and(|w| w.end_us < b) {
            out.push(Window { start_us: b - WINDOW_US, end_us: b });
        }
    }
    out
}

/// The model call: `batch` windows of `frames` filter-bank frames each (`BANDS` values per frame, window after
/// window) to `batch` embeddings.
pub type Embed<'a, E> = dyn FnMut(&[f32], usize, usize) -> Result<Vec<Vec<f32>>, E> + 'a;

fn us_to_sample(us: i64) -> usize {
    (us.max(0) as i128 * RATE as i128 / 1_000_000) as usize
}

/// Embeds windows from audio pushed chunk by chunk. Windows must be in start order (as [`windows`] gives them).
pub struct Analyzer {
    fbank: Fbank,
    windows: Vec<Window>,
    /// The next window to compute frames for.
    next: usize,
    /// Samples kept, starting at sample `base`.
    buf: VecDeque<f32>,
    base: usize,
    /// Frames of windows waiting for a model call, grouped by frame count.
    pending: BTreeMap<usize, Vec<(usize, Vec<f32>)>>,
    embeddings: Vec<Option<Vec<f32>>>,
}

impl Analyzer {
    pub fn new(windows: Vec<Window>) -> Analyzer {
        let n = windows.len();
        Analyzer {
            fbank: Fbank::new(),
            windows,
            next: 0,
            buf: VecDeque::new(),
            base: 0,
            pending: BTreeMap::new(),
            embeddings: vec![None; n],
        }
    }

    /// Adds the next samples (16 kHz mono, -1..1).
    pub fn push<E>(&mut self, chunk: &[f32], embed: &mut Embed<'_, E>) -> Result<(), E> {
        self.buf.extend(chunk.iter().copied());
        self.take_ready(false);
        self.flush(embed, false)
    }

    /// Ends the audio: windows past its end use what there is.
    pub fn finish<E>(mut self, embed: &mut Embed<'_, E>) -> Result<Vec<Vec<f32>>, E> {
        self.take_ready(true);
        self.flush(embed, true)?;
        Ok(self.embeddings.into_iter().map(|e| e.unwrap_or_default()).collect())
    }

    fn take_ready(&mut self, end: bool) {
        let have = self.base + self.buf.len();
        while let Some(w) = self.windows.get(self.next).copied() {
            let (a, b) = (us_to_sample(w.start_us), us_to_sample(w.end_us));
            if b > have && !end {
                break;
            }
            let (a, b) = (a.max(self.base).min(have), b.min(have));
            let samples: Vec<f32> = self.buf.range(a - self.base..b - self.base).copied().collect();
            let mut frames = self.fbank.compute(&samples);
            fbank::subtract_mean(&mut frames);
            let t = frames.len() / BANDS;
            if t > 0 {
                self.pending.entry(t).or_default().push((self.next, frames));
            }
            self.next += 1;
        }
        // Keep only what later windows need.
        let keep_from = self.windows.get(self.next).map_or(have, |w| us_to_sample(w.start_us)).min(have);
        while self.base < keep_from && !self.buf.is_empty() {
            self.buf.pop_front();
            self.base += 1;
        }
    }

    fn flush<E>(&mut self, embed: &mut Embed<'_, E>, all: bool) -> Result<(), E> {
        let sizes: Vec<usize> = self.pending.keys().copied().collect();
        for t in sizes {
            loop {
                let Some(list) = self.pending.get_mut(&t) else { break };
                if list.is_empty() || (!all && list.len() < BATCH) {
                    break;
                }
                let n = list.len().min(BATCH);
                let batch: Vec<(usize, Vec<f32>)> = list.drain(..n).collect();
                let data: Vec<f32> = batch.iter().flat_map(|(_, f)| f.iter().copied()).collect();
                let out = embed(&data, n, t)?;
                for ((i, _), e) in batch.iter().zip(out) {
                    self.embeddings[*i] = Some(e);
                }
            }
            if self.pending.get(&t).is_some_and(Vec::is_empty) {
                self.pending.remove(&t);
            }
        }
        Ok(())
    }
}

/// Frames of a window as [`Analyzer`] computes them, for one stretch of samples.
pub fn window_frames(samples: &[f32]) -> Vec<f32> {
    let mut f = Fbank::new().compute(samples);
    fbank::subtract_mean(&mut f);
    f
}

/// One window with its local cluster and its half of that cluster's ahead-of-time split.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LabelledWindow {
    pub start_us: i64,
    pub end_us: i64,
    pub cluster: u32,
    /// 0 or 1: which part of the cluster's split this window falls in.
    pub part: u8,
}

/// A local cluster of one file: its id (`c0`, `c1`, …), mean direction, size, and its split in two (`c0a`, `c0b`).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Cluster {
    pub id: String,
    pub centroid: Vec<f32>,
    /// Windows in the cluster.
    pub windows: u32,
    /// Mean direction and size of each part of the split (empty when the cluster is too small to split).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub parts: Vec<(Vec<f32>, u32)>,
}

/// A file's speaker analysis (the cached result).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct FileAnalysis {
    pub version: u32,
    pub model: String,
    pub threshold: f32,
    pub windows: Vec<LabelledWindow>,
    pub clusters: Vec<Cluster>,
}

/// The id of a local cluster part: `c0a`, `c0b`.
pub fn part_id(cluster: &str, part: u8) -> String {
    format!("{cluster}{}", if part == 0 { 'a' } else { 'b' })
}

/// Splits points in two: seeds are the point least like the centroid and the point least like that one; then ten
/// rounds of nearest-seed assignment. Deterministic.
fn split_two(points: &[Vec<f32>]) -> Vec<u8> {
    let n = points.len();
    if n < 2 {
        return vec![0; n];
    }
    let c = centroid(points, 0..n);
    let far = |from: &[f32]| {
        (0..n).min_by(|&i, &j| dot(&points[i], from).total_cmp(&dot(&points[j], from)).then(i.cmp(&j))).unwrap_or(0)
    };
    let a = far(&c);
    let b = far(&points[a]);
    let (mut ca, mut cb) = (points[a].clone(), points[b].clone());
    let mut labels = vec![0u8; n];
    for _ in 0..10 {
        for (l, p) in labels.iter_mut().zip(points) {
            *l = u8::from(dot(p, &cb) > dot(p, &ca));
        }
        ca = centroid(points, (0..n).filter(|i| labels[*i] == 0));
        cb = centroid(points, (0..n).filter(|i| labels[*i] == 1));
    }
    // The earlier window's part is `a`.
    if labels[0] == 1 {
        for l in &mut labels {
            *l = 1 - *l;
        }
    }
    labels
}

/// Clusters a file's window embeddings into local speakers.
pub fn analyse(windows: &[Window], embeddings: &[Vec<f32>], threshold: f32, model: &str) -> FileAnalysis {
    let points: Vec<Vec<f32>> = embeddings.iter().map(|e| normalized(e)).collect();
    let keep: Vec<usize> = (0..points.len()).filter(|i| !points[*i].is_empty()).collect();
    let pts: Vec<Vec<f32>> = keep.iter().map(|&i| points[i].clone()).collect();
    let raw = cluster::cluster(&pts, threshold);
    let min = MIN_CLUSTER.min(pts.len() / 10).max(1);
    let labels = cluster::absorb_small(&pts, &raw, min);
    let k = labels.iter().max().map_or(0, |m| m + 1);
    let mut parts = vec![0u8; pts.len()];
    let mut clusters = Vec::with_capacity(k);
    for c in 0..k {
        let members: Vec<usize> = (0..pts.len()).filter(|i| labels[*i] == c).collect();
        let sub: Vec<Vec<f32>> = members.iter().map(|&i| pts[i].clone()).collect();
        let mut cl = Cluster {
            id: format!("c{c}"),
            centroid: centroid(&sub, 0..sub.len()),
            windows: members.len() as u32,
            parts: Vec::new(),
        };
        if sub.len() >= 4 {
            let s = split_two(&sub);
            for (m, p) in members.iter().zip(&s) {
                parts[*m] = *p;
            }
            cl.parts = (0..2u8)
                .map(|p| {
                    let idx: Vec<usize> = (0..sub.len()).filter(|i| s[*i] == p).collect();
                    (centroid(&sub, idx.iter().copied()), idx.len() as u32)
                })
                .collect();
        }
        clusters.push(cl);
    }
    let windows = keep
        .iter()
        .enumerate()
        .map(|(k, &i)| LabelledWindow {
            start_us: windows[i].start_us,
            end_us: windows[i].end_us,
            cluster: labels[k] as u32,
            part: parts[k],
        })
        .collect();
    FileAnalysis { version: VERSION, model: model.into(), threshold, windows, clusters }
}

/// The window label of each `(start_us, end_us)` word: the `(cluster, part)` whose windows overlap it most (by
/// overlap length, a window's centre half counting double); words no window overlaps take the window whose centre is
/// nearest, within 2 s; otherwise `None`.
pub fn word_labels(a: &FileAnalysis, words: &[(i64, i64)]) -> Vec<Option<(u32, u8)>> {
    let mut wins: Vec<&LabelledWindow> = a.windows.iter().collect();
    wins.sort_by_key(|w| w.start_us);
    words
        .iter()
        .map(|&(s, e)| {
            let mut votes: BTreeMap<(u32, u8), i64> = BTreeMap::new();
            let lo = wins.partition_point(|w| w.end_us <= s);
            for w in wins[lo..].iter().take_while(|w| w.start_us < e) {
                let ov = e.min(w.end_us) - s.max(w.start_us);
                if ov <= 0 {
                    continue;
                }
                let q = (w.end_us - w.start_us) / 4;
                let core = e.min(w.end_us - q) - s.max(w.start_us + q);
                *votes.entry((w.cluster, w.part)).or_default() += ov + core.max(0);
            }
            if let Some((l, _)) = votes.into_iter().max_by(|a, b| a.1.cmp(&b.1).then(b.0.cmp(&a.0))) {
                return Some(l);
            }
            let mid = (s + e) / 2;
            wins.iter()
                .map(|w| (((w.start_us + w.end_us) / 2 - mid).abs(), w))
                .filter(|(d, _)| *d <= 2_000_000)
                .min_by_key(|(d, _)| *d)
                .map(|(_, w)| (w.cluster, w.part))
        })
        .collect()
}

/// The speaker of a word label under a file's `speakerMap`: a part entry (`c0b`) wins over its cluster's (`c0`).
pub fn speaker_of(map: &BTreeMap<String, String>, label: (u32, u8)) -> Option<&str> {
    let c = format!("c{}", label.0);
    map.get(&part_id(&c, label.1)).or_else(|| map.get(&c)).map(String::as_str)
}

/// Time ranges labelled by speaker, from the windows: each moment inside a window takes the window whose centre is
/// nearest. Ranges of one speaker that touch are joined.
pub fn timeline(a: &FileAnalysis, map: &BTreeMap<String, String>) -> Vec<(i64, i64, String)> {
    let mut wins: Vec<&LabelledWindow> = a.windows.iter().collect();
    wins.sort_by_key(|w| w.start_us);
    let mut out: Vec<(i64, i64, String)> = Vec::new();
    for (i, w) in wins.iter().enumerate() {
        let c = (w.start_us + w.end_us) / 2;
        let lo = match i.checked_sub(1).map(|p| wins[p]) {
            Some(p) if p.end_us > w.start_us => (((p.start_us + p.end_us) / 2 + c) / 2).max(w.start_us),
            _ => w.start_us,
        };
        let hi = match wins.get(i + 1) {
            Some(n) if n.start_us < w.end_us => ((c + (n.start_us + n.end_us) / 2) / 2).min(w.end_us),
            _ => w.end_us,
        };
        let Some(sp) = speaker_of(map, (w.cluster, w.part)) else { continue };
        if hi <= lo {
            continue;
        }
        match out.last_mut() {
            Some(last) if last.2 == sp && last.1 >= lo => last.1 = last.1.max(hi),
            _ => out.push((lo, hi, sp.to_string())),
        }
    }
    out
}

/// A project speaker's voice: mean direction and how many windows it was learned from.
#[derive(Debug, Clone, PartialEq)]
pub struct Voice {
    pub id: String,
    pub centroid: Vec<f32>,
    pub weight: f64,
}

/// One file to match: its key (content id or media id) and its analysis.
#[derive(Debug, Clone, Copy)]
pub struct FileToMatch<'a> {
    pub key: &'a str,
    pub analysis: &'a FileAnalysis,
}

/// Matches the clusters of `files` to project speakers (design D2). `known` are the voices of speakers the project
/// already has. Files are taken in a fixed order (most windows first, then by key), whatever order they come in;
/// each file's clusters are matched to the voices so far by an optimal one-to-one assignment, pairs below
/// `threshold` do not match, and each unmatched cluster becomes a new speaker named by `new_id`. A matched voice
/// moves to the weighted mean. Returns, per file key, the speaker of each local cluster, and the voices after the
/// match (new ones last).
pub fn match_files(
    files: &[FileToMatch<'_>],
    known: &[Voice],
    threshold: f32,
    new_id: &mut dyn FnMut(usize) -> String,
) -> (BTreeMap<String, BTreeMap<String, String>>, Vec<Voice>) {
    let mut order: Vec<&FileToMatch<'_>> = files.iter().collect();
    order.sort_by(|a, b| b.analysis.windows.len().cmp(&a.analysis.windows.len()).then(a.key.cmp(b.key)));
    let mut voices: Vec<Voice> = known.to_vec();
    let mut created = 0usize;
    let mut out = BTreeMap::new();
    for f in order {
        let clusters = &f.analysis.clusters;
        let score: Vec<Vec<f64>> =
            clusters.iter().map(|c| voices.iter().map(|v| dot(&c.centroid, &v.centroid) as f64).collect()).collect();
        // Pairs below the threshold score nothing, so the assignment never trades a good pair for a poor one.
        let gated: Vec<Vec<f64>> = score
            .iter()
            .map(|r| {
                r.iter().map(|s| if *s >= threshold as f64 { *s - threshold as f64 + 1e-6 } else { 0.0 }).collect()
            })
            .collect();
        let pick = assign::maximize(&gated);
        let mut map = BTreeMap::new();
        let mut pending: Vec<(usize, Vec<f32>, f64)> = Vec::new();
        for (ci, c) in clusters.iter().enumerate() {
            let w = c.windows as f64;
            match pick[ci].filter(|&vi| score[ci][vi] >= threshold as f64) {
                Some(vi) => {
                    let v = &mut voices[vi];
                    let mixed: Vec<f32> = v
                        .centroid
                        .iter()
                        .zip(&c.centroid)
                        .map(|(a, b)| ((*a as f64 * v.weight + *b as f64 * w) / (v.weight + w)) as f32)
                        .collect();
                    v.centroid = normalized(&mixed);
                    v.weight += w;
                    map.insert(c.id.clone(), v.id.clone());
                }
                None => pending.push((ci, c.centroid.clone(), w)),
            }
        }
        for (ci, cent, w) in pending {
            let id = new_id(created);
            created += 1;
            map.insert(clusters[ci].id.clone(), id.clone());
            voices.push(Voice { id, centroid: cent, weight: w });
        }
        out.insert(f.key.to_string(), map);
    }
    (out, voices)
}

/// The voices of project speakers from analysed files and their `speakerMap`s: the weighted mean of the clusters
/// (or cluster parts) each speaker holds.
pub fn voices_from(files: &[(&FileAnalysis, &BTreeMap<String, String>)]) -> Vec<Voice> {
    let mut sums: BTreeMap<String, (Vec<f64>, f64)> = BTreeMap::new();
    let mut add = |id: &str, c: &[f32], w: f64| {
        let e = sums.entry(id.to_string()).or_insert_with(|| (vec![0.0; c.len()], 0.0));
        for (s, x) in e.0.iter_mut().zip(c) {
            *s += *x as f64 * w;
        }
        e.1 += w;
    };
    for (a, map) in files {
        for c in &a.clusters {
            let split = c.parts.len() == 2 && (0..2u8).any(|p| map.contains_key(&part_id(&c.id, p)));
            if split {
                for (p, (cent, n)) in c.parts.iter().enumerate() {
                    if let Some(sp) = speaker_of(map, (c.id[1..].parse().unwrap_or(0), p as u8)) {
                        add(sp, cent, *n as f64);
                    }
                }
            } else if let Some(sp) = map.get(&c.id) {
                add(sp, &c.centroid, c.windows as f64);
            }
        }
    }
    sums.into_iter()
        .map(|(id, (s, w))| Voice {
            id,
            centroid: normalized(&s.iter().map(|x| *x as f32).collect::<Vec<_>>()),
            weight: w,
        })
        .collect()
}

/// Where a media file's speaker analysis is cached.
pub fn cache_path(bundle: &Path, key: &str) -> PathBuf {
    bundle.join("cache").join("speakers").join(format!("{key}.json"))
}

/// The cached analysis, when present, of this version, and made with `threshold`.
pub fn load(bundle: &Path, key: &str, threshold: f32) -> Option<FileAnalysis> {
    if !crate::analysis::valid_key(key) {
        return None;
    }
    let a: FileAnalysis = serde_json::from_slice(&std::fs::read(cache_path(bundle, key)).ok()?).ok()?;
    (a.version == VERSION && (a.threshold - threshold).abs() < 1e-6).then_some(a)
}

/// The cached analysis whatever its threshold (for reading labels).
pub fn load_any(bundle: &Path, key: &str) -> Option<FileAnalysis> {
    if !crate::analysis::valid_key(key) {
        return None;
    }
    let a: FileAnalysis = serde_json::from_slice(&std::fs::read(cache_path(bundle, key)).ok()?).ok()?;
    (a.version == VERSION).then_some(a)
}

/// Stores an analysis and, next to it, the window embeddings (`<key>.emb`, little-endian `f32`), so another
/// threshold needs no model work.
pub fn store(bundle: &Path, key: &str, a: &FileAnalysis, embeddings: &[Vec<f32>]) -> std::io::Result<()> {
    if !crate::analysis::valid_key(key) {
        return Err(std::io::Error::new(std::io::ErrorKind::InvalidInput, "bad cache key"));
    }
    let path = cache_path(bundle, key);
    if let Some(d) = path.parent() {
        std::fs::create_dir_all(d)?;
    }
    let emb: Vec<u8> = embeddings
        .iter()
        .flat_map(|e| {
            let mut v = e.clone();
            v.resize(DIM, 0.0);
            v.into_iter().flat_map(f32::to_le_bytes)
        })
        .collect();
    let part = path.with_extension("emb.part");
    std::fs::write(&part, emb)?;
    std::fs::rename(&part, path.with_extension("emb"))?;
    let part = path.with_extension("json.part");
    std::fs::write(&part, serde_json::to_vec(a).map_err(std::io::Error::other)?)?;
    std::fs::rename(&part, &path)
}

/// The cached window embeddings, when their count matches `windows`.
pub fn load_embeddings(bundle: &Path, key: &str, windows: usize) -> Option<Vec<Vec<f32>>> {
    if !crate::analysis::valid_key(key) {
        return None;
    }
    let b = std::fs::read(cache_path(bundle, key).with_extension("emb")).ok()?;
    if b.len() != windows * DIM * 4 {
        return None;
    }
    Some(
        b.chunks_exact(DIM * 4)
            .map(|c| c.chunks_exact(4).map(|x| f32::from_le_bytes([x[0], x[1], x[2], x[3]])).collect())
            .collect(),
    )
}

/// Samples per filter-bank frame shift, for callers that size audio.
pub const FRAME_SHIFT: usize = SHIFT;

#[cfg(test)]
mod tests {
    use super::*;

    fn unit(axis: usize, wobble: f32) -> Vec<f32> {
        let mut v = vec![0.0; 16];
        v[axis] = 1.0;
        v[(axis + 7) % 16] = wobble;
        normalized(&v)
    }

    #[test]
    fn windows_cover_runs_and_skip_short_ones() {
        let w = windows(&[(0, 300_000), (1_000_000, 2_000_000), (2_100_000, 4_000_000)]);
        // The second and third runs join (100 ms apart): 1.0–4.0 s, windows at 1.0, 1.75, 2.5 and the last at 2.5.
        assert_eq!(w.first(), Some(&Window { start_us: 1_000_000, end_us: 2_500_000 }));
        assert_eq!(w.last(), Some(&Window { start_us: 2_500_000, end_us: 4_000_000 }));
        assert_eq!(w.len(), 3);
        assert_eq!(windows(&[(0, 900_000)]), vec![Window { start_us: 0, end_us: 900_000 }]);
        assert!(windows(&[(0, 399_999)]).is_empty());
        let w = windows(&[(0, 3_000_000)]);
        assert_eq!(w.iter().map(|w| w.start_us).collect::<Vec<_>>(), vec![0, 750_000, 1_500_000]);
    }

    #[test]
    fn the_analyzer_batches_and_bounds_memory() {
        let wins = windows(&[(0, 20_000_000)]);
        let n = wins.len();
        let mut a = Analyzer::new(wins.clone());
        let mut calls = Vec::new();
        let mut embed = |data: &[f32], b: usize, t: usize| -> Result<Vec<Vec<f32>>, ()> {
            assert_eq!(data.len(), b * t * BANDS);
            calls.push((b, t));
            Ok((0..b).map(|i| vec![data[i * t * BANDS]; 4]).collect())
        };
        let audio: Vec<f32> = (0..20 * RATE).map(|i| ((i as f32) * 0.01).sin() * 0.3).collect();
        for c in audio.chunks(4000) {
            a.push(c, &mut embed).unwrap();
            assert!(a.buf.len() <= us_to_sample(WINDOW_US) + 4000, "keeps about one window of audio");
        }
        let e = a.finish(&mut embed).unwrap();
        assert_eq!(e.len(), n);
        assert!(e.iter().all(|v| v.len() == 4));
        assert!(calls.iter().all(|(b, _)| *b <= BATCH));
        assert_eq!(calls.iter().map(|(b, _)| b).sum::<usize>(), n);
        // Each window's first frame matches computing that window alone.
        let solo = window_frames(&audio[us_to_sample(wins[3].start_us)..us_to_sample(wins[3].end_us)]);
        assert!((e[3][0] - solo[0]).abs() < 1e-5);
    }

    fn two_voice_file() -> (Vec<Window>, Vec<Vec<f32>>) {
        let wins: Vec<Window> =
            (0..20).map(|i| Window { start_us: i * 750_000, end_us: i * 750_000 + 1_500_000 }).collect();
        // Speaker on axis 0 for windows 0–9, axis 3 for 10–19.
        let emb = (0..20).map(|i| unit(if i < 10 { 0 } else { 3 }, 0.05 * (i % 4) as f32)).collect();
        (wins, emb)
    }

    #[test]
    fn analysis_finds_two_clusters_and_labels_words() {
        let (wins, emb) = two_voice_file();
        let a = analyse(&wins, &emb, DEFAULT_THRESHOLD, "test");
        assert_eq!(a.clusters.len(), 2);
        assert_eq!(a.clusters[0].windows, 10);
        assert!(a.clusters.iter().all(|c| c.parts.len() == 2));
        let labels = word_labels(&a, &[(1_000_000, 1_400_000), (12_000_000, 12_300_000), (40_000_000, 40_100_000)]);
        assert_eq!(labels[0].map(|l| l.0), Some(0));
        assert_eq!(labels[1].map(|l| l.0), Some(1));
        assert_eq!(labels[2], None);
        let map: BTreeMap<String, String> = [("c0".into(), "S1".into()), ("c1".into(), "S2".into())].into();
        let t = timeline(&a, &map);
        assert_eq!(t.len(), 2);
        assert_eq!(t[0].2, "S1");
        assert!(t[0].1 <= t[1].0);
    }

    fn file(axes: &[usize]) -> FileAnalysis {
        let wins: Vec<Window> = (0..axes.len() as i64 * 6)
            .map(|i| Window { start_us: i * 750_000, end_us: i * 750_000 + 1_500_000 })
            .collect();
        let emb: Vec<Vec<f32>> = (0..wins.len()).map(|i| unit(axes[i / 6], 0.03 * (i % 3) as f32)).collect();
        analyse(&wins, &emb, DEFAULT_THRESHOLD, "test")
    }

    #[test]
    fn the_same_voice_in_three_files_is_one_speaker_in_any_order() {
        let (a, b, c) = (file(&[0, 5]), file(&[5]), file(&[0, 5, 9]));
        let files = [
            FileToMatch { key: "a", analysis: &a },
            FileToMatch { key: "b", analysis: &b },
            FileToMatch { key: "c", analysis: &c },
        ];
        let mut ids = |n: usize| format!("S{}", n + 1);
        let (m1, v1) = match_files(&files, &[], DEFAULT_MATCH, &mut ids);
        let rev = [files[2], files[0], files[1]];
        let (m2, v2) = match_files(&rev, &[], DEFAULT_MATCH, &mut ids);
        assert_eq!(m1, m2);
        assert_eq!(v1.len(), 3);
        assert_eq!(v1.iter().map(|v| &v.id).collect::<Vec<_>>(), v2.iter().map(|v| &v.id).collect::<Vec<_>>());
        // Axis 5 is one speaker in all three files.
        let of = |m: &BTreeMap<String, BTreeMap<String, String>>, k: &str, cl: &str| m[k][cl].clone();
        assert_eq!(of(&m1, "a", "c1"), of(&m1, "b", "c0"));
        assert_eq!(of(&m1, "b", "c0"), of(&m1, "c", "c1"));
        assert_ne!(of(&m1, "c", "c0"), of(&m1, "c", "c1"));
        // Known voices keep their ids.
        let known = voices_from(&[(&a, &m1["a"])]);
        let (m3, _) = match_files(&[FileToMatch { key: "b", analysis: &b }], &known, DEFAULT_MATCH, &mut ids);
        assert_eq!(m3["b"]["c0"], of(&m1, "a", "c1"));
    }

    #[test]
    fn a_part_entry_wins_over_its_cluster() {
        let map: BTreeMap<String, String> = [("c0".into(), "S1".into()), ("c0b".into(), "S4".into())].into();
        assert_eq!(speaker_of(&map, (0, 0)), Some("S1"));
        assert_eq!(speaker_of(&map, (0, 1)), Some("S4"));
        assert_eq!(speaker_of(&map, (1, 0)), None);
    }

    #[test]
    fn the_cache_round_trips_with_embeddings() {
        let dir = tempfile::tempdir().unwrap();
        let (wins, emb) = two_voice_file();
        let a = analyse(&wins, &emb, DEFAULT_THRESHOLD, "test");
        let full: Vec<Vec<f32>> = emb
            .iter()
            .map(|e| {
                let mut v = e.clone();
                v.resize(DIM, 0.0);
                v
            })
            .collect();
        store(dir.path(), "abc123", &a, &full).unwrap();
        assert_eq!(load(dir.path(), "abc123", DEFAULT_THRESHOLD), Some(a.clone()));
        assert_eq!(load(dir.path(), "abc123", 0.9), None);
        assert_eq!(load_any(dir.path(), "abc123"), Some(a));
        assert_eq!(load_embeddings(dir.path(), "abc123", 20), Some(full));
        assert_eq!(load_embeddings(dir.path(), "abc123", 21), None);
        assert!(load(dir.path(), "../x", DEFAULT_THRESHOLD).is_none());
    }
}
