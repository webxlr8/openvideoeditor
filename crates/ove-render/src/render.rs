//! The renderer: evaluated layers → one RGBA frame at a canvas size.

use std::collections::HashMap;
use std::hash::{Hash, Hasher};
use std::path::{Path, PathBuf};
use std::sync::Arc;

use ove_core::model::Document;
use ove_core::time::Micros;
use ove_media::stages::{self, Stage};
use serde_json::{Map, Value};

use crate::backend::{Backend, CpuBackend, Tex};
use crate::canvas::{DrawParams, Place, Rgba};
use crate::captions::{CaptionCache, CaptionPlacement, draw_caption};
use crate::color::{ColorGrade, Lut};
use crate::eval::{Blend, Layer, LayerKind, Placement, canvas_size, layers_at, reference_size};
use crate::sources::{Sources, media_path};
use crate::text::{Align, TextStyle, parse_color, render_words, render_words_partial, words_of};
use crate::text_anim::{AnimState, TextAnimation, blur, glitch};
use crate::{effects, layouts};

/// A Lottie file's bytes and info.
type LottieSource = (Arc<Vec<u8>>, ove_graphics::lottie::LottieInfo);

/// A decoder not used for this many rendered frames is closed (1 s at 30 fps). Playing through a timeline of 4K clips
/// kept every clip's decoder open: 3 s after playing five 4K60 clips the app held 780–820 MB, with this 450–470 MB.
/// Returning to a closed clip costs a decoder open and seek, as a seek there does anyway.
pub const KEEP_DECODER_FRAMES: u64 = 30;

/// Renders timeline frames. Keeps decoders and rasterised text between frames.
pub struct Renderer {
    bundle: Option<PathBuf>,
    height: u32,
    pub sources: Sources,
    text: HashMap<String, (u64, Arc<Rgba>)>,
    captions: CaptionCache,
    /// Prepared code compositions by item id, keyed by a hash of the composition.
    code: HashMap<String, (u64, Option<Arc<ove_graphics::Prepared>>)>,
    /// Baked grade per item, keyed by the grade fields it was baked from.
    grades: HashMap<String, (String, Option<Arc<Lut>>)>,
    luts: HashMap<PathBuf, Option<Arc<Lut>>>,
    frames: u64,
    /// Empty areas stay transparent instead of black (export with alpha).
    transparent: bool,
    /// Where the pixels are composited (design D1).
    backend: Box<dyn Backend>,
    /// Why the backend changed while rendering (a lost GPU device), for the diagnostics overlay.
    fallback: Option<String>,
    /// Video layers read their media file's proxy when it exists (playback with "Use proxies" on). Export and agent
    /// frames never set this.
    use_proxies: bool,
    /// The proxy found for each media id (`None`: none, the original is read), looked up once per renderer.
    proxies: HashMap<String, Option<PathBuf>>,
    /// Lottie animations by file: their bytes and info (`None`: unreadable).
    lottie: HashMap<PathBuf, Option<LottieSource>>,
    /// Drawn nested timelines (nest and multicam items).
    pub nests: crate::nest::NestCache,
    /// Milliseconds of the current frame spent waiting for decoded frames and uploading them (stage timings: the
    /// rest of the frame is compositing).
    overhead_ms: f64,
    /// The decoded and uploaded frames of the current frame's video and image layers, by item id and target height
    /// (see [`Renderer::prepare_media`]).
    prepared: HashMap<(String, u32), (Tex, Arc<Rgba>)>,
}

/// Records the time since `since` as one measurement of `stage` when stage timings are on, and returns it (0 when
/// off).
fn stage_ms(stage: Stage, since: std::time::Instant) -> f64 {
    if !stages::enabled() {
        return 0.0;
    }
    let ms = since.elapsed().as_secs_f64() * 1e3;
    stages::record(stage, ms);
    ms
}

/// The animation frame a `lottie` item shows `rel_s` seconds after its start (design D9): its `speed`, then `loop`
/// (start again) or `holdLast` (keep the last frame, the default) once the animation ends; `None` when it shows
/// nothing then (ended, without loop or hold).
pub fn lottie_frame(fields: &Map<String, Value>, rel_s: f64, info: &ove_graphics::lottie::LottieInfo) -> Option<f32> {
    let speed = num(fields, "speed").unwrap_or(1.0).clamp(0.01, 100.0);
    let total = info.total_frames.max(1.0) as f64;
    let t = (rel_s.max(0.0) * speed * info.fps() as f64).max(0.0);
    if t < total {
        return Some(t as f32);
    }
    if fields.get("loop").and_then(Value::as_bool) == Some(true) {
        return Some((t % total) as f32);
    }
    (fields.get("holdLast").and_then(Value::as_bool) != Some(false)).then_some((total - 1.0) as f32)
}

/// A `lottie` item's colour slot overrides (`colorSlots`: slot id → colour).
pub fn lottie_slots(fields: &Map<String, Value>) -> Vec<(String, [u8; 3])> {
    let mut out: Vec<(String, [u8; 3])> = fields
        .get("colorSlots")
        .and_then(Value::as_object)
        .map(|o| {
            o.iter()
                .filter_map(|(k, v)| {
                    let c = v.as_str().and_then(parse_color)?;
                    Some((k.clone(), [c[0], c[1], c[2]]))
                })
                .collect()
        })
        .unwrap_or_default();
    out.sort();
    out
}

fn num(f: &Map<String, Value>, k: &str) -> Option<f64> {
    f.get(k).and_then(Value::as_f64)
}

fn color(f: &Map<String, Value>, k: &str) -> Option<[u8; 4]> {
    f.get(k).and_then(Value::as_str).and_then(parse_color)
}

/// Text style of a text item, in output pixels (`k` = output px per reference px).
pub fn text_style(f: &Map<String, Value>, k: f32, frame_w: f32) -> TextStyle {
    let size = num(f, "fontSize").unwrap_or(96.0) as f32 * k;
    let bold = crate::fonts::weight_of(f.get("fontWeight")) >= 600;
    let align = match f.get("textAlign").and_then(Value::as_str) {
        Some("left") => Align::Left,
        Some("right") => Align::Right,
        _ => Align::Center,
    };
    let stroke = match (color(f, "strokeColor"), num(f, "strokeWidth")) {
        (Some(c), Some(w)) if w > 0.0 => Some((c, w as f32 * k)),
        _ => None,
    };
    let shadow = color(f, "shadowColor").map(|c| {
        (c, num(f, "shadowOffsetX").unwrap_or(0.0) as f32 * k, num(f, "shadowOffsetY").unwrap_or(4.0) as f32 * k)
    });
    let background = color(f, "backgroundColor").map(|mut c| {
        if let Some(o) = num(f, "backgroundOpacity") {
            c[3] = (o.clamp(0.0, 1.0) * c[3] as f64) as u8;
        }
        (c, num(f, "backgroundPadding").unwrap_or(16.0) as f32 * k)
    });
    TextStyle {
        size,
        color: color(f, "color").unwrap_or([255, 255, 255, 255]),
        bold,
        align,
        line_height: num(f, "lineHeight").unwrap_or(1.2) as f32,
        letter_spacing: num(f, "letterSpacing").unwrap_or(0.0) as f32 * k,
        stroke,
        shadow,
        background,
        max_width: frame_w * 0.9,
        highlight: None,
        font: crate::fonts::spec_of(f, "fontFamily"),
        spans: crate::spans::parse(f),
    }
}

/// A plain caption style (bold white, dark outline, active word highlighted). The renderer draws captions with the
/// caption styles in `captions`; this remains for callers that want a single text image.
pub fn caption_style(f: &Map<String, Value>, k: f32, frame_w: f32, active: Option<usize>) -> TextStyle {
    let size = num(f, "captionFontSize").unwrap_or(64.0) as f32 * k;
    TextStyle {
        size,
        color: color(f, "captionTextColor").unwrap_or([255, 255, 255, 255]),
        bold: true,
        align: Align::Center,
        line_height: 1.15,
        letter_spacing: 0.0,
        stroke: Some(([0, 0, 0, 230], (size * 0.07).max(1.5))),
        shadow: None,
        background: None,
        max_width: frame_w * 0.86,
        highlight: active.map(|i| (i, color(f, "captionHighlightColor").unwrap_or([255, 212, 0, 255]))),
        font: None,
        spans: Vec::new(),
    }
}

/// What a text layer shows at its time: its words, style, typewriter reveal and animation state. Drawing and layer
/// geometry ([`crate::geometry`]) both start from this, so the geometry matches the drawn text.
#[derive(Debug, Clone)]
pub struct TextFrame {
    pub content: String,
    pub words: Vec<String>,
    pub style: TextStyle,
    /// Characters drawn (`usize::MAX`: all).
    pub reveal: usize,
    pub anim: AnimState,
    pub fill: TextFill,
    /// Perspective tilt in degrees about the horizontal and vertical axes (`transform.rotationX`, `rotationY`).
    pub tilt: (f64, f64),
}

/// A layer's perspective tilt (`transform.rotationX`, `rotationY`), clamped to ±80°.
pub fn tilt_of(fields: &Map<String, Value>) -> (f64, f64) {
    let t = fields.get("transform").and_then(Value::as_object);
    let deg = |k: &str| {
        let v = t.and_then(|t| t.get(k)).and_then(Value::as_f64).unwrap_or(0.0);
        v.clamp(-ove_core::schema::MAX_TILT, ove_core::schema::MAX_TILT)
    };
    (deg("rotationX"), deg("rotationY"))
}

/// Where the corners of a `sw`×`sh` image placed by `place` land with a perspective tilt of `(rx, ry)` degrees on a
/// `w`×`h` canvas (design D7): the image is tilted about its centre (positive `rx` takes the top edge away, positive
/// `ry` the right edge), projected with a focal length of twice the canvas's long edge, then turned by the layer's
/// rotation. Corner order: top-left, top-right, bottom-right, bottom-left of the image.
pub fn tilt_quad(place: &Place, sw: f64, sh: f64, (rx, ry): (f64, f64), (w, h): (u32, u32)) -> [[f64; 2]; 4] {
    let focal = 2.0 * w.max(h) as f64;
    let (sa, ca) = rx.to_radians().sin_cos();
    let (sb, cb) = ry.to_radians().sin_cos();
    let (sr, cr) = place.rotation.to_radians().sin_cos();
    [(0.0, 0.0), (sw, 0.0), (sw, sh), (0.0, sh)].map(|(u, v)| {
        let (x, y) = ((u - sw / 2.0) * place.sx, (v - sh / 2.0) * place.sy);
        // About the horizontal axis, then the vertical one; z grows away from the viewer.
        let (y1, z1) = (y * ca, -y * sa);
        let (x2, z2) = (x * cb - z1 * sb, x * sb + z1 * cb);
        let k = focal / (focal + z2);
        let (px, py) = (x2 * k, y1 * k);
        [px * cr - py * sr + place.cx, px * sr + py * cr + place.cy]
    })
}

/// How a text layer's letters are filled (`textFill`, add-viewer-interaction-and-text-fills design D6).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum TextFill {
    /// The text colour (and outline, shadow and background as styled).
    Color,
    /// The composite below shows through the letters; the rest of the box is this matte colour (straight RGBA).
    Footage([u8; 4]),
    /// White letters drawn with the difference blend: the inverse of the composite below.
    Inverted,
}

impl TextFill {
    pub fn of(fields: &Map<String, Value>) -> TextFill {
        match fields.get("textFill").and_then(Value::as_str) {
            Some("footage") => TextFill::Footage(color(fields, "footageMatteColor").unwrap_or([0, 0, 0, 255])),
            Some("inverted") => TextFill::Inverted,
            _ => TextFill::Color,
        }
    }

    /// The blend a layer with this fill draws with (`blend`: the layer's own).
    pub fn blend(self, blend: Blend) -> Blend {
        if self == TextFill::Inverted { Blend::Difference } else { blend }
    }
}

/// The letters alone as a stencil: white glyphs, no outline, shadow or background colour (its padding kept, so the
/// box of a footage fill is the box the text would have).
fn stencil(mut st: TextStyle) -> TextStyle {
    st.color = [255, 255, 255, 255];
    st.stroke = None;
    st.shadow = None;
    st.highlight = None;
    st.background = st.background.map(|(_, pad)| ([0, 0, 0, 0], pad));
    st
}

/// A footage fill's image from the stencil: the matte colour where there is no glyph, transparent in the glyphs.
fn footage_matte(mut img: Rgba, matte: [u8; 4]) -> Rgba {
    for p in img.data.chunks_exact_mut(4) {
        let glyph = p[3] as u32;
        p[0] = matte[0];
        p[1] = matte[1];
        p[2] = matte[2];
        p[3] = ((255 - glyph) * matte[3] as u32 / 255) as u8;
    }
    img
}

impl TextFrame {
    /// The text a layer shows with `k` canvas pixels per reference pixel in an area `area_w` pixels wide; `None` when
    /// it shows nothing (empty text, or an animation that hides it at this time).
    pub fn of(layer: &Layer, k: f64, area_w: f64) -> Option<TextFrame> {
        let content = layer.fields.get("textContent").and_then(Value::as_str).unwrap_or("").to_string();
        if content.trim().is_empty() {
            return None;
        }
        let anim = TextAnimation::from_fields(&layer.fields)
            .map(|a| a.state(layer.rel_us as f64 / 1e6, layer.dur_us as f64 / 1e6))
            .unwrap_or_default();
        if anim.opacity <= 0.0 || anim.reveal <= 0.0 {
            return None;
        }
        let fill = TextFill::of(&layer.fields);
        let style = text_style(&layer.fields, k as f32, area_w as f32);
        let style = if fill == TextFill::Color { style } else { stencil(style) };
        let words = words_of(&content);
        let reveal = if anim.reveal < 1.0 {
            let total: usize = words.iter().map(|w| w.chars().count() + 1).sum();
            (total as f64 * anim.reveal).floor() as usize
        } else {
            usize::MAX
        };
        Some(TextFrame { content, words, style, reveal, anim, fill, tilt: tilt_of(&layer.fields) })
    }

    /// Cache key of the rasterised text (before blur and glitch).
    pub fn key(&self) -> u64 {
        let mut hasher = std::collections::hash_map::DefaultHasher::new();
        self.content.hash(&mut hasher);
        format!("{:?}", self.style).hash(&mut hasher);
        self.reveal.hash(&mut hasher);
        self.fill.hash(&mut hasher);
        hasher.finish()
    }

    /// The rasterised text, before blur and glitch.
    pub fn raster(&self) -> Rgba {
        let img = if self.reveal == usize::MAX {
            render_words(&self.words, &self.style)
        } else {
            render_words_partial(&self.words, &self.style, self.reveal)
        };
        match self.fill {
            TextFill::Footage(matte) => footage_matte(img, matte),
            TextFill::Color | TextFill::Inverted => img,
        }
    }

    /// The raster after the animation's blur and glitch (which pad it).
    pub fn animated(&self, img: Arc<Rgba>) -> Arc<Rgba> {
        animate_text(img, &self.anim, self.style.size)
    }

    /// Where the (animated) text image goes, around `centre` (canvas pixels).
    pub fn place(&self, layer: &Layer, centre: (f64, f64)) -> Place {
        let x = &layer.xform;
        let flip = if x.flip_x { -1.0 } else { 1.0 };
        let size = self.style.size as f64;
        let s = x.scale * self.anim.scale;
        Place {
            cx: centre.0 + self.anim.dx * size,
            cy: centre.1 + self.anim.dy * size,
            sx: s * flip,
            sy: s,
            rotation: x.rotation + self.anim.rotation,
        }
    }
}

/// The area a layer is placed in on a `w`×`h` canvas (its layout slot, else the frame), and the centre the layer's
/// transform puts it at (`k` canvas pixels per reference pixel): `(area x, y, w, h, centre)`.
pub fn layer_area(layer: &Layer, w: u32, h: u32, k: f64) -> (f64, f64, f64, f64, (f64, f64)) {
    let (area_x, area_y, area_w, area_h) = match layer.slot {
        Some(s) => (s[0] as f64 * w as f64, s[1] as f64 * h as f64, s[2] as f64 * w as f64, s[3] as f64 * h as f64),
        None => (0.0, 0.0, w as f64, h as f64),
    };
    let x = &layer.xform;
    (area_x, area_y, area_w, area_h, (area_x + area_w / 2.0 + x.x * k, area_y + area_h / 2.0 + x.y * k))
}

/// The size of a code item's composition: its `codeComposition` width and height, else the reference frame.
pub fn code_size(layer: &Layer, aspect: &str) -> Option<(u32, u32)> {
    let c = ove_graphics::CodeComposition::from_value(layer.fields.get("codeComposition")?)?;
    let (rw, rh) = reference_size(aspect);
    Some((c.width.unwrap_or(rw).clamp(16, 8192), c.height.unwrap_or(rh).clamp(16, 8192)))
}

/// Where a code layer's composition (`cw`×`ch` composition pixels) goes in its area: the placement with the scale in
/// canvas pixels per composition pixel.
pub fn code_place(layer: &Layer, area_w: f64, area_h: f64, centre: (f64, f64), (cw, ch): (u32, u32)) -> Place {
    let x = &layer.xform;
    let flip = if x.flip_x { -1.0 } else { 1.0 };
    let s = (area_w / cw as f64).min(area_h / ch as f64) * x.scale;
    Place { cx: centre.0, cy: centre.1, sx: s * flip, sy: s, rotation: x.rotation }
}

/// Blur and glitch for an animated text image (sizes relative to the font size).
fn animate_text(img: Arc<Rgba>, anim: &AnimState, size: f32) -> Arc<Rgba> {
    let mut img = img;
    if anim.blur > 0.0 {
        img = Arc::new(blur(&img, anim.blur as f32 * size));
    }
    if anim.glitch > 0.0 {
        img = Arc::new(glitch(&img, anim.glitch as f32 * size * 0.08, anim.seed));
    }
    img
}

impl Renderer {
    /// Renders a code layer at the size it is shown: (image, composition size, image px per composition px).
    fn code_frame(
        &mut self,
        doc: &Document,
        layer: &crate::eval::Layer,
        (w, h): (u32, u32),
        zoom: f64,
    ) -> Option<(Rgba, (u32, u32), f64)> {
        let value = layer.fields.get("codeComposition")?;
        let mut hasher = std::collections::hash_map::DefaultHasher::new();
        value.to_string().hash(&mut hasher);
        doc.project.aspect_ratio.hash(&mut hasher);
        let key = hasher.finish();
        let prepared = match self.code.get(&layer.item_id) {
            Some((k, p)) if *k == key => p.clone(),
            _ => {
                let p = ove_graphics::CodeComposition::from_value(value)
                    .ok_or_else(|| "codeComposition is not an object".to_string())
                    .and_then(|c| {
                        ove_graphics::prepare(&c, reference_size(&doc.project.aspect_ratio))
                            .map_err(|d| d.iter().map(|d| d.message.clone()).collect::<Vec<_>>().join("; "))
                    });
                let p = match p {
                    Ok(p) => Some(Arc::new(p)),
                    Err(e) => {
                        tracing::warn!(item = %layer.item_id, "code item does not compile: {e}");
                        None
                    }
                };
                self.code.insert(layer.item_id.clone(), (key, p.clone()));
                p
            }
        }?;
        let fit = (w as f64 / prepared.width as f64).min(h as f64 / prepared.height as f64);
        let scale = (fit * zoom.abs().clamp(0.05, 2.0)).clamp(0.01, 4.0);
        let bundle = self.bundle.clone();
        let load = |id: &str| media_path(doc, bundle.as_deref(), id).and_then(|p| std::fs::read(p).ok()).map(Arc::new);
        let fps = doc.project.extra.get("fps").and_then(Value::as_f64).unwrap_or(30.0);
        let t = ove_graphics::FrameTime { time: layer.rel_us as f64 / 1e6, duration: layer.dur_us as f64 / 1e6, fps };
        match ove_graphics::render(&prepared, t, scale as f32, &load, ove_graphics::Limits::default()) {
            Ok(r) => {
                let img = Rgba { w: r.frame.width, h: r.frame.height, data: r.frame.rgba };
                // The frame is `scale` x the composition, rounded: use the real ratio.
                let real = img.w as f64 / prepared.width as f64;
                Some((img, (prepared.width, prepared.height), real))
            }
            Err(d) => {
                tracing::warn!(item = %layer.item_id, "code item failed at {:.2}s: {}", t.time, d[0].message);
                None
            }
        }
    }

    /// `height` is the output height in pixels; the width follows the project's aspect ratio.
    pub fn new(bundle: Option<&Path>, height: u32) -> Self {
        Renderer {
            bundle: bundle.map(Path::to_path_buf),
            height,
            sources: Sources::default(),
            text: HashMap::new(),
            captions: CaptionCache::default(),
            code: HashMap::new(),
            grades: HashMap::new(),
            luts: HashMap::new(),
            frames: 0,
            transparent: false,
            backend: Box::new(CpuBackend::new()),
            fallback: None,
            use_proxies: false,
            proxies: HashMap::new(),
            lottie: HashMap::new(),
            nests: Default::default(),
            overhead_ms: 0.0,
            prepared: HashMap::new(),
        }
    }

    /// A renderer that composites with `backend` instead of the CPU reference.
    pub fn with_backend(bundle: Option<&Path>, height: u32, backend: Box<dyn Backend>) -> Self {
        Renderer { backend, ..Renderer::new(bundle, height) }
    }

    /// The backend's name (`"cpu"` or `"gpu"`).
    pub fn backend_name(&self) -> &'static str {
        self.backend.name()
    }

    /// Replaces the backend (for example after a GPU device loss); cached frames and text stay.
    pub fn set_backend(&mut self, backend: Box<dyn Backend>) {
        self.backend = backend;
        self.fallback = None;
    }

    /// Why the renderer left the backend it was given, when it did (`"GPU device lost: …"`).
    pub fn fallback(&self) -> Option<&str> {
        self.fallback.as_deref()
    }

    /// Switches to the CPU backend when the current one can no longer render (design D9: a device loss during
    /// preview falls back to the CPU and is logged). True when it switched.
    fn recover(&mut self) -> bool {
        if self.backend.healthy() {
            return false;
        }
        let from = self.backend.name();
        tracing::warn!(
            backend = from,
            "the {from} backend stopped working (device lost); continuing on the CPU backend"
        );
        self.backend = Box::new(CpuBackend::new());
        self.fallback = Some(format!("{from} device lost: switched to the CPU backend"));
        true
    }

    /// Leaves areas no layer covers transparent (alpha 0) instead of opaque black, and keeps the layers' alpha in
    /// the result: for exports with an alpha channel.
    pub fn set_transparent(&mut self, on: bool) {
        self.transparent = on;
    }

    /// Reads proxies instead of originals for video layers whose proxy exists (`proxies/<contentId>_1080.mp4` in the
    /// bundle). For playback only: export and agent inspection frames always read the originals.
    pub fn set_use_proxies(&mut self, on: bool) {
        if self.use_proxies != on {
            self.use_proxies = on;
            self.proxies.clear();
            // Open decoders read the other files.
            let mut fresh = Sources::default();
            fresh.hwaccel = self.sources.hwaccel.clone();
            fresh.forward_window = self.sources.forward_window;
            fresh.read_ahead = self.sources.read_ahead;
            self.sources = fresh;
        }
    }

    /// Frames each video layer decodes ahead on its own thread (playback and export, which read frames in order; see
    /// [`Sources::read_ahead`]). Decoders opened from now on use it.
    pub fn set_read_ahead(&mut self, frames: usize) {
        self.sources.read_ahead = frames;
    }

    /// The decoded frame a video or image layer draws into a target `h` pixels high.
    fn media_frame(&mut self, doc: &Document, layer: &Layer, h: u32) -> Option<Arc<Rgba>> {
        let (media_id, src_us, image) = match &layer.kind {
            LayerKind::Video { media_id, src_us, .. } => (media_id, *src_us, false),
            LayerKind::Image { media_id } => (media_id, 0, true),
            _ => return None,
        };
        let path =
            if image { media_path(doc, self.bundle.as_deref(), media_id) } else { self.video_path(doc, media_id) }?;
        // Decode at the size it is shown (up to 2× for zoomed layers), never above 2160 lines.
        let max_h = ((h as f64 * layer.xform.scale.abs().clamp(1.0, 2.0)).ceil() as u32).min(2160);
        let waited = std::time::Instant::now();
        let frame = self.sources.frame(&layer.item_id, &path, src_us, max_h, image);
        self.overhead_ms += stage_ms(Stage::DecodeWait, waited);
        frame
    }

    /// Decodes the frames of the video and image layers among `layers` (drawn into targets `h` pixels high) and
    /// uploads them together, so a GPU backend copies them in parallel; `draw_layer` takes them from there.
    fn prepare_media(&mut self, doc: &Document, layers: &[Layer], h: u32) {
        let mut keys = Vec::new();
        let mut frames = Vec::new();
        for layer in layers {
            if let Some(f) = self.media_frame(doc, layer, h) {
                keys.push((layer.item_id.clone(), h));
                frames.push(f);
            }
        }
        if frames.is_empty() {
            return;
        }
        let uploading = std::time::Instant::now();
        let texs = self.backend.upload_many(&frames);
        self.overhead_ms += stage_ms(Stage::Upload, uploading);
        for ((key, frame), tex) in keys.into_iter().zip(frames).zip(texs) {
            if let Some((old, _)) = self.prepared.insert(key, (tex, frame)) {
                self.backend.release(old);
            }
        }
    }

    /// The file a video layer reads: the proxy when proxies are on and it exists, else the original.
    fn video_path(&mut self, doc: &Document, media_id: &str) -> Option<PathBuf> {
        if self.use_proxies
            && let Some(bundle) = self.bundle.as_deref()
        {
            let found = self.proxies.entry(media_id.to_string()).or_insert_with(|| {
                let cid = doc.registry.get(media_id)?.fields.get("contentId")?.as_str()?;
                ove_media::proxy::existing(bundle, cid)
            });
            if let Some(p) = found {
                return Some(p.clone());
            }
        }
        media_path(doc, self.bundle.as_deref(), media_id)
    }

    pub fn size(&self, doc: &Document) -> (u32, u32) {
        canvas_size(&doc.project.aspect_ratio, self.height)
    }

    /// Loads a `.cube` file named by a grade (absolute, or relative to the bundle), cached by path.
    fn load_lut(&mut self, file: &str) -> Option<Arc<Lut>> {
        let p = PathBuf::from(file);
        let p = if p.is_absolute() { p } else { self.bundle.as_ref().map(|b| b.join(&p)).unwrap_or(p) };
        self.luts
            .entry(p.clone())
            .or_insert_with(|| {
                let text = std::fs::read_to_string(&p).ok()?;
                match Lut::parse_cube(&text) {
                    Ok(l) => Some(Arc::new(l)),
                    Err(e) => {
                        tracing::warn!("LUT {}: {e}", p.display());
                        None
                    }
                }
            })
            .clone()
    }

    /// The item's full grade (wheels, curves, saturation, LUTs) baked into one lattice, cached per item.
    fn color_grade(&mut self, item_id: &str, f: &Map<String, Value>) -> Option<Arc<Lut>> {
        let cg = f.get("colorGrade");
        let preset = f.get("lutPresetId");
        if cg.is_none() && preset.is_none() {
            return None;
        }
        let key = format!("{cg:?}|{preset:?}|{:?}", f.get("lutIntensity"));
        if let Some((k, lut)) = self.grades.get(item_id)
            && *k == key
        {
            return lut.clone();
        }
        let file = cg.and_then(|c| c.get("lut")).and_then(|l| l.get("file")).and_then(Value::as_str);
        let loaded = file.and_then(|p| self.load_lut(p));
        let loader = move |_: &str| loaded.clone();
        let lut = ColorGrade::from_fields(f, &loader).map(|g| Arc::new(g.bake()));
        self.grades.insert(item_id.to_string(), (key, lut.clone()));
        lut
    }

    /// The bytes and info of a Lottie media file, read once per renderer.
    fn lottie_source(&mut self, doc: &Document, media_id: &str) -> Option<LottieSource> {
        let path = media_path(doc, self.bundle.as_deref(), media_id)?;
        self.lottie
            .entry(path.clone())
            .or_insert_with(|| {
                let bytes = std::fs::read(&path).ok()?;
                match ove_graphics::lottie::probe(&bytes) {
                    Ok(info) => Some((Arc::new(bytes), info)),
                    Err(e) => {
                        tracing::warn!(path = %path.display(), "the Lottie file cannot be drawn: {e}");
                        None
                    }
                }
            })
            .clone()
    }

    /// Draws one layer into `target` with the given opacity and blend (the caller handles transitions).
    #[allow(clippy::too_many_arguments)]
    fn draw_layer(&mut self, doc: &Document, target: Tex, layer: &Layer, k: f64, opacity: f32, blend: Blend) {
        let (w, h) = self.backend.size(target);
        let x = &layer.xform;
        // A layout slot replaces the frame as the area the layer is placed in.
        let (_, _, area_w, area_h, centre) = layer_area(layer, w, h, k);
        match &layer.kind {
            LayerKind::Video { .. } | LayerKind::Image { .. } => {
                let (tex, frame) = match self.prepared.remove(&(layer.item_id.clone(), h)) {
                    Some(p) => p,
                    None => {
                        let Some(frame) = self.media_frame(doc, layer, h) else { return };
                        let uploading = std::time::Instant::now();
                        let tex = self.backend.upload(&frame);
                        self.overhead_ms += stage_ms(Stage::Upload, uploading);
                        (tex, frame)
                    }
                };
                let cg = self.color_grade(&layer.item_id, &layer.fields);
                if let Some(g) = &layer.grade {
                    self.backend.grade(tex, g);
                }
                if let Some(l) = &cg {
                    self.backend.lut(tex, l, 1.0);
                }
                if let Some(e) = layer.fields.get("effects") {
                    effect_stack(&mut *self.backend, tex, e, layer);
                }
                let (place, crop) = media_placement(layer, frame.w, frame.h, w, h, k);
                let s = place.sy;
                let params = DrawParams {
                    opacity,
                    blend,
                    crop,
                    radius: (layer.border_radius as f64 * k / s.abs().max(1e-6)) as f32,
                };
                self.backend.draw(target, tex, place, &params);
                self.backend.release(tex);
            }
            LayerKind::Text => {
                let Some(text) = TextFrame::of(layer, k, area_w) else { return };
                let key = text.key();
                let img = match self.text.get(&layer.item_id) {
                    Some((hk, img)) if *hk == key => img.clone(),
                    _ => {
                        let img = Arc::new(text.raster());
                        self.text.insert(layer.item_id.clone(), (key, img.clone()));
                        img
                    }
                };
                let img = animate_text(img, &text.anim, text.style.size);
                let place = text.place(layer, centre);
                let tex = self.backend.upload(&img);
                let tilted = text.tilt != (0.0, 0.0);
                // A footage fill is its matte drawn normally (the composite stays in the letters); an inverted fill
                // is white letters drawn with the difference blend. Both are native on every backend.
                let params = DrawParams {
                    opacity: opacity * text.anim.opacity as f32,
                    blend: text.fill.blend(blend),
                    ..Default::default()
                };
                if tilted {
                    let q = tilt_quad(&place, img.w as f64, img.h as f64, text.tilt, (w, h));
                    self.backend.draw_quad(target, tex, q, &params);
                } else {
                    self.backend.draw(target, tex, place, &params);
                }
                self.backend.release(tex);
            }
            LayerKind::Code => {
                let Some((img, size, real)) = self.code_frame(doc, layer, (w, h), x.scale) else { return };
                // The image is `real` image pixels per composition pixel.
                let mut place = code_place(layer, area_w, area_h, centre, size);
                place.sx /= real;
                place.sy /= real;
                let s = place.sy;
                let params = DrawParams {
                    opacity,
                    blend,
                    crop: layer.crop,
                    radius: (layer.border_radius as f64 * k / s.abs().max(1e-6)) as f32,
                };
                let tex = self.backend.upload(&Arc::new(img));
                self.backend.draw(target, tex, place, &params);
                self.backend.release(tex);
            }
            LayerKind::Lottie { media_id } => {
                let Some((bytes, info)) = self.lottie_source(doc, media_id) else { return };
                let Some(frame) = lottie_frame(&layer.fields, layer.rel_s as f64, &info) else { return };
                let size = (info.width.max(1.0).round() as u32, info.height.max(1.0).round() as u32);
                let mut place = code_place(layer, area_w, area_h, centre, size);
                // Drawn from the vectors at the size it is shown (at most 4096 pixels a side), so it is sharp at any
                // scale.
                let shown = |n: u32| ((n as f64 * place.sy.abs()).round() as u32).clamp(1, 4096);
                let (iw, ih) = (shown(size.0), shown(size.1));
                let slots = lottie_slots(&layer.fields);
                let rgba = match ove_graphics::lottie::render_frame(&bytes, frame, iw, ih, &slots) {
                    Ok((rgba, _)) => rgba,
                    Err(e) => {
                        tracing::warn!(item = %layer.item_id, "a Lottie frame failed: {e}");
                        return;
                    }
                };
                place.sx *= size.0 as f64 / iw as f64;
                place.sy *= size.1 as f64 / ih as f64;
                let params = DrawParams {
                    opacity,
                    blend,
                    crop: layer.crop,
                    radius: (layer.border_radius as f64 * k / place.sy.abs().max(1e-6)) as f32,
                };
                let tex = self.backend.upload(&Arc::new(Rgba { w: iw, h: ih, data: rgba }));
                self.backend.draw(target, tex, place, &params);
                self.backend.release(tex);
            }
            LayerKind::Caption { words, .. } => {
                // Caption styles: see `captions` and `captions_presets`.
                let at = CaptionPlacement { k: k as f32, dx: x.x * k, dy: x.y * k, scale: x.scale, opacity };
                let (captions, fields, rel) = (&mut self.captions, &layer.fields, layer.rel_us);
                self.backend.cpu(target, &mut |img| draw_caption(img, captions, fields, words, rel, at));
            }
            LayerKind::Adjustment => {
                let cg = self.color_grade(&layer.item_id, &layer.fields);
                let fx = layer.fields.get("effects").filter(|e| e.as_array().is_some_and(|a| !a.is_empty()));
                let sigma = layer.blur * k as f32;
                let blur = crate::blur::kernel(sigma).is_some();
                if layer.grade.is_none() && cg.is_none() && fx.is_none() && !blur {
                    return;
                }
                let before = (opacity < 1.0).then(|| self.backend.copy(target));
                if blur {
                    // An adjustment layer's blur softens everything under it, before its grade and effects.
                    self.backend.blur(target, sigma);
                }
                if let Some(g) = &layer.grade {
                    self.backend.grade(target, g);
                }
                if let Some(l) = &cg {
                    self.backend.lut(target, l, 1.0);
                }
                if let Some(e) = fx {
                    effect_stack(&mut *self.backend, target, e, layer);
                }
                if let Some(b) = before {
                    self.backend.mix(target, b, opacity);
                    self.backend.release(b);
                }
            }
            LayerKind::Nest { timeline, child_us, angle } => {
                let Some(frame) = self.nested_frame(doc, timeline, *child_us, angle.as_deref(), h) else { return };
                let cg = self.color_grade(&layer.item_id, &layer.fields);
                let tex = self.backend.upload(&frame);
                if let Some(g) = &layer.grade {
                    self.backend.grade(tex, g);
                }
                if let Some(l) = &cg {
                    self.backend.lut(tex, l, 1.0);
                }
                if let Some(e) = layer.fields.get("effects") {
                    effect_stack(&mut *self.backend, tex, e, layer);
                }
                let (place, crop) = media_placement(layer, frame.w, frame.h, w, h, k);
                let params = DrawParams {
                    opacity,
                    blend,
                    crop,
                    radius: (layer.border_radius as f64 * k / place.sy.abs().max(1e-6)) as f32,
                };
                self.backend.draw(target, tex, place, &params);
                self.backend.release(tex);
            }
            LayerKind::Shader => {
                let Some(comp) = layer.fields.get("shaderComposition").and_then(Value::as_object) else { return };
                let Some(id) = comp.get("template").and_then(Value::as_str) else { return };
                let empty = Map::new();
                let params = comp.get("params").and_then(Value::as_object).unwrap_or(&empty);
                let amount = effects::shader_strength(comp, layer.rel_s, layer.dur_s) * opacity;
                self.backend.effect(target, id, params, amount, layer.rel_s);
            }
        }
    }

    /// The mean source colour (before grade and effects, 0..1) of item `item_id` under the canvas rectangle `rect`
    /// ([x0, y0, x1, y1] as fractions of the frame; a point when both corners are equal: the 3×3 source pixels
    /// around it) at `t_us`. `Ok(None)` when the rectangle misses the layer; an error when the item is not a visible
    /// video or image at that time. The key colour sampler uses this.
    pub fn sample_source(
        &mut self,
        doc: &Document,
        item_id: &str,
        t_us: Micros,
        rect: [f64; 4],
    ) -> Result<Option<[f32; 3]>, String> {
        let (w, h) = self.size(doc);
        let (_, ref_h) = reference_size(&doc.project.aspect_ratio);
        let k = h as f64 / ref_h as f64;
        let layer = layers_at(doc, t_us)
            .into_iter()
            .find(|l| l.item_id == item_id)
            .ok_or_else(|| format!("item {item_id} is not visible at this time"))?;
        let (media_id, src_us, image) = match &layer.kind {
            LayerKind::Video { media_id, src_us } => (media_id.clone(), *src_us, false),
            LayerKind::Image { media_id } => (media_id.clone(), 0, true),
            _ => return Err(format!("item {item_id} is not a video or image")),
        };
        let path = media_path(doc, self.bundle.as_deref(), &media_id).ok_or("the item's media has no file")?;
        let max_h = ((h as f64 * layer.xform.scale.abs().clamp(1.0, 2.0)).ceil() as u32).min(2160);
        let frame =
            self.sources.frame(&layer.item_id, &path, src_us, max_h, image).ok_or("the frame could not be decoded")?;
        let (place, crop) = media_placement(&layer, frame.w, frame.h, w, h, k);
        let (sw, sh) = (frame.w as f64, frame.h as f64);
        let (cl, cr) = (sw * crop[3] as f64 / 100.0, sw - sw * crop[1] as f64 / 100.0);
        let (ct, cb) = (sh * crop[0] as f64 / 100.0, sh - sh * crop[2] as f64 / 100.0);
        let (sin, cos) = place.rotation.to_radians().sin_cos();
        // The source pixel under a canvas pixel centre, when it is inside the cropped source.
        let source = |x: f64, y: f64| -> Option<(i64, i64)> {
            let (dx, dy) = (x - place.cx, y - place.cy);
            let u = (dx * cos + dy * sin) / place.sx + sw / 2.0;
            let v = (-dx * sin + dy * cos) / place.sy + sh / 2.0;
            (u >= cl && u < cr && v >= ct && v < cb).then_some((u.floor() as i64, v.floor() as i64))
        };
        let [x0, y0, x1, y1] = rect.map(|v| v.clamp(0.0, 1.0));
        let (x0, x1, y0, y1) =
            (x0.min(x1) * w as f64, x0.max(x1) * w as f64, y0.min(y1) * h as f64, y0.max(y1) * h as f64);
        let mut points = Vec::new();
        if x1 - x0 < 1.0 && y1 - y0 < 1.0 {
            if let Some((u, v)) = source(x0.floor() + 0.5, y0.floor() + 0.5) {
                for dy in -1..=1 {
                    for dx in -1..=1 {
                        points.push((u + dx, v + dy));
                    }
                }
            }
        } else {
            // Every canvas pixel of the rectangle, at most 64 × 64 of them.
            let (nx, ny) = (((x1 - x0).ceil() as usize).clamp(1, 64), ((y1 - y0).ceil() as usize).clamp(1, 64));
            for j in 0..ny {
                for i in 0..nx {
                    let x = x0 + (i as f64 + 0.5) * (x1 - x0) / nx as f64;
                    let y = y0 + (j as f64 + 0.5) * (y1 - y0) / ny as f64;
                    points.extend(source(x, y));
                }
            }
        }
        if points.is_empty() {
            return Ok(None);
        }
        let mut acc = [0.0f64; 3];
        for (u, v) in &points {
            let (u, v) = ((*u).clamp(0, frame.w as i64 - 1) as u32, (*v).clamp(0, frame.h as i64 - 1) as u32);
            let p = frame.px(u, v);
            for c in 0..3 {
                acc[c] += p[c] as f64 / 255.0;
            }
        }
        let n = points.len() as f64;
        Ok(Some(acc.map(|v| (v / n) as f32)))
    }

    /// Draws the visible layer of item `item_id` at `t_us` alone on a transparent canvas of the renderer's size, at
    /// full opacity with the normal blend and without its transition: the layer's own pixels, for hit testing. `None`
    /// when the item is not visible then.
    pub fn render_layer(&mut self, doc: &Document, t_us: Micros, item_id: &str) -> Option<Rgba> {
        self.recover();
        let (w, h) = self.size(doc);
        let (_, ref_h) = reference_size(&doc.project.aspect_ratio);
        let k = h as f64 / ref_h as f64;
        let layer = layers_at(doc, t_us).into_iter().find(|l| l.item_id == item_id)?;
        let canvas = self.backend.create(w, h, [0, 0, 0, 0]);
        self.draw_layer(doc, canvas, &layer, k, 1.0, Blend::Normal);
        let out = self.backend.read(canvas);
        self.backend.release(canvas);
        Some(out)
    }

    /// The pixel size of the frame a video or image layer draws at `t_us`, decoded (aspect ratio of the source).
    pub fn source_size(&mut self, doc: &Document, layer: &Layer) -> Option<(u32, u32)> {
        let (media_id, src_us, image) = match &layer.kind {
            LayerKind::Video { media_id, src_us } => (media_id, *src_us, false),
            LayerKind::Image { media_id } => (media_id, 0, true),
            _ => return None,
        };
        let path = media_path(doc, self.bundle.as_deref(), media_id)?;
        let (_, h) = self.size(doc);
        let max_h = ((h as f64 * layer.xform.scale.abs().clamp(1.0, 2.0)).ceil() as u32).min(2160);
        let frame = self.sources.frame(&layer.item_id, &path, src_us, max_h, image)?;
        Some((frame.w, frame.h))
    }

    /// Closes every open decoder and nested timeline, keeping the backend and the small caches: an idle preview gives
    /// the memory back (about 100 MB per open 4K decoder). The next frame reopens what it needs.
    pub fn release_media(&mut self) {
        self.sources.clear();
        self.backend.trim();
        self.nests = crate::nest::NestCache::default();
    }

    /// Renders the frame at timeline time `t_us`.
    pub fn render(&mut self, doc: &Document, t_us: Micros) -> Rgba {
        let started = std::time::Instant::now();
        self.recover();
        let out = self.render_once(doc, t_us);
        // A frame made while the device was lost is not trusted: render it again on the CPU.
        let out = if self.recover() { self.render_once(doc, t_us) } else { out };
        stage_ms(Stage::Frame, started);
        out
    }

    /// Renders the frame at `t_us` and starts reading it back without waiting for it ([`Backend::read_later`]): a
    /// caller that reads frames in order (export) handles one frame while the backend works on the next.
    pub fn render_later(&mut self, doc: &Document, t_us: Micros) -> Box<dyn crate::backend::PendingRead> {
        let started = std::time::Instant::now();
        let pending = self.render_later_once(doc, t_us, false);
        stage_ms(Stage::Frame, started);
        pending
    }

    /// [`Renderer::render_later`], converted to NV12 by the backend when it can (an opaque frame for an encoder that
    /// takes NV12); see [`Backend::read_later_nv12`].
    pub fn render_later_nv12(&mut self, doc: &Document, t_us: Micros) -> Box<dyn crate::backend::PendingRead> {
        let started = std::time::Instant::now();
        let pending = self.render_later_once(doc, t_us, !self.transparent);
        stage_ms(Stage::Frame, started);
        pending
    }

    fn render_later_once(&mut self, doc: &Document, t_us: Micros, nv12: bool) -> Box<dyn crate::backend::PendingRead> {
        self.recover();
        let canvas = self.compose(doc, t_us, false);
        let converted = if nv12 { self.backend.read_later_nv12(canvas) } else { None };
        let pending = match converted {
            Some(p) => p,
            None => self.backend.read_later(canvas),
        };
        self.backend.release(canvas);
        // A frame made while the device was lost is not trusted: render it again on the CPU.
        if self.recover() {
            return Box::new(crate::backend::Ready(Arc::new(self.render_once(doc, t_us))));
        }
        pending
    }

    fn render_once(&mut self, doc: &Document, t_us: Micros) -> Rgba {
        let canvas = self.compose(doc, t_us, true);
        let reading = std::time::Instant::now();
        let out = self.backend.read(canvas);
        stage_ms(Stage::Readback, reading);
        self.backend.release(canvas);
        out
    }

    /// Draws the frame at `t_us` into a new canvas. With stage timings on, `wait` waits for the backend to finish
    /// (so the compositing time includes the GPU's); without it the compositing time is the time to hand the work
    /// over.
    fn compose(&mut self, doc: &Document, t_us: Micros, wait: bool) -> Tex {
        let started = std::time::Instant::now();
        self.overhead_ms = 0.0;
        let (w, h) = self.size(doc);
        let (_, ref_h) = reference_size(&doc.project.aspect_ratio);
        let k = h as f64 / ref_h as f64;
        let canvas = self.backend.create(w, h, if self.transparent { [0, 0, 0, 0] } else { [0, 0, 0, 255] });
        self.sources.next_frame();
        let layers = layers_at(doc, t_us);
        self.prepare_media(doc, &layers, h);
        self.draw_layers(doc, canvas, layers, k);
        // Prepared frames no layer drew (a layer that draws nothing at this time).
        for (_, (tex, _)) in self.prepared.drain() {
            self.backend.release(tex);
        }
        self.frames += 1;
        self.sources.trim(KEEP_DECODER_FRAMES);
        if self.frames.is_multiple_of(120) && self.grades.len() > 256 {
            self.grades.clear();
        }
        if !self.transparent {
            self.backend.opaque(canvas);
        }
        if stages::enabled() {
            if wait {
                // Wait for the GPU here, so the readback after measures only the copy.
                let waiting = std::time::Instant::now();
                self.backend.flush();
                stage_ms(Stage::GpuWait, waiting);
            }
            stages::record(Stage::Composite, started.elapsed().as_secs_f64() * 1e3 - self.overhead_ms);
        }
        canvas
    }
}

impl Renderer {
    /// Draws evaluated layers onto `canvas` bottom first, with their transitions.
    fn draw_layers(&mut self, doc: &Document, canvas: Tex, layers: Vec<Layer>, k: f64) {
        let (w, h) = self.backend.size(canvas);
        for layer in layers {
            // An item's blur, in canvas pixels. A visual layer is drawn on its own, blurred, then composited; an
            // adjustment layer blurs what is under it (in `draw_layer`). Shader items are not blurred.
            let sigma = layer.blur * k as f32;
            let blurred = crate::blur::kernel(sigma).is_some()
                && !matches!(layer.kind, LayerKind::Adjustment | LayerKind::Shader);
            let Some(st) = layer.trans.clone() else {
                if blurred {
                    let off = self.backend.create(w, h, [0, 0, 0, 0]);
                    self.draw_layer(doc, off, &layer, k, 1.0, Blend::Normal);
                    self.backend.blur(off, sigma);
                    let aligned = Place { cx: w as f64 / 2.0, cy: h as f64 / 2.0, sx: 1.0, sy: 1.0, rotation: 0.0 };
                    let params = DrawParams { opacity: layer.opacity, blend: layer.blend, ..Default::default() };
                    self.backend.draw(canvas, off, aligned, &params);
                    self.backend.release(off);
                } else {
                    self.draw_layer(doc, canvas, &layer, k, layer.opacity, layer.blend);
                }
                continue;
            };
            let m = st.motion();
            if matches!(layer.kind, LayerKind::Adjustment | LayerKind::Shader) {
                self.draw_layer(doc, canvas, &layer, k, layer.opacity * m.opacity, layer.blend);
            } else {
                // Draw the layer on its own, then mask, move and blur it as the transition says.
                let off = self.backend.create(w, h, [0, 0, 0, 0]);
                self.draw_layer(doc, off, &layer, k, 1.0, Blend::Normal);
                if blurred {
                    self.backend.blur(off, sigma);
                }
                transition_layer(&mut *self.backend, canvas, off, &st, layer.opacity, layer.blend);
                self.backend.release(off);
            }
            if let Some((id, params, amount)) = st.post_effect() {
                self.backend.effect(canvas, id, &params, amount, layer.rel_s);
            }
        }
    }

    /// The frame of a nested timeline at its time `child_us`, `out_h` pixels high in the timeline's own aspect
    /// ratio, on a transparent canvas: the whole timeline for a nest, or only the `angle` member's track for a
    /// multicam program item. Cached per child timeline, time, size and subtree revision (design D3). `None` past the
    /// nesting depth limit.
    pub fn nested_frame(
        &mut self,
        doc: &Document,
        timeline: &str,
        child_us: Micros,
        angle: Option<&str>,
        out_h: u32,
    ) -> Option<Arc<Rgba>> {
        if self.nests.depth >= ove_core::schema::MAX_NEST_DEPTH || doc.timeline(timeline).is_none() {
            return None;
        }
        let aspect = doc.timeline_aspect(timeline);
        let size = canvas_size(&aspect, out_h);
        let key = crate::nest::NestKey {
            timeline: timeline.to_string(),
            angle: angle.map(str::to_string),
            child_us,
            size,
            subtree: self.nests.subtree(doc, timeline),
        };
        if let Some(f) = self.nests.get(&key) {
            return Some(f);
        }
        let (_, ref_h) = reference_size(&aspect);
        let k = size.1 as f64 / ref_h as f64;
        let layers = match angle {
            Some(a) => crate::eval::layers_on_track(doc, a, child_us),
            None => crate::eval::layers_at_timeline(doc, timeline, child_us),
        };
        let canvas = self.backend.create(size.0, size.1, [0, 0, 0, 0]);
        self.nests.depth += 1;
        self.draw_layers(doc, canvas, layers, k);
        self.nests.depth -= 1;
        let frame = Arc::new(self.backend.read(canvas));
        self.backend.release(canvas);
        self.nests.put(key, frame.clone());
        Some(frame)
    }
}

/// Where a video or image layer's `fw`×`fh` frame goes on a `w`×`h` canvas (`k` canvas pixels per reference
/// pixel): its placement and its crop (percent of the source per side). Shared by drawing and the key colour sampler.
pub fn media_placement(layer: &Layer, fw: u32, fh: u32, w: u32, h: u32, k: f64) -> (Place, [f32; 4]) {
    let x = &layer.xform;
    let flip = if x.flip_x { -1.0 } else { 1.0 };
    let (area_x, area_y, area_w, area_h) = match layer.slot {
        Some(s) => (s[0] as f64 * w as f64, s[1] as f64 * h as f64, s[2] as f64 * w as f64, s[3] as f64 * h as f64),
        None => (0.0, 0.0, w as f64, h as f64),
    };
    let centre = (area_x + area_w / 2.0 + x.x * k, area_y + area_h / 2.0 + x.y * k);
    let (s, crop) = match layer.slot {
        Some(_) => {
            let (s, c) = layouts::cover(fw as f64, fh as f64, area_w, area_h, x.scale);
            (s, [0, 1, 2, 3].map(|i| c[i].max(layer.crop[i])))
        }
        None => {
            let base = match layer.placement {
                Placement::FillHeight => h as f64 / fh as f64,
                Placement::Fit => (w as f64 / fw as f64).min(h as f64 / fh as f64),
            };
            (base * x.scale, layer.crop)
        }
    };
    (Place { cx: centre.0, cy: centre.1, sx: s * flip, sy: s, rotation: x.rotation }, crop)
}

/// Composites a transitioning layer drawn alone on `off` (canvas-sized) onto `canvas`: its reveal mask, then the
/// transition's motion (offset, scale, opacity, zoom blur). The post effect is the caller's.
pub fn transition_layer(
    backend: &mut dyn Backend,
    canvas: Tex,
    off: Tex,
    st: &crate::transitions::TransState,
    opacity: f32,
    blend: Blend,
) {
    let (w, h) = backend.size(canvas);
    let m = st.motion();
    backend.transition_mask(off, st);
    if m.blur > 0.5 {
        let p = serde_json::json!({ "intensity": m.blur });
        backend.effect(off, "zoom-blur", p.as_object().unwrap_or(&Map::new()), 1.0, 0.0);
    }
    let place = Place {
        cx: w as f64 * (0.5 + m.dx as f64),
        cy: h as f64 * (0.5 + m.dy as f64),
        sx: m.scale as f64,
        sy: m.scale as f64,
        rotation: 0.0,
    };
    let params = DrawParams { opacity: opacity * m.opacity, blend, ..Default::default() };
    backend.draw(canvas, off, place, &params);
}

/// Runs a layer's effect stack (`effects` field) on the backend, in order, with keyframed parameters at the layer's
/// time; disabled entries are skipped.
pub fn effect_stack(backend: &mut dyn Backend, t: Tex, effects: &Value, layer: &Layer) {
    for (id, values, amount) in effects::stack_entries_at(effects, layer.fields.get("keyframeTracks"), layer.rel_us) {
        backend.effect(t, id, &values, amount, layer.rel_s);
    }
}
