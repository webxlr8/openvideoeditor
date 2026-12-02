//! FCPXML 1.10–1.14 for DaVinci Resolve and Final Cut Pro (design D2). V1 is the primary storyline (spine) with
//! gaps; higher video tracks and audio tracks are connected clips on lanes (1, 2, … above; -1, -2, … below), attached
//! to the spine element that covers their start. Titles use the Basic Title effect.
//!
//! One writer serves both editors. It switches value encodings through an [`Encoding`] table per [`Target`]:
//! - position in percent of the frame height, y up; scale over the conform fit; rotation counter-clockwise;
//! - crop as a trim rectangle (Final Cut Pro) or a crop rectangle (Resolve), in percent of the frame height;
//! - a file used for only its sound or only its picture: `srcEnable` (Final Cut Pro) or a clip that holds only the
//!   used component (Resolve, which ignores per-clip enable flags);
//! - retimes: a time map over the whole media (Final Cut Pro) or over the clip (Resolve);
//! - keyframe times from the clip's local start (Final Cut Pro) or from the clip start (Resolve);
//! - volume in dB with fade-in and fade-out.
//!
//! The Resolve values are provisional until measured by round trips (tasks 2.3 and 5.1); `docs/cli/interchange.md`
//! holds the table. Files name their target in a leading comment, so our reader decodes them with the same table.

use std::collections::BTreeMap;

use crate::model::{
    Clip, ClipKind, Rate, Timeline, Track, distinct_media, esc, file_url, fill_over_fit, reference_height, url_path,
};
use crate::props::{Crop, Key, KeyProp, KeyTrack, Props, SourceTc, db_to_pct};
use crate::{Error, Result};

const BASIC_TITLE: &str = ".../Titles.localized/Bumper:Opener.localized/Basic Title.localized/Basic Title.moti";

/// The editor an FCPXML file is written for.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Target {
    #[default]
    Resolve,
    FinalCutPro,
}

impl Target {
    pub const ALL: [Target; 2] = [Target::Resolve, Target::FinalCutPro];

    pub fn parse(s: &str) -> Result<Target> {
        match s.to_ascii_lowercase().replace([' ', '_'], "-").as_str() {
            "resolve" | "davinci" | "davinci-resolve" => Ok(Target::Resolve),
            "fcp" | "finalcut" | "final-cut" | "final-cut-pro" | "fcpx" => Ok(Target::FinalCutPro),
            other => Err(Error::Option(format!("unknown target: {other} (use resolve or fcp)"))),
        }
    }

    pub fn id(self) -> &'static str {
        match self {
            Target::Resolve => "resolve",
            Target::FinalCutPro => "fcp",
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Target::Resolve => "DaVinci Resolve",
            Target::FinalCutPro => "Final Cut Pro",
        }
    }

    /// FCPXML versions the editor opens.
    pub fn versions(self) -> &'static [Version] {
        match self {
            Target::Resolve => &[Version(10), Version(11), Version(12)],
            Target::FinalCutPro => &Version::ALL,
        }
    }

    pub fn encoding(self) -> Encoding {
        match self {
            Target::Resolve => Encoding {
                rotation_sign: -1.0,
                y_sign: -1.0,
                crop_rect: "crop-rect",
                crop_mode: "crop",
                one_sided_as_component: true,
                retime_whole_media: false,
                keyframes_from_clip_start: true,
            },
            Target::FinalCutPro => Encoding {
                rotation_sign: -1.0,
                y_sign: -1.0,
                crop_rect: "trim-rect",
                crop_mode: "trim",
                one_sided_as_component: false,
                retime_whole_media: true,
                keyframes_from_clip_start: false,
            },
        }
    }
}

/// An FCPXML format version, `1.<minor>`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub struct Version(pub u8);

impl Default for Version {
    /// 1.10: the version every supported editor opens.
    fn default() -> Self {
        Version(10)
    }
}

impl Version {
    pub const ALL: [Version; 5] = [Version(10), Version(11), Version(12), Version(13), Version(14)];

    pub fn parse(s: &str) -> Result<Version> {
        let minor = s.trim().strip_prefix("1.").and_then(|m| m.parse::<u8>().ok());
        match minor.map(Version) {
            Some(v) if Version::ALL.contains(&v) => Ok(v),
            _ => Err(Error::Option(format!("unknown FCPXML version: {s} (use 1.10 to 1.14)"))),
        }
    }

    pub fn label(self) -> String {
        format!("1.{}", self.0)
    }
}

/// Target and version of an FCPXML export.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Options {
    pub target: Target,
    pub version: Version,
}

impl Options {
    /// Refuses a version the target does not open, listing the ones it does.
    pub fn check(self) -> Result<()> {
        if self.target.versions().contains(&self.version) {
            return Ok(());
        }
        let ok: Vec<String> = self.target.versions().iter().map(|v| v.label()).collect();
        Err(Error::Option(format!(
            "{} does not open FCPXML {}; use {}",
            self.target.label(),
            self.version.label(),
            ok.join(", ")
        )))
    }
}

/// How a target reads values (see the module documentation).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Encoding {
    pub rotation_sign: f64,
    pub y_sign: f64,
    pub crop_rect: &'static str,
    pub crop_mode: &'static str,
    pub one_sided_as_component: bool,
    pub retime_whole_media: bool,
    pub keyframes_from_clip_start: bool,
}

/// An exact rational number of seconds.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Rat(i64, i64);

impl Rat {
    fn new(n: i64, d: i64) -> Rat {
        let g = gcd(n.abs(), d.abs()).max(1);
        let s = if d < 0 { -1 } else { 1 };
        Rat(s * n / g, s * d / g)
    }

    fn frames(f: i64, rate: Rate) -> Rat {
        Rat::new(f * rate.den as i64, rate.num as i64)
    }

    fn add(self, o: Rat) -> Rat {
        Rat::new(self.0 * o.1 + o.0 * self.1, self.1 * o.1)
    }

    /// Divided by a speed (taken to 1/1000).
    fn over_speed(self, speed: f64) -> Rat {
        let milli = (speed * 1000.0).round().max(1.0) as i64;
        Rat::new(self.0 * 1000, self.1 * milli)
    }

    fn text(self) -> String {
        match self {
            Rat(0, _) => "0s".into(),
            Rat(n, 1) => format!("{n}s"),
            Rat(n, d) => format!("{n}/{d}s"),
        }
    }
}

/// Rational time string for a frame count: `N*den/num s`, reduced.
pub fn t(frames: i64, rate: Rate) -> String {
    Rat::frames(frames, rate).text()
}

fn gcd(a: i64, b: i64) -> i64 {
    if b == 0 { a.max(1) } else { gcd(b, a % b) }
}

/// Parses `1001/30000s`, `5s`, `0s` to seconds.
pub fn parse_t(s: &str) -> Option<f64> {
    let s = s.trim().strip_suffix('s')?;
    match s.split_once('/') {
        Some((a, b)) => Some(a.parse::<f64>().ok()? / b.parse::<f64>().ok()?),
        None => s.parse().ok(),
    }
}

fn num(v: f64) -> String {
    let r = (v * 10_000.0).round() / 10_000.0;
    if r == 0.0 { "0".into() } else { format!("{r}") }
}

fn db(v: f64) -> String {
    format!("{}dB", num((v * 100.0).round() / 100.0))
}

/// Our easing name → FCPXML keyframe `interp`.
fn interp(easing: &str) -> Option<&'static str> {
    match easing {
        "ease-in" => Some("easeIn"),
        "ease-out" => Some("easeOut"),
        "ease-in-out" | "ease" => Some("ease"),
        _ => None,
    }
}

fn easing_of(interp: Option<&str>) -> &'static str {
    match interp {
        Some("easeIn") => "ease-in",
        Some("easeOut") => "ease-out",
        Some("ease") => "ease-in-out",
        _ => "linear",
    }
}

/// Frame geometry and conversions for one timeline.
struct Geometry {
    frame: (u32, u32),
    ref_h: f64,
}

impl Geometry {
    fn of(tl: &Timeline) -> Geometry {
        Geometry { frame: (tl.width, tl.height), ref_h: reference_height(tl.width, tl.height) }
    }

    fn pos(&self, px: f64) -> f64 {
        px / self.ref_h * 100.0
    }

    fn px(&self, units: f64) -> f64 {
        units * self.ref_h / 100.0
    }

    /// The fitted source size in percent of the frame height: (width, height).
    fn fitted(&self, media: Option<(u32, u32)>) -> (f64, f64) {
        let (w, h) = (self.frame.0 as f64, self.frame.1 as f64);
        match media {
            Some((fw, fh)) if fw > 0 && fh > 0 => {
                let fit = (w / fw as f64).min(h / fh as f64);
                (fw as f64 * fit / h * 100.0, fh as f64 * fit / h * 100.0)
            }
            _ => (w / h * 100.0, 100.0),
        }
    }
}

struct Writer<'a> {
    rate: Rate,
    enc: Encoding,
    geo: &'a Geometry,
    assets: BTreeMap<String, (String, Option<SourceTc>)>, // path → (asset id, start timecode)
    out: &'a mut String,
}

impl Writer<'_> {
    /// Keyframe time for a frame from the clip start: from the local `start` or from 0, per target.
    fn key_time(&self, local_start: Rat, frame: i64) -> String {
        let rel = Rat::frames(frame, self.rate);
        if self.enc.keyframes_from_clip_start { rel.text() } else { local_start.add(rel).text() }
    }

    fn keyframes(&self, local_start: Rat, track: &KeyTrack, value: &dyn Fn(f64) -> String) -> String {
        let interp = interp(&track.easing).map(|i| format!(" interp=\"{i}\"")).unwrap_or_default();
        let keys: String = track
            .keys
            .iter()
            .map(|k| {
                format!(
                    "<keyframe time=\"{}\" value=\"{}\"{interp}/>",
                    self.key_time(local_start, k.frame),
                    value(k.value)
                )
            })
            .collect();
        format!("<keyframeAnimation>{keys}</keyframeAnimation>")
    }

    /// `adjust-*` elements for a clip's picture and sound, in the order the format requires.
    fn adjustments(&self, c: &Clip, local_start: Rat, picture: bool, sound: bool) -> String {
        let p = &c.props;
        let e = self.enc;
        let g = self.geo;
        let mut s = String::new();
        if picture && !p.crop.is_empty() {
            let (fw, fh) = g.fitted(p.media_size);
            let cr = p.crop;
            s.push_str(&format!(
                "<adjust-crop mode=\"{}\"><{} left=\"{}\" top=\"{}\" right=\"{}\" bottom=\"{}\"/></adjust-crop>",
                e.crop_mode,
                e.crop_rect,
                num(cr.left / 100.0 * fw),
                num(cr.top / 100.0 * fh),
                num(cr.right / 100.0 * fw),
                num(cr.bottom / 100.0 * fh)
            ));
        }
        let fit = fill_over_fit(p.media_size, g.frame);
        let xf = p.transform;
        let animated = |k: KeyProp| p.keys(k).filter(|_| picture);
        if picture
            && (!xf.is_identity()
                || (fit - 1.0).abs() > 1e-6
                || [KeyProp::X, KeyProp::Y, KeyProp::Scale, KeyProp::Rotation]
                    .into_iter()
                    .any(|k| animated(k).is_some()))
        {
            let flip = if xf.flip_x { -1.0 } else { 1.0 };
            let pos = |x: f64, y: f64| format!("{} {}", num(g.pos(x)), num(e.y_sign * g.pos(y)));
            let scale = |s: f64| format!("{} {}", num(flip * s * fit), num(s * fit));
            let mut params = String::new();
            if animated(KeyProp::X).is_some() || animated(KeyProp::Y).is_some() {
                // Position is one parameter: keyframes at every time either axis has one.
                let mut frames: Vec<i64> = [KeyProp::X, KeyProp::Y]
                    .into_iter()
                    .filter_map(animated)
                    .flat_map(|k| k.keys.iter().map(|k| k.frame))
                    .collect();
                frames.sort_unstable();
                frames.dedup();
                let at = |k: KeyProp, f: i64, d: f64| animated(k).and_then(|k| k.value_at(f)).unwrap_or(d);
                let easing =
                    animated(KeyProp::X).or(animated(KeyProp::Y)).map(|k| k.easing.clone()).unwrap_or_default();
                let track = KeyTrack {
                    property: KeyProp::X,
                    easing,
                    keys: frames.iter().map(|f| Key { frame: *f, value: *f as f64 }).collect(),
                };
                let value = |f: f64| pos(at(KeyProp::X, f as i64, xf.x), at(KeyProp::Y, f as i64, xf.y));
                params.push_str(&format!(
                    "<param name=\"position\">{}</param>",
                    self.keyframes(local_start, &track, &value)
                ));
            }
            if let Some(k) = animated(KeyProp::Scale) {
                params.push_str(&format!("<param name=\"scale\">{}</param>", self.keyframes(local_start, k, &scale)));
            }
            if let Some(k) = animated(KeyProp::Rotation) {
                let rot = |r: f64| num(e.rotation_sign * r);
                params.push_str(&format!("<param name=\"rotation\">{}</param>", self.keyframes(local_start, k, &rot)));
            }
            s.push_str(&format!(
                "<adjust-transform position=\"{}\" scale=\"{}\" rotation=\"{}\" anchor=\"0 0\">{params}</adjust-transform>",
                pos(xf.x, xf.y),
                scale(xf.scale),
                num(e.rotation_sign * xf.rotation)
            ));
        }
        if picture && ((p.opacity - 1.0).abs() > 1e-6 || animated(KeyProp::Opacity).is_some()) {
            let params = animated(KeyProp::Opacity)
                .map(|k| format!("<param name=\"amount\">{}</param>", self.keyframes(local_start, k, &|v| num(v))))
                .unwrap_or_default();
            s.push_str(&format!("<adjust-blend amount=\"{}\">{params}</adjust-blend>", num(p.opacity)));
        }
        let vol_keys = p.keys(KeyProp::Volume).filter(|_| sound);
        if sound && (p.volume_db.abs() > 1e-6 || p.fade_in > 0 || p.fade_out > 0 || vol_keys.is_some()) {
            let mut param = String::new();
            if p.fade_in > 0 {
                param.push_str(&format!("<fadeIn type=\"easeIn\" duration=\"{}\"/>", t(p.fade_in, self.rate)));
            }
            if p.fade_out > 0 {
                param.push_str(&format!("<fadeOut type=\"easeOut\" duration=\"{}\"/>", t(p.fade_out, self.rate)));
            }
            if let Some(k) = vol_keys {
                param.push_str(&self.keyframes(local_start, k, &|v| db(crate::props::pct_to_db(v))));
            }
            let param = if param.is_empty() { param } else { format!("<param name=\"amount\">{param}</param>") };
            s.push_str(&format!("<adjust-volume amount=\"{}\">{param}</adjust-volume>", db(p.volume_db)));
        }
        s
    }

    fn clip_xml(&mut self, c: &Clip, offset: i64, lane: Option<i32>, children: &str) {
        let lane_attr = lane.map(|l| format!(" lane=\"{l}\"")).unwrap_or_default();
        let enabled = if c.enabled { "" } else { " enabled=\"0\"" };
        let r = self.rate;
        match (&c.kind, &c.path) {
            (ClipKind::Title, _) => {
                let text = esc(c.text.as_deref().unwrap_or(&c.name));
                let local = Rat::new(3600, 1);
                let adjust = self.adjustments(c, local, true, false);
                self.out.push_str(&format!(
                    "<title ref=\"rT\"{lane_attr} name=\"{}\" offset=\"{}\" start=\"3600s\" duration=\"{}\"{enabled}>{adjust}<text><text-style ref=\"ts{}\">{text}</text-style></text><text-style-def id=\"ts{}\"><text-style font=\"Helvetica\" fontSize=\"72\" fontColor=\"1 1 1 1\" alignment=\"center\"/></text-style-def>{children}</title>",
                    esc(&c.name),
                    t(offset, r),
                    t(c.duration(), r),
                    c.start,
                    c.start
                ));
            }
            (_, Some(p)) => {
                let (id, tc) = self.assets.get(&p.display().to_string()).cloned().unwrap_or_default();
                let asset_start =
                    tc.map(|tc| Rat::new(tc.seconds_rational().0, tc.seconds_rational().1)).unwrap_or(Rat(0, 1));
                let retimed = (c.speed - 1.0).abs() > 1e-6;
                let src_in = asset_start.add(Rat::frames(c.source_in, r));
                let media_dur = c.media_duration.unwrap_or(c.source_out()).max(c.source_out());
                // Local start (in the clip's own, possibly retimed, time) and the time map.
                let (local_start, retime) = if !retimed {
                    (src_in, String::new())
                } else if self.enc.retime_whole_media {
                    let whole = Rat::frames(media_dur, r);
                    (
                        Rat::frames(c.source_in, r).over_speed(c.speed).add(asset_start),
                        format!(
                            "<timeMap><timept time=\"{}\" value=\"{}\" interp=\"linear\"/><timept time=\"{}\" value=\"{}\" interp=\"linear\"/></timeMap>",
                            asset_start.text(),
                            asset_start.text(),
                            asset_start.add(whole.over_speed(c.speed)).text(),
                            asset_start.add(whole).text()
                        ),
                    )
                } else {
                    (
                        src_in,
                        format!(
                            "<timeMap><timept time=\"0s\" value=\"{}\" interp=\"linear\"/><timept time=\"{}\" value=\"{}\" interp=\"linear\"/></timeMap>",
                            src_in.text(),
                            t(c.duration(), r),
                            asset_start.add(Rat::frames(c.source_out(), r)).text()
                        ),
                    )
                };
                let picture = c.has_video && c.kind != ClipKind::Audio;
                let sound = c.has_audio;
                let adjust = self.adjustments(c, local_start, picture, sound);
                let audio_role = if c.kind == ClipKind::Audio { " audioRole=\"dialogue\"" } else { "" };
                // One side of a file that has both.
                let one_sided = match (picture, sound) {
                    (false, true) if c.media_video => Some("audio"),
                    (true, false) if c.media_audio && c.kind == ClipKind::Video => Some("video"),
                    _ => None,
                };
                let head = format!(
                    "name=\"{}\" offset=\"{}\" start=\"{}\" duration=\"{}\"",
                    esc(&c.name),
                    t(offset, r),
                    local_start.text(),
                    t(c.duration(), r)
                );
                match one_sided {
                    Some(side) if self.enc.one_sided_as_component => {
                        // A clip holding only the used component, laid out in the file's own time.
                        let role = if side == "audio" { " role=\"dialogue\"" } else { "" };
                        self.out.push_str(&format!(
                            "<clip{lane_attr} {head}{enabled}>{retime}<{side} ref=\"{id}\" offset=\"{}\" start=\"{}\" duration=\"{}\"{role}/>{adjust}{children}</clip>",
                            asset_start.text(),
                            asset_start.text(),
                            t(media_dur, r)
                        ));
                    }
                    _ => {
                        let src_enable = one_sided.map(|s| format!(" srcEnable=\"{s}\"")).unwrap_or_default();
                        self.out.push_str(&format!(
                            "<asset-clip ref=\"{id}\"{lane_attr} {head}{src_enable}{enabled}{audio_role}>{retime}{adjust}{children}</asset-clip>"
                        ));
                    }
                }
            }
            _ => {}
        }
    }
}

/// Writes the timeline for the default target and version.
pub fn write(tl: &Timeline) -> String {
    write_with(tl, Options::default())
}

/// Writes the timeline for a target and version (check the pair with [`Options::check`] first).
pub fn write_with(tl: &Timeline, opts: Options) -> String {
    let r = tl.rate;
    let enc = opts.target.encoding();
    let geo = Geometry::of(tl);
    let mut res = String::new();
    res.push_str(&format!(
        "<format id=\"r1\" name=\"FFVideoFormat{}p{}\" frameDuration=\"{}\" width=\"{}\" height=\"{}\"/>",
        tl.height,
        if r.ntsc() { format!("{:.2}", r.fps()).replace('.', "") } else { r.timebase().to_string() },
        t(1, r),
        tl.width,
        tl.height
    ));
    res.push_str(&format!("<effect id=\"rT\" name=\"Basic Title\" uid=\"{BASIC_TITLE}\"/>"));
    let all: Vec<&Clip> = tl.video.iter().chain(&tl.audio).flat_map(|t| &t.clips).collect();
    let mut assets = BTreeMap::new();
    for (n, (key, c)) in distinct_media(tl).into_iter().enumerate() {
        let id = format!("a{}", n + 1);
        // `distinct_media` only returns clips with a path.
        let Some(path) = c.path.as_ref() else { continue };
        let uses: Vec<&&Clip> = all.iter().filter(|u| u.path.as_ref() == Some(path)).collect();
        let has_video = uses.iter().any(|u| u.media_video || u.has_video);
        let has_audio = uses.iter().any(|u| u.media_audio || u.has_audio || u.kind == ClipKind::Audio);
        let tc = c.source_tc;
        let start = tc.map(|tc| Rat::new(tc.seconds_rational().0, tc.seconds_rational().1)).unwrap_or(Rat(0, 1));
        // A picture of its own size gets its own format, so editors (and our reader) know its fit.
        let fmt = match c.props.media_size.filter(|s| has_video && *s != (tl.width, tl.height)) {
            Some((w, h)) => {
                let f = format!("r{}", n + 2);
                res.push_str(&format!(
                    "<format id=\"{f}\" name=\"FFVideoFormatRateUndefined\" width=\"{w}\" height=\"{h}\"/>"
                ));
                f
            }
            None => "r1".to_string(),
        };
        res.push_str(&format!(
            "<asset id=\"{id}\" name=\"{}\" start=\"{}\" duration=\"{}\" hasVideo=\"{}\" hasAudio=\"{}\" format=\"{fmt}\"{}><media-rep kind=\"original-media\" src=\"{}\"/></asset>",
            esc(&c.stem()),
            start.text(),
            t(c.media_duration.unwrap_or(c.source_out()).max(1), r),
            u8::from(has_video),
            u8::from(has_audio),
            if has_audio { " audioSources=\"1\" audioChannels=\"2\"" } else { "" },
            esc(&file_url(path))
        ));
        assets.insert(key, (id, tc));
    }

    // Spine: V1 with gaps; every element knows its [offset, end) on the timeline.
    let empty = Track::default();
    let v1 = tl.video.first().unwrap_or(&empty);
    let total = tl.duration().max(1);
    let mut spine: Vec<(i64, i64, Option<&Clip>)> = Vec::new();
    let mut cursor = 0;
    for c in &v1.clips {
        if c.start > cursor {
            spine.push((cursor, c.start, None));
        }
        spine.push((c.start, c.end, Some(c)));
        cursor = c.end;
    }
    if cursor < total {
        spine.push((cursor, total, None));
    }
    // Connected clips per spine element.
    let mut connected: Vec<Vec<(i32, &Clip)>> = vec![Vec::new(); spine.len()];
    let lanes = tl
        .video
        .iter()
        .skip(1)
        .enumerate()
        .map(|(i, tr)| (i as i32 + 1, tr))
        .chain(tl.audio.iter().enumerate().map(|(i, tr)| (-(i as i32) - 1, tr)));
    for (lane, tr) in lanes {
        for c in &tr.clips {
            let host = spine
                .iter()
                .position(|(s, e, _)| *s <= c.start && c.start < *e)
                .unwrap_or(spine.len().saturating_sub(1));
            connected[host].push((lane, c));
        }
    }

    let mut body = String::new();
    {
        let mut w = Writer { rate: r, enc, geo: &geo, assets, out: &mut body };
        for (i, (s, e, clip)) in spine.iter().enumerate() {
            // Children are positioned in the parent's local time: parent start + (timeline time - parent offset).
            let parent_start = clip.map(|c| local_start_frames(c, &w)).unwrap_or(Rat(0, 1));
            let mut kids = String::new();
            {
                let mut cw = Writer { rate: r, enc, geo: &geo, assets: w.assets.clone(), out: &mut kids };
                for (lane, c) in &connected[i] {
                    let at = parent_start.add(Rat::frames(c.start - s, r));
                    cw.clip_at(c, at, Some(*lane));
                }
            }
            match clip {
                Some(c) => w.clip_xml(c, *s, None, &kids),
                None => w.out.push_str(&format!(
                    "<gap name=\"Gap\" offset=\"{}\" start=\"0s\" duration=\"{}\">{kids}</gap>",
                    t(*s, r),
                    t(e - s, r)
                )),
            }
        }
    }
    let comment = format!(
        "<!-- ove-target: {}; position in percent of the frame height, y up; scale over the conform fit; rotation counter-clockwise; keyframe times from the clip {} -->\n",
        opts.target.id(),
        if enc.keyframes_from_clip_start { "start" } else { "local start" }
    );
    format!(
        "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n<!DOCTYPE fcpxml>\n{comment}<fcpxml version=\"{}\"><resources>{res}</resources><library><event name=\"{name}\"><project name=\"{name}\"><sequence format=\"r1\" duration=\"{}\" tcStart=\"0s\" tcFormat=\"NDF\" audioLayout=\"stereo\" audioRate=\"48k\"><spine>{body}</spine></sequence></project></event></library></fcpxml>\n",
        opts.version.label(),
        t(total, r),
        name = esc(&tl.name)
    )
}

/// The local start of a spine clip, which connected clips are positioned against.
fn local_start_frames(c: &Clip, w: &Writer) -> Rat {
    if c.kind == ClipKind::Title {
        return Rat::new(3600, 1);
    }
    let tc = c
        .path
        .as_ref()
        .and_then(|p| w.assets.get(&p.display().to_string()))
        .and_then(|(_, tc)| *tc)
        .map(|tc| Rat::new(tc.seconds_rational().0, tc.seconds_rational().1))
        .unwrap_or(Rat(0, 1));
    let src = Rat::frames(c.source_in, w.rate);
    if (c.speed - 1.0).abs() > 1e-6 && w.enc.retime_whole_media { src.over_speed(c.speed).add(tc) } else { src.add(tc) }
}

impl Writer<'_> {
    /// A connected clip at an offset given as an exact time in the parent's local time.
    fn clip_at(&mut self, c: &Clip, at: Rat, lane: Option<i32>) {
        let mut s = String::new();
        {
            let mut w =
                Writer { rate: self.rate, enc: self.enc, geo: self.geo, assets: self.assets.clone(), out: &mut s };
            w.clip_xml(c, 0, lane, "");
        }
        // `clip_xml` wrote offset 0s; put the exact offset in.
        let s = s.replacen(" offset=\"0s\"", &format!(" offset=\"{}\"", at.text()), 1);
        self.out.push_str(&s);
    }
}

/// (name, source path, start seconds, duration seconds, has video, has audio, picture size) of an `asset` resource.
type AssetInfo = (String, Option<std::path::PathBuf>, f64, Option<f64>, bool, bool, Option<(u32, u32)>);

/// Value of a piecewise-linear time map at a local time.
fn map_at(pts: &[(f64, f64)], x: f64) -> f64 {
    match pts {
        [] => x,
        [p] => p.1 + (x - p.0),
        _ => {
            let i = pts.windows(2).position(|w| x <= w[1].0).unwrap_or(pts.len() - 2);
            let (a, b) = (pts[i], pts[i + 1]);
            if (b.0 - a.0).abs() < 1e-12 { a.1 } else { a.1 + (b.1 - a.1) * (x - a.0) / (b.0 - a.0) }
        }
    }
}

fn pair(s: &str) -> Option<(f64, f64)> {
    let mut it = s.split_whitespace().map(|v| v.parse::<f64>().ok());
    Some((it.next()??, it.next()??))
}

fn param<'a, 'i>(el: roxmltree::Node<'a, 'i>, name: &str) -> Option<roxmltree::Node<'a, 'i>> {
    el.children().find(|c| c.has_tag_name("param") && c.attribute("name") == Some(name))
}

fn parse_db(s: &str) -> Option<f64> {
    s.trim().trim_end_matches("dB").trim().parse().ok()
}

/// Reads FCPXML with the target its leading comment names (Final Cut Pro's published encodings without one).
pub fn read(text: &str) -> Result<Timeline> {
    read_as(text, None)
}

/// The `fcpxml` element's `version` (`1.11`), when the text is FCPXML.
pub fn version_of(text: &str) -> Option<String> {
    let doc = roxmltree::Document::parse_with_options(text, crate::model::xml_options()).ok()?;
    let root = doc.root_element();
    (root.tag_name().name() == "fcpxml").then(|| root.attribute("version").map(str::to_string)).flatten()
}

/// Reads FCPXML; `target` overrides the target the file names.
pub fn read_as(text: &str, target: Option<Target>) -> Result<Timeline> {
    let doc = roxmltree::Document::parse_with_options(text, crate::model::xml_options())
        .map_err(|e| Error::Parse(format!("not valid XML: {e}")))?;
    let root = doc.root_element();
    if root.tag_name().name() != "fcpxml" {
        return Err(Error::Parse("the file is not FCPXML".into()));
    }
    // Our files name their target; others are read with the published encodings (Final Cut Pro's).
    let target = target
        .or_else(|| {
            doc.root()
                .children()
                .filter(|n| n.is_comment())
                .find_map(|n| {
                    n.text()?.trim().strip_prefix("ove-target:")?.split(';').next().map(str::trim).map(Target::parse)
                })
                .and_then(|t| t.ok())
        })
        .unwrap_or(Target::FinalCutPro);
    let enc = target.encoding();
    let find = |name: &str| root.descendants().find(|n| n.has_tag_name(name));
    let format = find("format");
    let fd = format.and_then(|f| f.attribute("frameDuration")).and_then(parse_t).unwrap_or(1.0 / 30.0);
    let rate = Rate::from_fps(1.0 / fd);
    let (width, height) = (
        format.and_then(|f| f.attribute("width")).and_then(|w| w.parse().ok()).unwrap_or(1920),
        format.and_then(|f| f.attribute("height")).and_then(|h| h.parse().ok()).unwrap_or(1080),
    );
    let geo = Geometry { frame: (width, height), ref_h: reference_height(width, height) };
    // Picture sizes by format id.
    let formats: BTreeMap<&str, (u32, u32)> = root
        .descendants()
        .filter(|n| n.has_tag_name("format"))
        .filter_map(|f| {
            Some((f.attribute("id")?, (f.attribute("width")?.parse().ok()?, f.attribute("height")?.parse().ok()?)))
        })
        .collect();
    let mut assets: BTreeMap<String, AssetInfo> = BTreeMap::new();
    for a in root.descendants().filter(|n| n.has_tag_name("asset")) {
        let src = a
            .attribute("src")
            .or_else(|| a.descendants().find(|n| n.has_tag_name("media-rep")).and_then(|m| m.attribute("src")));
        assets.insert(
            a.attribute("id").unwrap_or("").to_string(),
            (
                a.attribute("name").unwrap_or("").to_string(),
                src.map(url_path),
                a.attribute("start").and_then(parse_t).unwrap_or(0.0),
                a.attribute("duration").and_then(parse_t),
                a.attribute("hasVideo") != Some("0"),
                a.attribute("hasAudio") == Some("1"),
                a.attribute("format").and_then(|f| formats.get(f).copied()),
            ),
        );
    }
    let fr = |s: Option<&str>| s.and_then(parse_t).map(|x| (x * rate.fps()).round() as i64).unwrap_or(0);
    let spine = find("spine").ok_or_else(|| Error::Parse("FCPXML has no spine".into()))?;
    let name = find("project").and_then(|p| p.attribute("name")).unwrap_or("Imported FCPXML").to_string();
    let mut lanes: BTreeMap<i32, Track> = BTreeMap::new();

    // Extended properties from `adjust-*` elements.
    let props_of = |n: roxmltree::Node, local_start: f64, media: Option<(u32, u32)>| -> Props {
        let mut p = Props { media_size: media, ..Props::default() };
        let child = |name: &str| n.children().find(|c| c.has_tag_name(name));
        let rel = |time: &str| -> i64 {
            let s = parse_t(time).unwrap_or(0.0);
            let s = if enc.keyframes_from_clip_start { s } else { s - local_start };
            (s * rate.fps()).round() as i64
        };
        let keys = |param: roxmltree::Node, f: &dyn Fn(&str) -> Option<f64>| -> (Vec<(i64, f64)>, &'static str) {
            let kf: Vec<roxmltree::Node> = param.descendants().filter(|k| k.has_tag_name("keyframe")).collect();
            let easing = easing_of(kf.first().and_then(|k| k.attribute("interp")));
            (kf.iter().filter_map(|k| Some((rel(k.attribute("time")?), f(k.attribute("value")?)?))).collect(), easing)
        };
        let push = |p: &mut Props, prop: KeyProp, (ks, easing): (Vec<(i64, f64)>, &str)| {
            if !ks.is_empty() {
                p.keyframes.push(KeyTrack {
                    property: prop,
                    easing: easing.into(),
                    keys: ks.into_iter().map(|(frame, value)| Key { frame, value }).collect(),
                });
            }
        };
        if let Some(c) = child("adjust-crop") {
            let (fw, fh) = geo.fitted(media);
            if let Some(rect) = c.children().find(|r| r.has_tag_name("trim-rect") || r.has_tag_name("crop-rect")) {
                let v = |k: &str| rect.attribute(k).and_then(|v| v.parse::<f64>().ok()).unwrap_or(0.0);
                p.crop = Crop {
                    left: v("left") / fw * 100.0,
                    top: v("top") / fh * 100.0,
                    right: v("right") / fw * 100.0,
                    bottom: v("bottom") / fh * 100.0,
                };
            }
        }
        let fit = fill_over_fit(media, geo.frame);
        if let Some(x) = child("adjust-transform") {
            if let Some((px, py)) = x.attribute("position").and_then(pair) {
                p.transform.x = geo.px(px);
                p.transform.y = enc.y_sign * geo.px(py);
            }
            if let Some((sx, sy)) = x.attribute("scale").and_then(pair) {
                p.transform.flip_x = sx < 0.0;
                p.transform.scale = sy / fit;
            }
            if let Some(r) = x.attribute("rotation").and_then(|r| r.parse::<f64>().ok()) {
                p.transform.rotation = enc.rotation_sign * r;
            }
            if let Some(pp) = param(x, "position") {
                let xs = keys(pp, &|v| pair(v).map(|(x, _)| geo.px(x)));
                let ys = keys(pp, &|v| pair(v).map(|(_, y)| enc.y_sign * geo.px(y)));
                push(&mut p, KeyProp::X, xs);
                push(&mut p, KeyProp::Y, ys);
            }
            if let Some(sp) = param(x, "scale") {
                push(&mut p, KeyProp::Scale, keys(sp, &|v| pair(v).map(|(_, y)| y / fit)));
            }
            if let Some(rp) = param(x, "rotation") {
                push(&mut p, KeyProp::Rotation, keys(rp, &|v| v.parse::<f64>().ok().map(|r| enc.rotation_sign * r)));
            }
        }
        if let Some(b) = child("adjust-blend") {
            if let Some(a) = b.attribute("amount").and_then(|a| a.parse::<f64>().ok()) {
                p.opacity = a;
            }
            if let Some(ap) = param(b, "amount") {
                push(&mut p, KeyProp::Opacity, keys(ap, &|v| v.parse().ok()));
            }
        }
        if let Some(v) = child("adjust-volume") {
            if let Some(a) = v.attribute("amount").and_then(parse_db) {
                p.volume_db = a;
            }
            if let Some(ap) = param(v, "amount") {
                let fade = |tag: &str| {
                    ap.children().find(|c| c.has_tag_name(tag)).map(|f| fr(f.attribute("duration"))).unwrap_or(0)
                };
                p.fade_in = fade("fadeIn");
                p.fade_out = fade("fadeOut");
                push(&mut p, KeyProp::Volume, keys(ap, &|v| parse_db(v).map(db_to_pct)));
            }
        }
        p.keyframes.sort_by_key(|k| k.property);
        p
    };

    let make = |n: roxmltree::Node, start: i64| -> Option<Clip> {
        let dur = fr(n.attribute("duration"));
        let tag = n.tag_name().name();
        let local = n.attribute("start").and_then(parse_t).unwrap_or(0.0);
        let enabled = n.attribute("enabled") != Some("0");
        let pts: Option<Vec<(f64, f64)>> = n.children().find(|c| c.has_tag_name("timeMap")).map(|tm| {
            tm.children()
                .filter(|c| c.has_tag_name("timept"))
                .filter_map(|p| Some((parse_t(p.attribute("time")?)?, parse_t(p.attribute("value")?)?)))
                .collect()
        });
        let speed = pts.as_deref().map(|pts| match pts {
            [a, .., b] if b.0 > a.0 => (b.1 - a.1) / (b.0 - a.0),
            _ => 1.0,
        });
        // A map that starts at 0 with the in-point as its value is over the clip (`start` is the in-point); any
        // other map is over the whole media (the in-point is the map's value at `start`).
        let source_at = |asset_start: f64| -> f64 {
            match pts.as_deref() {
                Some([first, ..]) if first.0 == 0.0 && first.1 > 0.0 && (first.1 - local).abs() < 1e-6 => {
                    local - asset_start
                }
                Some(p) if !p.is_empty() => map_at(p, local) - asset_start,
                _ => local - asset_start,
            }
        };
        match tag {
            "asset-clip" | "clip" | "video" | "audio" => {
                // A `clip` holding a single `audio` or `video` component uses only that side of its file.
                let component: Vec<roxmltree::Node> = if tag == "clip" {
                    n.children().filter(|c| c.has_tag_name("audio") || c.has_tag_name("video")).collect()
                } else {
                    Vec::new()
                };
                let r = n.attribute("ref").or_else(|| {
                    n.descendants().find(|c| c.attribute("ref").is_some()).and_then(|c| c.attribute("ref"))
                })?;
                let (aname, path, astart, adur, hv, ha, size) = assets.get(r)?.clone();
                let only_audio = tag == "audio"
                    || n.attribute("srcEnable") == Some("audio")
                    || (!component.is_empty() && component.iter().all(|c| c.has_tag_name("audio")))
                    || (!hv && ha);
                let only_video = n.attribute("srcEnable") == Some("video")
                    || (!component.is_empty() && component.iter().all(|c| c.has_tag_name("video")));
                let source_in = (source_at(astart) * rate.fps()).round() as i64;
                let props = props_of(n, local, size.filter(|_| hv));
                Some(Clip {
                    name: n.attribute("name").map(str::to_string).unwrap_or(aname),
                    kind: if only_audio { ClipKind::Audio } else { ClipKind::Video },
                    path,
                    start,
                    end: start + dur,
                    source_in,
                    speed: speed.unwrap_or(1.0),
                    media_duration: adur.map(|d| (d * rate.fps()).round() as i64),
                    has_audio: ha && !only_video,
                    has_video: hv && !only_audio,
                    media_video: hv,
                    media_audio: ha,
                    props,
                    enabled,
                    source_tc: (astart > 0.0).then(|| SourceTc {
                        frames: (astart * rate.fps()).round() as i64,
                        rate,
                        drop_frame: false,
                    }),
                    ..Default::default()
                })
            }
            "title" => {
                let text: String = n
                    .descendants()
                    .filter(|c| c.has_tag_name("text-style") && c.parent().is_some_and(|p| p.has_tag_name("text")))
                    .filter_map(|c| c.text())
                    .collect();
                Some(Clip {
                    name: n.attribute("name").unwrap_or("Title").to_string(),
                    kind: ClipKind::Title,
                    start,
                    end: start + dur,
                    has_video: true,
                    text: Some(text),
                    props: props_of(n, local, None),
                    enabled,
                    ..Default::default()
                })
            }
            _ => None,
        }
    };
    for el in spine.children().filter(|n| n.is_element()) {
        let off = fr(el.attribute("offset"));
        let el_start = el.attribute("start").and_then(parse_t).unwrap_or(0.0);
        if let Some(c) = make(el, off) {
            lanes.entry(0).or_insert_with(|| Track { name: "V1".into(), ..Default::default() }).clips.push(c);
        }
        for k in el.children().filter(|n| n.is_element() && n.attribute("lane").is_some()) {
            let lane: i32 = k.attribute("lane").and_then(|l| l.parse().ok()).unwrap_or(1);
            let rel = k.attribute("offset").and_then(parse_t).unwrap_or(0.0) - el_start;
            let at = off + (rel * rate.fps()).round() as i64;
            if let Some(c) = make(k, at) {
                lanes
                    .entry(lane)
                    .or_insert_with(|| Track {
                        name: if lane > 0 { format!("V{}", lane + 1) } else { format!("A{}", -lane) },
                        ..Default::default()
                    })
                    .clips
                    .push(c);
            }
        }
    }
    let mut video = vec![];
    let mut audio = vec![];
    for (lane, mut tr) in lanes {
        tr.clips.sort_by_key(|c| c.start);
        if lane >= 0 { video.push(tr) } else { audio.insert(0, tr) }
    }
    Ok(Timeline { name, rate, width, height, video, audio, notes: vec![] })
}
