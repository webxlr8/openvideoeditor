//! Extended clip properties (design D1): transform, crop, opacity, volume, fades, keyframes and source timecode, in
//! our document units. Every writer converts from these units to its format's encoding, and every reader converts
//! back, so the conversions live next to the format and this module stays format-neutral.
//!
//! Document units:
//! - position: pixels from the frame centre in the project's reference frame (1920×1080 for 16:9), y down;
//! - scale: factor over the default placement, which fills the frame height;
//! - rotation: degrees, clockwise;
//! - crop: percent of the source width or height removed from each side;
//! - opacity: 0 to 1;
//! - volume: percent of the source level (100 = unchanged, linear amplitude); `volume_db` is the same level in dB.

use serde_json::{Map, Value, json};

use crate::model::Rate;

/// The lowest level written for silence, in dB (formats that take dB cannot hold minus infinity).
pub const SILENCE_DB: f64 = -96.0;

/// Volume percent (linear amplitude) → dB.
pub fn pct_to_db(pct: f64) -> f64 {
    if pct <= 0.0 { SILENCE_DB } else { (20.0 * (pct / 100.0).log10()).max(SILENCE_DB) }
}

/// dB → volume percent (linear amplitude).
pub fn db_to_pct(db: f64) -> f64 {
    if db <= SILENCE_DB { 0.0 } else { 100.0 * 10f64.powf(db / 20.0) }
}

/// Position, scale, rotation and horizontal flip.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Transform {
    pub x: f64,
    pub y: f64,
    pub scale: f64,
    pub rotation: f64,
    pub flip_x: bool,
}

impl Default for Transform {
    fn default() -> Self {
        Transform { x: 0.0, y: 0.0, scale: 1.0, rotation: 0.0, flip_x: false }
    }
}

impl Transform {
    pub fn is_identity(&self) -> bool {
        *self == Transform::default()
    }
}

/// Percent removed from each side.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct Crop {
    pub left: f64,
    pub top: f64,
    pub right: f64,
    pub bottom: f64,
}

impl Crop {
    pub fn is_empty(&self) -> bool {
        *self == Crop::default()
    }
}

/// An animatable property the formats carry.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum KeyProp {
    X,
    Y,
    Scale,
    Rotation,
    Opacity,
    Volume,
}

impl KeyProp {
    pub const ALL: [KeyProp; 6] =
        [KeyProp::X, KeyProp::Y, KeyProp::Scale, KeyProp::Rotation, KeyProp::Opacity, KeyProp::Volume];

    pub fn name(self) -> &'static str {
        match self {
            KeyProp::X => "x",
            KeyProp::Y => "y",
            KeyProp::Scale => "scale",
            KeyProp::Rotation => "rotation",
            KeyProp::Opacity => "opacity",
            KeyProp::Volume => "volume",
        }
    }

    pub fn parse(s: &str) -> Option<KeyProp> {
        KeyProp::ALL.into_iter().find(|p| p.name() == s)
    }
}

/// One keyframe: frames from the clip's start, value in document units.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Key {
    pub frame: i64,
    pub value: f64,
}

/// The keyframes of one property.
#[derive(Debug, Clone, PartialEq)]
pub struct KeyTrack {
    pub property: KeyProp,
    /// Our easing name (`linear`, `ease-in`, …).
    pub easing: String,
    pub keys: Vec<Key>,
}

impl KeyTrack {
    /// Value at a frame from the clip's start (holds before the first and after the last key; linear between).
    pub fn value_at(&self, frame: i64) -> Option<f64> {
        let first = self.keys.first()?;
        if frame <= first.frame {
            return Some(first.value);
        }
        for w in self.keys.windows(2) {
            let (a, b) = (w[0], w[1]);
            if frame <= b.frame {
                let span = (b.frame - a.frame).max(1) as f64;
                return Some(a.value + (b.value - a.value) * (frame - a.frame) as f64 / span);
            }
        }
        self.keys.last().map(|k| k.value)
    }
}

/// A start timecode of the source media, at its own rate.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SourceTc {
    /// Whole frames since midnight at `rate`.
    pub frames: i64,
    pub rate: Rate,
    pub drop_frame: bool,
}

impl SourceTc {
    /// From the media record's `sourceTimecode` (written by the media probe).
    pub fn from_json(v: &Value) -> Option<SourceTc> {
        let frames = v.get("frames")?.as_i64()?;
        let num = v.get("rateNum")?.as_u64()? as u32;
        let den = v.get("rateDen")?.as_u64()? as u32;
        if num == 0 || den == 0 || frames < 0 {
            return None;
        }
        Some(SourceTc {
            frames,
            rate: Rate { num, den },
            drop_frame: v.get("dropFrame").and_then(Value::as_bool).unwrap_or(false),
        })
    }

    pub fn to_json(self) -> Value {
        json!({"frames": self.frames, "rateNum": self.rate.num, "rateDen": self.rate.den, "dropFrame": self.drop_frame, "source": "container"})
    }

    /// Exact seconds as a rational (numerator, denominator).
    pub fn seconds_rational(self) -> (i64, i64) {
        (self.frames * self.rate.den as i64, self.rate.num as i64)
    }

    pub fn seconds(self) -> f64 {
        self.frames as f64 * self.rate.den as f64 / self.rate.num as f64
    }

    /// The timecode as frames at another rate (nearest).
    pub fn frames_at(self, rate: Rate) -> i64 {
        (self.seconds() * rate.fps()).round() as i64
    }

    /// `HH:MM:SS:FF` (`;` before the frames for drop-frame) label at the timecode's own rate.
    pub fn label(self) -> String {
        let nominal = self.rate.timebase().max(1) as i64;
        let mut f = self.frames;
        if self.drop_frame && nominal % 30 == 0 {
            // Frame count → drop-frame label: two (or four at 60) labels skipped each minute except every tenth.
            let drop = nominal / 15;
            let per_10min = nominal * 600 - drop * 9;
            let per_min = nominal * 60 - drop;
            let tens = f / per_10min;
            let rem = f % per_10min;
            f += drop * 9 * tens + if rem > drop { drop * ((rem - drop) / per_min) } else { 0 };
        }
        let sep = if self.drop_frame { ';' } else { ':' };
        format!(
            "{:02}:{:02}:{:02}{sep}{:02}",
            f / (nominal * 3600),
            (f / (nominal * 60)) % 60,
            (f / nominal) % 60,
            f % nominal
        )
    }
}

/// Extended properties of one clip.
#[derive(Debug, Clone, PartialEq)]
pub struct Props {
    pub transform: Transform,
    pub crop: Crop,
    pub opacity: f64,
    /// Clip level in dB (0 = unchanged).
    pub volume_db: f64,
    /// Audio fade-in and fade-out lengths, frames.
    pub fade_in: i64,
    pub fade_out: i64,
    pub keyframes: Vec<KeyTrack>,
    /// Pixel size of the source (for placement conversions), when known.
    pub media_size: Option<(u32, u32)>,
}

impl Default for Props {
    fn default() -> Self {
        Props {
            transform: Transform::default(),
            crop: Crop::default(),
            opacity: 1.0,
            volume_db: 0.0,
            fade_in: 0,
            fade_out: 0,
            keyframes: Vec::new(),
            media_size: None,
        }
    }
}

fn num(o: Option<&Map<String, Value>>, k: &str, d: f64) -> f64 {
    o.and_then(|o| o.get(k)).and_then(Value::as_f64).filter(|v| v.is_finite()).unwrap_or(d)
}

fn secs(v: Option<&Value>) -> f64 {
    v.and_then(ove_core::time::json_to_micros).map(|us| us as f64 / 1e6).unwrap_or(0.0)
}

impl Props {
    pub fn keys(&self, p: KeyProp) -> Option<&KeyTrack> {
        self.keyframes.iter().find(|k| k.property == p && !k.keys.is_empty())
    }

    /// Reads the properties from a document item's fields. `media` is the media record's `data`.
    pub fn from_item(fields: &Map<String, Value>, media: Option<&Map<String, Value>>, rate: Rate) -> Props {
        let t = fields.get("transform").and_then(Value::as_object);
        let c = fields.get("crop").and_then(Value::as_object);
        let fr = |s: f64| (s * rate.fps()).round() as i64;
        let mut keyframes: Vec<KeyTrack> = fields
            .get("keyframeTracks")
            .and_then(Value::as_array)
            .into_iter()
            .flatten()
            .filter_map(|tr| {
                let property = KeyProp::parse(tr.get("property")?.as_str()?)?;
                let keys = tr
                    .get("keyframes")?
                    .as_array()?
                    .iter()
                    .filter_map(|k| Some(Key { frame: fr(secs(k.get("time"))), value: k.get("value")?.as_f64()? }))
                    .collect::<Vec<_>>();
                (!keys.is_empty()).then(|| KeyTrack {
                    property,
                    easing: tr.get("easing").and_then(Value::as_str).unwrap_or("linear").to_string(),
                    keys,
                })
            })
            .collect();
        keyframes.sort_by_key(|k| k.property);
        let size = |k: &str| media.and_then(|m| m.get(k)).and_then(Value::as_f64).filter(|v| *v >= 1.0);
        Props {
            transform: Transform {
                x: num(t, "x", 0.0),
                y: num(t, "y", 0.0),
                scale: num(t, "scale", 1.0),
                rotation: num(t, "rotation", 0.0),
                flip_x: t.and_then(|t| t.get("flipX")).and_then(Value::as_bool).unwrap_or(false),
            },
            crop: Crop {
                left: num(c, "left", 0.0),
                top: num(c, "top", 0.0),
                right: num(c, "right", 0.0),
                bottom: num(c, "bottom", 0.0),
            },
            opacity: fields.get("opacity").and_then(Value::as_f64).unwrap_or(1.0),
            volume_db: pct_to_db(fields.get("volume").and_then(Value::as_f64).unwrap_or(100.0)),
            fade_in: fr(secs(fields.get("audioFadeIn").and_then(|f| f.get("duration")))),
            fade_out: fr(secs(fields.get("audioFadeOut").and_then(|f| f.get("duration")))),
            keyframes,
            media_size: size("width").zip(size("height")).map(|(w, h)| (w as u32, h as u32)),
        }
    }

    /// Document item fields for the properties that differ from the defaults (the import side of
    /// [`Props::from_item`]). Values are rounded to the precision the formats hold.
    pub fn to_fields(&self, rate: Rate, visual: bool, sound: bool) -> Map<String, Value> {
        let mut m = Map::new();
        let r = |v: f64, places: i32| {
            let k = 10f64.powi(places);
            (v * k).round() / k
        };
        let t = self.transform;
        if visual && !t.is_identity() {
            let mut o = Map::new();
            for (k, v, d) in [("x", t.x, 0.0), ("y", t.y, 0.0), ("scale", t.scale, 1.0), ("rotation", t.rotation, 0.0)]
            {
                if (v - d).abs() > 1e-9 {
                    o.insert(k.into(), json!(r(v, 4)));
                }
            }
            if t.flip_x {
                o.insert("flipX".into(), true.into());
            }
            if !o.is_empty() {
                m.insert("transform".into(), Value::Object(o));
            }
        }
        if visual && !self.crop.is_empty() {
            let c = self.crop;
            let mut o = Map::new();
            for (k, v) in [("top", c.top), ("right", c.right), ("bottom", c.bottom), ("left", c.left)] {
                if v.abs() > 1e-9 {
                    o.insert(k.into(), json!(r(v.clamp(0.0, 100.0), 4)));
                }
            }
            m.insert("crop".into(), Value::Object(o));
        }
        if visual && (self.opacity - 1.0).abs() > 1e-6 {
            m.insert("opacity".into(), json!(r(self.opacity.clamp(0.0, 1.0), 4)));
        }
        if sound && self.volume_db.abs() > 1e-6 {
            m.insert("volume".into(), json!(r(db_to_pct(self.volume_db).clamp(0.0, 200.0), 3)));
        }
        let dur = |f: i64| ove_core::time::micros_to_json(rate.micros(f));
        if sound && self.fade_in > 0 {
            m.insert("audioFadeIn".into(), json!({"duration": dur(self.fade_in)}));
        }
        if sound && self.fade_out > 0 {
            m.insert("audioFadeOut".into(), json!({"duration": dur(self.fade_out)}));
        }
        let tracks: Vec<Value> = self
            .keyframes
            .iter()
            .filter(|k| !k.keys.is_empty() && if k.property == KeyProp::Volume { sound } else { visual })
            .map(|k| {
                let places = if matches!(k.property, KeyProp::Opacity | KeyProp::Scale) { 5 } else { 4 };
                let mut o = Map::new();
                o.insert("property".into(), k.property.name().into());
                o.insert(
                    "keyframes".into(),
                    k.keys.iter().map(|p| json!({"time": dur(p.frame), "value": r(p.value, places)})).collect(),
                );
                if k.easing != "linear" {
                    o.insert("easing".into(), k.easing.clone().into());
                }
                Value::Object(o)
            })
            .collect();
        if !tracks.is_empty() {
            m.insert("keyframeTracks".into(), Value::Array(tracks));
        }
        m
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn decibels() {
        assert!((pct_to_db(50.0) + 6.0206).abs() < 1e-3);
        assert!((db_to_pct(-6.0206) - 50.0).abs() < 1e-3);
        assert_eq!(pct_to_db(0.0), SILENCE_DB);
        assert_eq!(db_to_pct(SILENCE_DB), 0.0);
        assert_eq!(pct_to_db(100.0), 0.0);
    }

    #[test]
    fn timecode_labels() {
        let tc = SourceTc { frames: 30 * 3600, rate: Rate { num: 30, den: 1 }, drop_frame: false };
        assert_eq!(tc.label(), "01:00:00:00");
        // 29.97 DF: frame 1800 is labelled 00:01:00;02.
        let df = SourceTc { frames: 1800, rate: Rate { num: 30000, den: 1001 }, drop_frame: true };
        assert_eq!(df.label(), "00:01:00;02");
        let df10 = SourceTc { frames: 17982, rate: Rate { num: 30000, den: 1001 }, drop_frame: true };
        assert_eq!(df10.label(), "00:10:00;00");
    }

    #[test]
    fn keyframe_interpolation() {
        let k = KeyTrack {
            property: KeyProp::Opacity,
            easing: "linear".into(),
            keys: vec![Key { frame: 10, value: 0.0 }, Key { frame: 20, value: 1.0 }],
        };
        assert_eq!(k.value_at(0), Some(0.0));
        assert_eq!(k.value_at(15), Some(0.5));
        assert_eq!(k.value_at(30), Some(1.0));
    }
}
