//! Final Cut Pro 7 XML (xmeml v5), the format Premiere Pro imports and exports. Tracks bottom-first; every clip
//! references a `file` element (full definition on first use, `<file id="…"/>` after).
//!
//! Extended properties (design D3): a video clip carries the Basic Motion filter (scale in percent of the source's
//! own size, rotation clockwise, centre as a fraction of the frame width and height from the centre, y down), the Crop
//! filter (percent per side) and the Opacity filter (percent); its sound, on the audio tracks, carries the Audio
//! Levels filter (linear gain, 1 = 0 dB). Keyframes are `keyframe` elements whose `when` is a frame of the source
//! (the in-point plus the frames from the clip start). Audio fades are fade-from-silence and fade-to-silence
//! transitions at the clip edges. A file's start timecode is its `timecode` element.

use std::collections::BTreeMap;

use crate::model::{Clip, ClipKind, Rate, Timeline, Track, esc, file_url, reference_height, url_path};
use crate::props::{Crop, Key, KeyProp, KeyTrack, Props, SourceTc, db_to_pct, pct_to_db};
use crate::{Error, Result};

fn rate_xml(r: Rate) -> String {
    format!(
        "<rate><timebase>{}</timebase><ntsc>{}</ntsc></rate>",
        r.timebase(),
        if r.ntsc() { "TRUE" } else { "FALSE" }
    )
}

fn num(v: f64) -> String {
    let r = (v * 1_000_000.0).round() / 1_000_000.0;
    if r == 0.0 { "0".into() } else { format!("{r}") }
}

/// Frame geometry for one sequence.
#[derive(Clone, Copy)]
struct Geometry {
    w: f64,
    h: f64,
    ref_h: f64,
}

impl Geometry {
    fn new(w: u32, h: u32) -> Geometry {
        Geometry { w: w as f64, h: h as f64, ref_h: reference_height(w, h) }
    }

    /// Our scale (over the fill-height placement) → percent of the source's own size, and back.
    fn pct_of(self, s: f64, media: Option<(u32, u32)>) -> f64 {
        let fh = media.map(|m| m.1 as f64).unwrap_or(self.h);
        s * self.h / fh * 100.0
    }

    fn scale_of(self, pct: f64, media: Option<(u32, u32)>) -> f64 {
        let fh = media.map(|m| m.1 as f64).unwrap_or(self.h);
        pct / 100.0 * fh / self.h
    }

    /// Reference pixels from the centre → fraction of the frame width / height.
    fn horiz(self, x: f64) -> f64 {
        x / (self.ref_h * self.w / self.h)
    }

    fn vert(self, y: f64) -> f64 {
        y / self.ref_h
    }
}

fn keyframes(track: Option<&KeyTrack>, inp: i64, value: &dyn Fn(f64) -> String) -> String {
    track
        .map(|k| {
            k.keys
                .iter()
                .map(|p| {
                    format!("<keyframe><when>{}</when><value>{}</value></keyframe>", inp + p.frame, value(p.value))
                })
                .collect()
        })
        .unwrap_or_default()
}

fn effect(name: &str, id: &str, kind: &str, media: &str, params: &str) -> String {
    format!(
        "<filter><effect><name>{name}</name><effectid>{id}</effectid><effectcategory>{kind}</effectcategory><effecttype>{kind}</effecttype><mediatype>{media}</mediatype>{params}</effect></filter>"
    )
}

fn param(id: &str, name: &str, min: &str, max: &str, value: &str, keys: &str) -> String {
    format!(
        "<parameter><parameterid>{id}</parameterid><name>{name}</name><valuemin>{min}</valuemin><valuemax>{max}</valuemax><value>{value}</value>{keys}</parameter>"
    )
}

/// Basic Motion, Crop and Opacity filters for a video clip.
fn picture_filters(c: &Clip, g: Geometry) -> String {
    let p = &c.props;
    let xf = p.transform;
    let inp = c.source_in;
    let mut s = String::new();
    let moved = [KeyProp::X, KeyProp::Y, KeyProp::Scale, KeyProp::Rotation].into_iter().any(|k| p.keys(k).is_some());
    // Footage of another height than the frame needs its scale even when we did not move it.
    if !xf.is_identity() || moved || (g.pct_of(1.0, p.media_size) - 100.0).abs() > 1e-6 {
        let scale = param(
            "scale",
            "Scale",
            "0",
            "1000",
            &num(g.pct_of(xf.scale, p.media_size)),
            &keyframes(p.keys(KeyProp::Scale), inp, &|v| num(g.pct_of(v, p.media_size))),
        );
        let rotation = param(
            "rotation",
            "Rotation",
            "-8640",
            "8640",
            &num(xf.rotation),
            &keyframes(p.keys(KeyProp::Rotation), inp, &|v| num(v)),
        );
        // Centre keyframes: every frame either axis has a key, both values interpolated.
        let mut frames: Vec<i64> = [KeyProp::X, KeyProp::Y]
            .into_iter()
            .filter_map(|k| p.keys(k))
            .flat_map(|k| k.keys.iter().map(|k| k.frame))
            .collect();
        frames.sort_unstable();
        frames.dedup();
        let at = |k: KeyProp, f: i64, d: f64| p.keys(k).and_then(|k| k.value_at(f)).unwrap_or(d);
        let point = |x: f64, y: f64| format!("<horiz>{}</horiz><vert>{}</vert>", num(g.horiz(x)), num(g.vert(y)));
        let centre_keys: String = frames
            .iter()
            .map(|f| {
                format!(
                    "<keyframe><when>{}</when><value>{}</value></keyframe>",
                    inp + f,
                    point(at(KeyProp::X, *f, xf.x), at(KeyProp::Y, *f, xf.y))
                )
            })
            .collect();
        let centre = format!(
            "<parameter><parameterid>center</parameterid><name>Center</name><value>{}</value>{centre_keys}</parameter>",
            point(xf.x, xf.y)
        );
        s.push_str(&effect("Basic Motion", "basic", "motion", "video", &format!("{scale}{rotation}{centre}")));
    }
    if !p.crop.is_empty() {
        let cr = p.crop;
        let params: String = [
            ("left", "Left", cr.left),
            ("right", "Right", cr.right),
            ("top", "Top", cr.top),
            ("bottom", "Bottom", cr.bottom),
        ]
        .iter()
        .map(|(id, name, v)| param(id, name, "0", "100", &num(*v), ""))
        .collect();
        s.push_str(&effect("Crop", "crop", "motion", "video", &params));
    }
    if (p.opacity - 1.0).abs() > 1e-6 || p.keys(KeyProp::Opacity).is_some() {
        let o = param(
            "opacity",
            "opacity",
            "0",
            "100",
            &num(p.opacity * 100.0),
            &keyframes(p.keys(KeyProp::Opacity), inp, &|v| num(v * 100.0)),
        );
        s.push_str(&effect("Opacity", "opacity", "motion", "video", &o));
    }
    s
}

/// The Audio Levels filter for a clip's sound.
fn sound_filters(c: &Clip) -> String {
    let p = &c.props;
    if p.volume_db.abs() < 1e-6 && p.keys(KeyProp::Volume).is_none() {
        return String::new();
    }
    let gain = |pct: f64| num(pct / 100.0);
    let level = param(
        "level",
        "Level",
        "0.00003",
        "3.98109",
        &gain(db_to_pct(p.volume_db)),
        &keyframes(p.keys(KeyProp::Volume), c.source_in, &gain),
    );
    effect("Audio Levels", "audiolevels", "audiolevels", "audio", &level)
}

fn timecode_xml(tc: SourceTc) -> String {
    format!(
        "<timecode>{}<string>{}</string><frame>{}</frame><displayformat>{}</displayformat></timecode>",
        rate_xml(tc.rate),
        tc.label(),
        tc.frames,
        if tc.drop_frame { "DF" } else { "NDF" }
    )
}

fn clipitem(c: &Clip, idx: usize, files: &mut BTreeMap<String, String>, r: Rate, g: Geometry, audio: bool) -> String {
    let mut s = format!(
        "<clipitem id=\"clipitem-{idx}\"><name>{}</name><enabled>{}</enabled><duration>{}</duration>{}<start>{}</start><end>{}</end><in>{}</in><out>{}</out>",
        esc(&c.name),
        if c.enabled { "TRUE" } else { "FALSE" },
        c.media_duration.unwrap_or(c.source_out()),
        rate_xml(r),
        c.start,
        c.end,
        c.source_in,
        c.source_out()
    );
    if let Some(p) = &c.path {
        let key = p.display().to_string();
        match files.get(&key) {
            Some(id) => s.push_str(&format!("<file id=\"{id}\"/>")),
            None => {
                let id = format!("file-{}", files.len() + 1);
                let (w, h) = c.props.media_size.unwrap_or((1920, 1080));
                s.push_str(&format!(
                    "<file id=\"{id}\"><name>{}</name><pathurl>{}</pathurl>{}<duration>{}</duration>{}<media>{}{}</media></file>",
                    esc(&p.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default()),
                    esc(&file_url(p)),
                    rate_xml(r),
                    c.media_duration.unwrap_or(c.source_out()),
                    c.source_tc.map(timecode_xml).unwrap_or_default(),
                    if c.has_video || c.media_video { format!("<video><samplecharacteristics><width>{w}</width><height>{h}</height></samplecharacteristics></video>") } else { String::new() },
                    if c.has_audio || c.media_audio || audio { "<audio><channelcount>2</channelcount></audio>" } else { "" }
                ));
                files.insert(key, id);
            }
        }
    }
    if (c.speed - 1.0).abs() > 1e-6 {
        s.push_str(&format!(
            "<filter><effect><name>Time Remap</name><effectid>timeremap</effectid><parameter><parameterid>speed</parameterid><value>{}</value></parameter></effect></filter>",
            c.speed * 100.0
        ));
    }
    if audio {
        s.push_str(&sound_filters(c));
        s.push_str("<sourcetrack><mediatype>audio</mediatype><trackindex>1</trackindex></sourcetrack>");
    } else {
        s.push_str(&picture_filters(c, g));
    }
    s.push_str("</clipitem>");
    s
}

/// A fade from or to silence at a clip edge.
fn fade(at: i64, len: i64, alignment: &str, r: Rate) -> String {
    let (start, end) = if alignment == "start-black" { (at, at + len) } else { (at - len, at) };
    format!(
        "<transitionitem>{}<start>{start}</start><end>{end}</end><alignment>{alignment}</alignment><effect><name>Cross Fade (0dB)</name><effectid>KGAudioTransCrossFade0dB</effectid><effectcategory>audiotransition</effectcategory><effecttype>transition</effecttype><mediatype>audio</mediatype></effect></transitionitem>",
        rate_xml(r)
    )
}

fn title_item(c: &Clip, idx: usize, r: Rate, g: Geometry) -> String {
    format!(
        "<generatoritem id=\"generator-{idx}\"><name>{}</name><enabled>{}</enabled><duration>{}</duration>{}<start>{}</start><end>{}</end><in>0</in><out>{}</out><effect><name>Text</name><effectid>Text</effectid><effectcategory>Text</effectcategory><effecttype>generator</effecttype><mediatype>video</mediatype><parameter><parameterid>str</parameterid><name>Text</name><value>{}</value></parameter></effect>{}</generatoritem>",
        esc(&c.name),
        if c.enabled { "TRUE" } else { "FALSE" },
        c.duration(),
        rate_xml(r),
        c.start,
        c.end,
        c.duration(),
        esc(c.text.as_deref().unwrap_or("")),
        picture_filters(c, g)
    )
}

pub fn write(tl: &Timeline) -> String {
    let r = tl.rate;
    let g = Geometry::new(tl.width, tl.height);
    let mut files = BTreeMap::new();
    let mut idx = 0;
    let mut video = String::new();
    for tr in &tl.video {
        video.push_str("<track>");
        for c in &tr.clips {
            idx += 1;
            if c.kind == ClipKind::Title {
                video.push_str(&title_item(c, idx, r, g));
            } else if c.path.is_some() {
                video.push_str(&clipitem(c, idx, &mut files, r, g, false));
            }
        }
        video.push_str("</track>");
    }
    let mut audio = String::new();
    // Audio of V1 clips goes to A1 (linked by position), then the audio tracks.
    let v1_audio: Vec<Clip> = tl
        .video
        .first()
        .map(|t| t.clips.iter().filter(|c| c.has_audio && c.path.is_some()).cloned().collect())
        .unwrap_or_default();
    let mut audio_tracks: Vec<&[Clip]> = Vec::new();
    if !v1_audio.is_empty() {
        audio_tracks.push(&v1_audio);
    }
    audio_tracks.extend(tl.audio.iter().map(|t| t.clips.as_slice()));
    for clips in audio_tracks {
        audio.push_str("<track>");
        for c in clips {
            idx += 1;
            if c.props.fade_in > 0 {
                audio.push_str(&fade(c.start, c.props.fade_in, "start-black", r));
            }
            audio.push_str(&clipitem(c, idx, &mut files, r, g, true));
            if c.props.fade_out > 0 {
                audio.push_str(&fade(c.end, c.props.fade_out, "end-black", r));
            }
        }
        audio.push_str("</track>");
    }
    format!(
        "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n<!DOCTYPE xmeml>\n<xmeml version=\"5\"><sequence id=\"sequence-1\"><name>{}</name><duration>{}</duration>{}<timecode>{}<string>00:00:00:00</string><frame>0</frame><displayformat>NDF</displayformat></timecode><media><video><format><samplecharacteristics>{}<width>{}</width><height>{}</height><pixelaspectratio>square</pixelaspectratio></samplecharacteristics></format>{video}</video><audio>{audio}</audio></media></sequence></xmeml>\n",
        esc(&tl.name),
        tl.duration(),
        rate_xml(r),
        rate_xml(r),
        rate_xml(r),
        tl.width,
        tl.height
    )
}

fn child_text<'a>(n: roxmltree::Node<'a, 'a>, name: &str) -> Option<&'a str> {
    n.children().find(|c| c.has_tag_name(name)).and_then(|c| c.text())
}

fn rate_of(n: Option<roxmltree::Node>) -> Option<Rate> {
    let n = n?;
    let tb: f64 = child_text(n, "timebase")?.trim().parse().ok()?;
    let ntsc = child_text(n, "ntsc").is_some_and(|t| t.trim().eq_ignore_ascii_case("true"));
    Some(if ntsc { Rate::from_fps(tb * 1000.0 / 1001.0) } else { Rate::from_fps(tb) })
}

/// What a `file` element says about its media.
#[derive(Debug, Clone, Default)]
struct FileInfo {
    path: Option<std::path::PathBuf>,
    duration: Option<i64>,
    video: bool,
    audio: bool,
    size: Option<(u32, u32)>,
    tc: Option<SourceTc>,
}

/// A filter's parameter by id.
fn filter_param<'a>(ci: roxmltree::Node<'a, 'a>, effect_id: &str, param: &str) -> Option<roxmltree::Node<'a, 'a>> {
    ci.children()
        .filter(|f| f.has_tag_name("filter"))
        .filter_map(|f| f.children().find(|e| e.has_tag_name("effect")))
        .find(|e| child_text(*e, "effectid") == Some(effect_id))?
        .children()
        .find(|p| p.has_tag_name("parameter") && child_text(*p, "parameterid") == Some(param))
}

fn value_f(p: roxmltree::Node) -> Option<f64> {
    child_text(p, "value")?.trim().parse().ok()
}

fn point(v: roxmltree::Node) -> Option<(f64, f64)> {
    Some((child_text(v, "horiz")?.trim().parse().ok()?, child_text(v, "vert")?.trim().parse().ok()?))
}

/// Keyframes of a parameter: (frames from the clip start, value).
fn keys_of(p: roxmltree::Node, inp: i64, f: &dyn Fn(roxmltree::Node) -> Option<f64>) -> Vec<Key> {
    p.children()
        .filter(|k| k.has_tag_name("keyframe"))
        .filter_map(|k| {
            let when: i64 = child_text(k, "when")?.trim().parse().ok()?;
            let v = k.children().find(|c| c.has_tag_name("value"))?;
            Some(Key { frame: when - inp, value: f(v)? })
        })
        .collect()
}

fn push(p: &mut Props, property: KeyProp, keys: Vec<Key>) {
    if !keys.is_empty() {
        p.keyframes.push(KeyTrack { property, easing: "linear".into(), keys });
    }
}

fn picture_props(ci: roxmltree::Node, inp: i64, g: Geometry, media: Option<(u32, u32)>) -> Props {
    let mut p = Props { media_size: media, ..Props::default() };
    let text_f = |v: roxmltree::Node| v.text()?.trim().parse::<f64>().ok();
    if let Some(s) = filter_param(ci, "basic", "scale") {
        if let Some(v) = value_f(s) {
            p.transform.scale = g.scale_of(v, media);
        }
        push(&mut p, KeyProp::Scale, keys_of(s, inp, &|v| text_f(v).map(|x| g.scale_of(x, media))));
    }
    if let Some(r) = filter_param(ci, "basic", "rotation") {
        if let Some(v) = value_f(r) {
            p.transform.rotation = v;
        }
        push(&mut p, KeyProp::Rotation, keys_of(r, inp, &text_f));
    }
    if let Some(c) = filter_param(ci, "basic", "center") {
        if let Some((h, v)) = c.children().find(|v| v.has_tag_name("value")).and_then(point) {
            p.transform.x = h * g.ref_h * g.w / g.h;
            p.transform.y = v * g.ref_h;
        }
        push(&mut p, KeyProp::X, keys_of(c, inp, &|v| point(v).map(|(h, _)| h * g.ref_h * g.w / g.h)));
        push(&mut p, KeyProp::Y, keys_of(c, inp, &|v| point(v).map(|(_, y)| y * g.ref_h)));
    }
    let crop = |side: &str| filter_param(ci, "crop", side).and_then(value_f).unwrap_or(0.0);
    p.crop = Crop { left: crop("left"), top: crop("top"), right: crop("right"), bottom: crop("bottom") };
    if let Some(o) = filter_param(ci, "opacity", "opacity") {
        if let Some(v) = value_f(o) {
            p.opacity = v / 100.0;
        }
        push(&mut p, KeyProp::Opacity, keys_of(o, inp, &|v| text_f(v).map(|x| x / 100.0)));
    }
    p.keyframes.sort_by_key(|k| k.property);
    p
}

/// Level, level keyframes and fades of a clip's sound, merged into `p`.
fn sound_props(p: &mut Props, ci: roxmltree::Node, inp: i64) {
    let text_f = |v: roxmltree::Node| v.text()?.trim().parse::<f64>().ok();
    if let Some(l) = filter_param(ci, "audiolevels", "level") {
        if let Some(v) = value_f(l) {
            p.volume_db = pct_to_db(v * 100.0);
        }
        push(p, KeyProp::Volume, keys_of(l, inp, &|v| text_f(v).map(|x| x * 100.0)));
        p.keyframes.sort_by_key(|k| k.property);
    }
}

pub fn read(text: &str) -> Result<Timeline> {
    let doc = roxmltree::Document::parse_with_options(text, crate::model::xml_options())
        .map_err(|e| Error::Parse(format!("not valid XML: {e}")))?;
    let root = doc.root_element();
    if root.tag_name().name() != "xmeml" {
        return Err(Error::Parse("the file is not Final Cut Pro 7 / Premiere XML".into()));
    }
    let seq =
        root.descendants().find(|n| n.has_tag_name("sequence")).ok_or_else(|| Error::Parse("no sequence".into()))?;
    let rate = rate_of(seq.children().find(|n| n.has_tag_name("rate"))).unwrap_or(Rate::FPS30);
    let sc = seq
        .children()
        .find(|n| n.has_tag_name("media"))
        .and_then(|m| m.children().find(|n| n.has_tag_name("video")))
        .and_then(|v| v.children().find(|n| n.has_tag_name("format")))
        .and_then(|f| f.children().find(|n| n.has_tag_name("samplecharacteristics")));
    let dim = |k: &str| sc.and_then(|s| child_text(s, k)).and_then(|v| v.trim().parse::<u32>().ok());
    let (width, height) = (dim("width").unwrap_or(1920), dim("height").unwrap_or(1080));
    let g = Geometry::new(width, height);
    // File definitions by id (first full definition wins).
    let mut files: BTreeMap<String, FileInfo> = BTreeMap::new();
    for f in seq.descendants().filter(|n| n.has_tag_name("file")) {
        if let Some(id) = f.attribute("id")
            && child_text(f, "pathurl").is_some()
        {
            let media = f.children().find(|c| c.has_tag_name("media"));
            let video = media.and_then(|m| m.children().find(|c| c.has_tag_name("video")));
            let vsc = video.and_then(|v| v.children().find(|c| c.has_tag_name("samplecharacteristics")));
            let vdim = |k: &str| vsc.and_then(|s| child_text(s, k)).and_then(|v| v.trim().parse::<u32>().ok());
            let tc = f.children().find(|c| c.has_tag_name("timecode")).and_then(|t| {
                let frames: i64 = child_text(t, "frame")?.trim().parse().ok()?;
                let tc_rate = rate_of(t.children().find(|c| c.has_tag_name("rate"))).unwrap_or(rate);
                (frames > 0).then(|| SourceTc {
                    frames,
                    rate: tc_rate,
                    drop_frame: child_text(t, "displayformat").is_some_and(|d| d.trim() == "DF"),
                })
            });
            files.entry(id.to_string()).or_insert(FileInfo {
                path: child_text(f, "pathurl").map(url_path),
                duration: child_text(f, "duration").and_then(|d| d.parse().ok()),
                video: video.is_some(),
                audio: media.is_some_and(|m| m.children().any(|c| c.has_tag_name("audio"))),
                size: vdim("width").zip(vdim("height")),
                tc,
            });
        }
    }
    let num = |n: roxmltree::Node, k: &str| child_text(n, k).and_then(|v| v.trim().parse::<i64>().ok());
    let tracks = |kind: &str| -> Vec<Track> {
        // The sequence's own media/video|audio (not the media blocks inside file definitions).
        let Some(m) = seq
            .children()
            .find(|n| n.has_tag_name("media"))
            .and_then(|media| media.children().find(|n| n.has_tag_name(kind)))
        else {
            return vec![];
        };
        m.children()
            .filter(|n| n.has_tag_name("track"))
            .enumerate()
            .map(|(i, tr)| {
                // Fades from or to silence, by the clip edge they sit on.
                let mut fades_in: BTreeMap<i64, i64> = BTreeMap::new();
                let mut fades_out: BTreeMap<i64, i64> = BTreeMap::new();
                for t in tr.children().filter(|n| n.has_tag_name("transitionitem")) {
                    let (Some(s), Some(e)) = (num(t, "start"), num(t, "end")) else { continue };
                    match child_text(t, "alignment").map(str::trim) {
                        Some("start-black") => {
                            fades_in.insert(s, e - s);
                        }
                        Some("end-black") => {
                            fades_out.insert(e, e - s);
                        }
                        _ => {}
                    }
                }
                let clips = tr
                    .children()
                    .filter(|n| n.has_tag_name("clipitem") || n.has_tag_name("generatoritem"))
                    .filter_map(|ci| {
                        let (start, end, inp, out) =
                            (num(ci, "start")?, num(ci, "end")?, num(ci, "in").unwrap_or(0), num(ci, "out"));
                        if start < 0 || end <= start {
                            return None;
                        }
                        let enabled =
                            !child_text(ci, "enabled").is_some_and(|e| e.trim().eq_ignore_ascii_case("false"));
                        if ci.has_tag_name("generatoritem") {
                            let text = ci
                                .descendants()
                                .find(|p| p.has_tag_name("parameter") && child_text(*p, "parameterid") == Some("str"))
                                .and_then(|p| child_text(p, "value"))
                                .unwrap_or("")
                                .to_string();
                            return Some(Clip {
                                name: child_text(ci, "name").unwrap_or("Title").into(),
                                kind: ClipKind::Title,
                                start,
                                end,
                                has_video: true,
                                text: Some(text),
                                props: picture_props(ci, 0, g, None),
                                enabled,
                                ..Default::default()
                            });
                        }
                        let fid = ci.children().find(|c| c.has_tag_name("file")).and_then(|f| f.attribute("id"))?;
                        let info = files.get(fid).cloned().unwrap_or(FileInfo {
                            video: true,
                            audio: true,
                            ..Default::default()
                        });
                        let speed =
                            out.map(|o| (o - inp) as f64 / (end - start) as f64).filter(|s| *s > 0.0).unwrap_or(1.0);
                        let is_audio = kind == "audio";
                        let mut props = if is_audio {
                            Props { media_size: info.size, ..Props::default() }
                        } else {
                            picture_props(ci, inp, g, info.size)
                        };
                        if is_audio {
                            sound_props(&mut props, ci, inp);
                            props.fade_in = fades_in.get(&start).copied().unwrap_or(0);
                            props.fade_out = fades_out.get(&end).copied().unwrap_or(0);
                        }
                        Some(Clip {
                            name: child_text(ci, "name").unwrap_or("").into(),
                            kind: if is_audio { ClipKind::Audio } else { ClipKind::Video },
                            path: info.path,
                            start,
                            end,
                            source_in: inp,
                            speed: (speed * 1000.0).round() / 1000.0,
                            media_duration: info.duration,
                            has_audio: info.audio,
                            has_video: info.video && !is_audio,
                            media_video: info.video,
                            media_audio: info.audio,
                            props,
                            enabled,
                            source_tc: info.tc,
                            ..Default::default()
                        })
                    })
                    .collect();
                Track { name: format!("{}{}", if kind == "audio" { "A" } else { "V" }, i + 1), clips, ove: None }
            })
            .filter(|t: &Track| !t.clips.is_empty())
            .collect()
    };
    let mut video = tracks("video");
    let mut audio = tracks("audio");
    // An A1 that only mirrors V1's linked audio is dropped: the video clips carry their sound, and its level and
    // fades move onto them. A V1 clip without a mirror on A1 uses only its picture.
    if let (Some(v1), Some(a1)) = (video.first_mut(), audio.first())
        && !a1.clips.is_empty()
        && a1.clips.iter().all(|a| v1.clips.iter().any(|v| v.start == a.start && v.path == a.path))
    {
        for v in v1.clips.iter_mut() {
            match a1.clips.iter().find(|a| a.start == v.start && a.path == v.path) {
                Some(a) => {
                    v.props.volume_db = a.props.volume_db;
                    v.props.fade_in = a.props.fade_in;
                    v.props.fade_out = a.props.fade_out;
                    v.props
                        .keyframes
                        .extend(a.props.keyframes.iter().filter(|k| k.property == KeyProp::Volume).cloned());
                    v.props.keyframes.sort_by_key(|k| k.property);
                }
                None => v.has_audio = false,
            }
        }
        audio.remove(0);
    }
    Ok(Timeline {
        name: child_text(seq, "name").unwrap_or("Imported XML").to_string(),
        rate,
        width,
        height,
        video,
        audio,
        notes: vec![],
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn levels_are_linear_gain() {
        assert_eq!(num(db_to_pct(-6.020_599_913) / 100.0), "0.5");
    }
}
