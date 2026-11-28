//! OpenTimelineIO JSON (`.otio`): Timeline.1 → Stack.1 → Track.1 (Video tracks bottom-first, then Audio) → Clip.2 /
//! Gap.1 with ExternalReference.1 media.
//!
//! Lossless (design D4): every clip carries its whole document item and media record, and every track its document
//! track, under `metadata.ove` with a format version. Import prefers that data when its version is supported and falls
//! back to the OTIO fields otherwise, noting what was not restored. Items other editors have no equivalent for
//! (captions, motion graphics, placeholders) are written as clips without media.

use serde_json::{Map, Value, json};

use crate::model::{Clip, ClipKind, Rate, Timeline, Track, file_url, url_path};
use crate::props::{Props, SourceTc};
use crate::{Error, Result};

/// Version of the `metadata.ove` data this build writes and reads.
pub const OVE_VERSION: u64 = 1;

/// What a file whose `metadata.ove` was removed cannot restore.
pub const NOT_RESTORED: &str = "position, scale, rotation, crop, opacity, volume, fades, keyframes, effects, colour grades, \
     captions, motion graphics, title text and styling";

fn rt(v: i64, rate: Rate) -> Value {
    json!({"OTIO_SCHEMA": "RationalTime.1", "rate": rate.fps(), "value": v as f64})
}

fn range(start: i64, dur: i64, rate: Rate) -> Value {
    json!({"OTIO_SCHEMA": "TimeRange.1", "start_time": rt(start, rate), "duration": rt(dur, rate)})
}

fn clip_json(c: &Clip, rate: Rate) -> Value {
    // Source times include the media's start timecode, as OTIO's media coordinates do.
    let tc = c.source_tc.map(|tc| tc.frames_at(rate)).unwrap_or(0);
    let media = match &c.path {
        Some(p) => {
            let available = match (c.media_duration, c.source_tc) {
                (Some(d), Some(stc)) => json!({"OTIO_SCHEMA": "TimeRange.1",
                    "start_time": {"OTIO_SCHEMA": "RationalTime.1", "rate": stc.rate.fps(), "value": stc.frames as f64},
                    "duration": rt(d, rate)}),
                (Some(d), None) => range(0, d, rate),
                _ => Value::Null,
            };
            json!({"OTIO_SCHEMA": "ExternalReference.1", "target_url": file_url(p), "available_range": available})
        }
        None => json!({"OTIO_SCHEMA": "MissingReference.1"}),
    };
    let mut ove = Map::new();
    ove.insert("version".into(), OVE_VERSION.into());
    if let Some(Value::Object(o)) = &c.ove {
        ove.extend(o.iter().map(|(k, v)| (k.clone(), v.clone())));
    }
    if let Some(text) = &c.text {
        ove.insert("title".into(), text.clone().into());
    }
    let mut clip = json!({
        "OTIO_SCHEMA": "Clip.2",
        "name": c.name,
        "source_range": range(tc + c.source_in, c.duration(), rate),
        "media_references": {"DEFAULT_MEDIA": media},
        "active_media_reference_key": "DEFAULT_MEDIA",
        "enabled": c.enabled,
        "metadata": {"ove": Value::Object(ove)},
    });
    if (c.speed - 1.0).abs() > 1e-6 {
        clip["effects"] = json!([{"OTIO_SCHEMA": "LinearTimeWarp.1", "name": "", "effect_name": "LinearTimeWarp", "time_scalar": c.speed}]);
    }
    clip
}

fn track_json(t: &Track, kind: &str, rate: Rate) -> Value {
    let mut children = Vec::new();
    let mut cursor = 0;
    for c in &t.clips {
        if c.start > cursor {
            children
                .push(json!({"OTIO_SCHEMA": "Gap.1", "name": "", "source_range": range(0, c.start - cursor, rate)}));
        }
        children.push(clip_json(c, rate));
        cursor = cursor.max(c.end);
    }
    let mut tr = json!({"OTIO_SCHEMA": "Track.1", "name": t.name, "kind": kind, "children": children});
    if let Some(Value::Object(o)) = &t.ove {
        let mut ove = Map::new();
        ove.insert("version".into(), OVE_VERSION.into());
        ove.extend(o.iter().map(|(k, v)| (k.clone(), v.clone())));
        tr["metadata"] = json!({"ove": Value::Object(ove)});
    }
    tr
}

pub fn write(t: &Timeline) -> String {
    let mut tracks: Vec<Value> = t.video.iter().map(|tr| track_json(tr, "Video", t.rate)).collect();
    tracks.extend(t.audio.iter().map(|tr| track_json(tr, "Audio", t.rate)));
    let v = json!({
        "OTIO_SCHEMA": "Timeline.1",
        "name": t.name,
        "global_start_time": rt(0, t.rate),
        "metadata": {"ove": {"version": OVE_VERSION, "width": t.width, "height": t.height}},
        "tracks": {"OTIO_SCHEMA": "Stack.1", "name": "tracks", "children": tracks},
    });
    // `{:#}` is serde_json's 2-space pretty printer, the same text as `to_string_pretty`.
    format!("{v:#}\n")
}

fn time_of(v: &Value) -> Option<(f64, f64)> {
    Some((v.get("value")?.as_f64()?, v.get("rate")?.as_f64()?))
}

fn frames(v: &Value, rate: Rate) -> i64 {
    match time_of(v) {
        Some((value, r)) if r > 0.0 => (value / r * rate.fps()).round() as i64,
        _ => 0,
    }
}

/// Speed of a LinearTimeWarp, or of an FCP7 "Time Remap" effect kept as metadata by the FCP XML adapter.
fn effect_speed(e: &Value) -> Option<f64> {
    if let Some(s) = e.get("time_scalar").and_then(Value::as_f64) {
        return Some(s);
    }
    let fx = e.pointer("/metadata/fcp_xml")?;
    if fx.get("effectid").and_then(Value::as_str) != Some("timeremap") {
        return None;
    }
    let params: Vec<&Value> = match fx.get("parameter")? {
        Value::Array(a) => a.iter().collect(),
        p => vec![p],
    };
    let speed = params.iter().find(|p| p.get("parameterid").and_then(Value::as_str) == Some("speed"))?;
    let v = speed.get("value")?;
    let pct = v.as_f64().or_else(|| v.as_str()?.trim().parse().ok())?;
    (pct > 0.0).then_some(pct / 100.0)
}

/// The `metadata.ove` object when its version is one this build reads. `newer` counts objects from a later version.
fn ove_of<'a>(v: &'a Value, newer: &mut usize) -> Option<&'a Map<String, Value>> {
    let o = v.pointer("/metadata/ove")?.as_object()?;
    match o.get("version").and_then(Value::as_u64) {
        Some(n) if n > OVE_VERSION => {
            *newer += 1;
            None
        }
        _ => Some(o),
    }
}

pub fn read(text: &str, rate_hint: Option<Rate>) -> Result<Timeline> {
    let v: Value = serde_json::from_str(text).map_err(|e| Error::Parse(format!("not OTIO JSON: {e}")))?;
    if !v.get("OTIO_SCHEMA").and_then(Value::as_str).is_some_and(|s| s.starts_with("Timeline")) {
        return Err(Error::Parse("the file is not an OpenTimelineIO timeline".into()));
    }
    let stack = v
        .pointer("/tracks/children")
        .and_then(Value::as_array)
        .ok_or_else(|| Error::Parse("timeline has no tracks".into()))?;
    // Rate: hint, else the first clip's source rate.
    let rate = rate_hint.unwrap_or_else(|| {
        stack
            .iter()
            .flat_map(|t| t.get("children").and_then(Value::as_array).into_iter().flatten())
            .find_map(|c| c.pointer("/source_range/duration/rate").and_then(Value::as_f64))
            .map(Rate::from_fps)
            .unwrap_or(Rate::FPS30)
    });
    let mut out = Timeline {
        name: v.get("name").and_then(Value::as_str).unwrap_or("Imported OTIO").to_string(),
        rate,
        width: v.pointer("/metadata/ove/width").and_then(Value::as_u64).unwrap_or(1920) as u32,
        height: v.pointer("/metadata/ove/height").and_then(Value::as_u64).unwrap_or(1080) as u32,
        video: vec![],
        audio: vec![],
        notes: vec![],
    };
    let (mut without, mut newer) = (0usize, 0usize);
    for tr in stack {
        let kind = tr.get("kind").and_then(Value::as_str).unwrap_or("Video");
        let track_ove = ove_of(tr, &mut newer).and_then(|o| o.get("track")).map(|t| json!({"track": t.clone()}));
        let mut track = Track {
            name: tr.get("name").and_then(Value::as_str).unwrap_or("").to_string(),
            clips: vec![],
            ove: track_ove,
        };
        let mut cursor = 0;
        for c in tr.get("children").and_then(Value::as_array).into_iter().flatten() {
            let schema = c.get("OTIO_SCHEMA").and_then(Value::as_str).unwrap_or("");
            let dur = c.pointer("/source_range/duration").map(|d| frames(d, rate)).unwrap_or(0);
            if schema.starts_with("Gap") {
                cursor += dur;
                continue;
            }
            if schema.starts_with("Transition") {
                continue;
            }
            if !schema.starts_with("Clip") {
                cursor += dur;
                continue;
            }
            let key = c.get("active_media_reference_key").and_then(Value::as_str).unwrap_or("DEFAULT_MEDIA");
            let media = c.pointer(&format!("/media_references/{key}")).or_else(|| c.get("media_reference"));
            let path = media.and_then(|m| m.get("target_url")).and_then(Value::as_str).map(url_path);
            let speed =
                c.get("effects").and_then(Value::as_array).and_then(|e| e.iter().find_map(effect_speed)).unwrap_or(1.0);
            let newer_before = newer;
            let ove = ove_of(c, &mut newer);
            let item = ove.and_then(|o| o.get("item")).and_then(Value::as_object);
            let media_data = ove.and_then(|o| o.get("media")).and_then(Value::as_object);
            if item.is_none() && newer == newer_before {
                without += 1;
            }
            let text = item
                .and_then(|i| i.get("textContent"))
                .or_else(|| ove.and_then(|o| o.get("title")))
                .and_then(Value::as_str)
                .map(str::to_string);
            let is_audio = kind == "Audio";
            let item_kind = item.and_then(|i| i.get("type")).and_then(Value::as_str);
            let clip_kind = match item_kind {
                Some("video") => ClipKind::Video,
                Some("image") => ClipKind::Image,
                Some("audio") => ClipKind::Audio,
                Some("text") => ClipKind::Title,
                Some(_) => ClipKind::Other,
                None if text.is_some() => ClipKind::Title,
                None if is_audio => ClipKind::Audio,
                None => ClipKind::Video,
            };
            // Media start: the available range's start (a timecode) is subtracted from the source in-point.
            let media_start =
                media.and_then(|m| m.pointer("/available_range/start_time")).map(|s| frames(s, rate)).unwrap_or(0);
            let source_tc =
                media_data.and_then(|d| d.get("sourceTimecode")).and_then(SourceTc::from_json).or_else(|| {
                    let (value, r) = time_of(media?.pointer("/available_range/start_time")?)?;
                    (value > 0.0 && r > 0.0).then(|| SourceTc {
                        frames: value.round() as i64,
                        rate: Rate::from_fps(r),
                        drop_frame: false,
                    })
                });
            let props = item.map(|i| Props::from_item(i, media_data, rate)).unwrap_or_default();
            let enabled = match item {
                Some(i) => !i.get("hidden").and_then(Value::as_bool).unwrap_or(false),
                None => c.get("enabled").and_then(Value::as_bool).unwrap_or(true),
            };
            track.clips.push(Clip {
                name: c.get("name").and_then(Value::as_str).unwrap_or("").to_string(),
                kind: clip_kind,
                path,
                start: cursor,
                end: cursor + dur,
                source_in: c.pointer("/source_range/start_time").map(|s| frames(s, rate)).unwrap_or(0) - media_start,
                speed,
                media_duration: media.and_then(|m| m.pointer("/available_range/duration")).map(|d| frames(d, rate)),
                has_audio: is_audio,
                has_video: !is_audio,
                text,
                props,
                enabled,
                source_tc,
                ove: item.map(|i| {
                    let mut o = json!({"item": Value::Object(i.clone())});
                    if let Some(d) = media_data {
                        o["media"] = Value::Object(d.clone());
                    }
                    o
                }),
                ..Default::default()
            });
            cursor += dur;
        }
        if kind == "Audio" { out.audio.push(track) } else { out.video.push(track) }
    }
    if newer > 0 {
        out.notes.push(format!(
            "{newer} clips or tracks carry OpenVideoEditor data from a newer version (above {OVE_VERSION}); their own OTIO fields were used"
        ));
    }
    if without > 0 {
        out.notes.push(format!("{without} clips have no OpenVideoEditor data; not restored: {NOT_RESTORED}"));
    }
    Ok(out)
}
