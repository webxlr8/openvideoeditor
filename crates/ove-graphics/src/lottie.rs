//! Lottie frames rendered from the vector source (add-viewer-interaction-and-text-fills, design D9).
//!
//! ThorVG's software rasteriser, reached through dotlottie-rs, draws one requested frame into an RGBA buffer at the
//! output size, so an animation is sharp at any scale. Lottie JSON and `.lottie` archives are read. A loaded animation
//! stays on its thread (keyed by its content, colour slots and size) so the next frame does not parse it again;
//! nothing touches the disk. ThorVG runs without worker threads, so a frame renders the same every time.

use std::cell::RefCell;
use std::collections::hash_map::DefaultHasher;
use std::ffi::CString;
use std::hash::{Hash, Hasher};
use std::sync::{Mutex, MutexGuard, PoisonError};

use dotlottie_rs::{ColorSlot, ColorSpace, DotLottieManager, Player};
use serde_json::Value;

/// Why a Lottie animation could not be read or a frame rendered.
#[derive(Debug, thiserror::Error)]
pub enum LottieError {
    #[error("the Lottie output size {width}x{height} is empty or too large")]
    Size { width: u32, height: u32 },
    #[error("the file is not a Lottie animation (not Lottie JSON and not a .lottie archive)")]
    NotLottie,
    #[error("the Lottie animation could not be loaded: {0}")]
    Load(String),
    #[error("the Lottie frame could not be rendered: {0:?}")]
    Render(dotlottie_rs::player::Error),
}

/// A loaded animation's size and timing.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct LottieInfo {
    /// Frame count (the animation's `op - ip`).
    pub total_frames: f32,
    /// Duration in seconds.
    pub duration: f32,
    /// The animation's own size in pixels.
    pub width: f32,
    pub height: f32,
}

/// One ThorVG call at a time, across all threads. ThorVG's engine set-up and teardown are not safe to run on two
/// threads at once: two players made in parallel crashed the process with an access violation on Windows (about 1 run
/// in 8). Every load, frame move, render and player drop holds this lock.
static ENGINE: Mutex<()> = Mutex::new(());

fn engine() -> MutexGuard<'static, ()> {
    ENGINE.lock().unwrap_or_else(PoisonError::into_inner)
}

impl LottieInfo {
    /// Frames per second.
    pub fn fps(&self) -> f32 {
        if self.duration > 0.0 { self.total_frames / self.duration } else { 30.0 }
    }
}

/// True for a `.lottie` archive (a zip file), false for Lottie JSON.
pub fn is_archive(bytes: &[u8]) -> bool {
    bytes.starts_with(b"PK\x03\x04")
}

/// The animation JSON of Lottie bytes (the active animation of a `.lottie` archive).
pub fn animation_json(bytes: &[u8]) -> Result<String, LottieError> {
    if is_archive(bytes) {
        let m = DotLottieManager::new(bytes).map_err(|e| LottieError::Load(format!("{e:?}")))?;
        return m.get_active_animation().map_err(|e| LottieError::Load(format!("{e:?}")));
    }
    let text = std::str::from_utf8(bytes).map_err(|_| LottieError::NotLottie)?;
    Ok(text.to_string())
}

/// Checks that `bytes` is a Lottie animation and returns its size and timing.
pub fn probe(bytes: &[u8]) -> Result<LottieInfo, LottieError> {
    let json = animation_json(bytes)?;
    let v: Value = serde_json::from_str(&json).map_err(|_| LottieError::NotLottie)?;
    // The fields every Lottie animation has.
    let num = |k: &str| v.get(k).and_then(Value::as_f64);
    if num("w").is_none() || num("h").is_none() || num("op").is_none() || !v.get("layers").is_some_and(Value::is_array)
    {
        return Err(LottieError::NotLottie);
    }
    with_player(bytes, &[], 16, 16, |l| {
        let p = l.player()?;
        Ok(LottieInfo {
            total_frames: p.total_frames(),
            // dotlottie-rs reports the duration in milliseconds.
            duration: p.duration() / 1000.0,
            width: p.animation_size().first().copied().unwrap_or(0.0),
            height: p.animation_size().get(1).copied().unwrap_or(0.0),
        })
    })
}

/// Features of the animation the renderer does not draw, in plain words (empty: everything is supported). The rest of
/// the animation still renders.
pub fn unsupported(bytes: &[u8]) -> Vec<String> {
    let Ok(json) = animation_json(bytes) else { return Vec::new() };
    let Ok(v) = serde_json::from_str::<Value>(&json) else { return Vec::new() };
    let mut found = std::collections::BTreeSet::new();
    scan(&v, &mut found);
    found.into_iter().map(str::to_string).collect()
}

fn scan(v: &Value, found: &mut std::collections::BTreeSet<&'static str>) {
    match v {
        Value::Object(o) => {
            // An animated property with an expression: {"a": …, "k": …, "x": "<script>"}.
            if o.contains_key("k") && o.get("x").is_some_and(Value::is_string) {
                found.insert("expressions");
            }
            if o.get("ddd").and_then(Value::as_i64) == Some(1) {
                found.insert("3D layers");
            }
            // Layer type 13 is a camera.
            if o.get("ty").and_then(Value::as_i64) == Some(13) {
                found.insert("cameras");
            }
            // An image asset that is a file next to the animation rather than embedded data.
            if let (Some(p), Some(u)) = (o.get("p").and_then(Value::as_str), o.get("u").and_then(Value::as_str))
                && o.contains_key("w")
                && !p.starts_with("data:")
                && o.get("e").and_then(Value::as_i64) != Some(1)
                && !u.is_empty()
            {
                found.insert("external images");
            }
            for x in o.values() {
                scan(x, found);
            }
        }
        Value::Array(a) => a.iter().for_each(|x| scan(x, found)),
        _ => {}
    }
}

/// A Lottie file to import: its bytes, info and unsupported features, or a message saying why it is refused (for the
/// person: the file name and what is wrong).
pub fn read_file(path: &std::path::Path) -> Result<(Vec<u8>, LottieInfo, Vec<String>), String> {
    let name = path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
    let bytes = std::fs::read(path).map_err(|e| format!("“{name}” can't be read: {e}."))?;
    let info = probe(&bytes).map_err(|e| format!("“{name}” can't be imported: {e}."))?;
    if info.total_frames < 1.0 || info.width < 1.0 || info.height < 1.0 {
        return Err(format!("“{name}” can't be imported: the Lottie animation has no frames or no size."));
    }
    let warnings = unsupported(&bytes);
    Ok((bytes, info, warnings))
}

/// The media record's `data` of an imported Lottie file: type `lottie`, file name, duration (seconds), size, frame
/// rate, and the features the renderer does not draw (`unsupported`, when there are any).
pub fn media_data(file_name: &str, info: &LottieInfo, unsupported: &[String]) -> serde_json::Map<String, Value> {
    let mut d = serde_json::Map::new();
    let round = |v: f64, k: f64| (v * k).round() / k;
    d.insert("type".into(), "lottie".into());
    d.insert("fileName".into(), file_name.into());
    d.insert("duration".into(), serde_json::json!(round(info.duration as f64, 1e6)));
    d.insert("width".into(), serde_json::json!(info.width.round() as u32));
    d.insert("height".into(), serde_json::json!(info.height.round() as u32));
    d.insert("frameRate".into(), serde_json::json!(round(info.fps() as f64, 1e3)));
    if !unsupported.is_empty() {
        d.insert("unsupported".into(), serde_json::json!(unsupported));
    }
    d
}

/// File extensions read as Lottie.
pub const EXTENSIONS: [&str; 2] = ["json", "lottie"];

/// A loaded animation kept for the next frame. The player draws into `buffer`, and ThorVG keeps a pointer to it, so the
/// player is dropped first (in `Drop`, under the engine lock) and the buffer after it.
struct Loaded {
    key: u64,
    /// Always `Some` until `Drop` takes it.
    player: Option<Player>,
    buffer: Box<[u32]>,
    width: u32,
    height: u32,
}

impl Loaded {
    fn player(&mut self) -> Result<&mut Player, LottieError> {
        // Only `Drop` takes the player, so a kept animation always has one.
        self.player.as_mut().ok_or_else(|| LottieError::Load("the player was torn down".into()))
    }
}

impl Drop for Loaded {
    /// Tears the player down under the engine lock. Never drop a `Loaded` while the lock is held: the lock is not
    /// re-entrant, so that would deadlock (`with_player` drops evicted entries after it releases the lock).
    fn drop(&mut self) {
        let _engine = engine();
        drop(self.player.take());
    }
}

thread_local! {
    static LOADED: RefCell<Vec<Loaded>> = const { RefCell::new(Vec::new()) };
}

/// Animations kept per thread.
const KEEP: usize = 8;

fn key_of(bytes: &[u8], slots: &[(String, [u8; 3])]) -> u64 {
    let mut h = DefaultHasher::new();
    bytes.hash(&mut h);
    slots.hash(&mut h);
    h.finish()
}

/// Loads a player. The caller holds the engine lock; a player that fails part-way is dropped here, under that lock.
fn load(bytes: &[u8], slots: &[(String, [u8; 3])], width: u32, height: u32, key: u64) -> Result<Loaded, LottieError> {
    let mut buffer = vec![0u32; (width as usize) * (height as usize)].into_boxed_slice();
    let mut player = Player::with_threads(0);
    player.set_autoplay(false);
    player.set_sw_target(&mut buffer, width, width, height, ColorSpace::ABGR8888S).map_err(LottieError::Render)?;
    if is_archive(bytes) {
        player.load_dotlottie_data(bytes).map_err(|e| LottieError::Load(format!("{e:?}")))?;
    } else {
        let data = CString::new(bytes).map_err(|_| LottieError::NotLottie)?;
        player.load_animation_data(&data).map_err(|e| LottieError::Load(format!("{e:?}")))?;
    }
    for (id, [r, g, b]) in slots {
        // A slot the animation does not have is ignored.
        let _ = player.set_color_slot(id, ColorSlot::new([*r as f32 / 255.0, *g as f32 / 255.0, *b as f32 / 255.0]));
    }
    Ok(Loaded { key, player: Some(player), buffer, width, height })
}

/// Runs `f` on the thread's loaded animation for these bytes, slots and size (loading it when needed). The engine
/// lock is held for the load and for `f`; an animation evicted from the thread's cache is dropped after the lock is
/// released, because its `Drop` takes the lock again.
fn with_player<T>(
    bytes: &[u8],
    slots: &[(String, [u8; 3])],
    width: u32,
    height: u32,
    f: impl FnOnce(&mut Loaded) -> Result<T, LottieError>,
) -> Result<T, LottieError> {
    let key = key_of(bytes, slots);
    // Declared before the lock guard, so it is dropped after the guard (also when `f` panics).
    let mut evicted: Option<Loaded> = None;
    let result = LOADED.with(|cell| {
        let _engine = engine();
        let mut list = cell.borrow_mut();
        let found = list.iter().position(|l| l.key == key && l.width == width && l.height == height);
        let i = match found {
            Some(i) => i,
            None => {
                let l = load(bytes, slots, width, height, key)?;
                if list.len() >= KEEP {
                    evicted = Some(list.remove(0));
                }
                list.push(l);
                list.len() - 1
            }
        };
        f(&mut list[i])
    });
    drop(evicted);
    result
}

/// Renders frame `frame` (clamped to the animation) at `width`×`height` with colour slot overrides `slots`, returning
/// straight (not premultiplied) RGBA8 and the animation's info.
pub fn render_frame(
    bytes: &[u8],
    frame: f32,
    width: u32,
    height: u32,
    slots: &[(String, [u8; 3])],
) -> Result<(Vec<u8>, LottieInfo), LottieError> {
    const MAX_SIDE: u32 = 16_384;
    if width == 0 || height == 0 || width > MAX_SIDE || height > MAX_SIDE {
        return Err(LottieError::Size { width, height });
    }
    with_player(bytes, slots, width, height, |loaded| {
        let player = loaded.player()?;
        let size = player.animation_size();
        let info = LottieInfo {
            total_frames: player.total_frames(),
            // dotlottie-rs reports the duration in milliseconds.
            duration: player.duration() / 1000.0,
            width: size.first().copied().unwrap_or(0.0),
            height: size.get(1).copied().unwrap_or(0.0),
        };
        let last = (info.total_frames - 1.0).max(0.0);
        let frame = frame.clamp(0.0, last);
        // ThorVG refuses to "move" to the frame it is on; the buffer then already holds that frame.
        match player.set_frame(frame) {
            Ok(()) => player.render().map_err(LottieError::Render)?,
            // Colour slots set since that frame was drawn still need a render (an unchanged player refuses one).
            Err(_) if player.current_frame() == frame => {
                let _ = player.render();
            }
            Err(error) => return Err(LottieError::Render(error)),
        }
        // ABGR8888 is little-endian 0xAABBGGRR: R, G, B, A in memory order.
        let rgba = loaded.buffer.iter().flat_map(|px| px.to_le_bytes()).collect();
        Ok((rgba, info))
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A 100x100, 30-frame animation: a red square at the centre that slides 40 px to the right. The fill is colour
    /// slot `fill`.
    const SLIDE: &str = r#"{"v":"5.7.0","fr":30,"ip":0,"op":30,"w":100,"h":100,"layers":[
        {"ty":4,"ind":1,"ip":0,"op":30,"st":0,"ks":{
            "o":{"a":0,"k":100},"r":{"a":0,"k":0},"s":{"a":0,"k":[100,100]},"a":{"a":0,"k":[0,0]},
            "p":{"a":1,"k":[{"t":0,"s":[30,50],"i":{"x":[1],"y":[1]},"o":{"x":[0],"y":[0]}},{"t":29,"s":[70,50]}]}},
         "shapes":[{"ty":"gr","it":[
            {"ty":"rc","p":{"a":0,"k":[0,0]},"s":{"a":0,"k":[20,20]},"r":{"a":0,"k":0}},
            {"ty":"fl","c":{"a":0,"k":[1,0,0,1],"sid":"fill"},"o":{"a":0,"k":100}},
            {"ty":"tr","p":{"a":0,"k":[0,0]},"a":{"a":0,"k":[0,0]},"s":{"a":0,"k":[100,100]},"r":{"a":0,"k":0},"o":{"a":0,"k":100}}]}]}],
        "slots":{"fill":{"p":{"a":0,"k":[1,0,0,1]}}}}"#;

    fn pixel(rgba: &[u8], width: u32, x: u32, y: u32) -> [u8; 4] {
        let i = ((y * width + x) * 4) as usize;
        [rgba[i], rgba[i + 1], rgba[i + 2], rgba[i + 3]]
    }

    #[test]
    fn probes_size_and_timing() {
        let info = probe(SLIDE.as_bytes()).unwrap();
        assert_eq!((info.total_frames, info.width, info.height), (30.0, 100.0, 100.0));
        assert!((info.duration - 1.0).abs() < 1e-3 && (info.fps() - 30.0).abs() < 1e-3, "{info:?}");
        assert!(matches!(probe(b"{\"v\":"), Err(LottieError::NotLottie)));
        assert!(matches!(probe(b"{\"name\": \"not an animation\"}"), Err(LottieError::NotLottie)));
        assert!(matches!(probe(&[0xff, 0xfe, 0x00]), Err(LottieError::NotLottie)));
    }

    #[test]
    fn renders_the_requested_frame() {
        let (first, _) = render_frame(SLIDE.as_bytes(), 0.0, 100, 100, &[]).unwrap();
        assert_eq!(pixel(&first, 100, 30, 50), [255, 0, 0, 255]);
        assert_eq!(pixel(&first, 100, 70, 50)[3], 0);
        let (last, _) = render_frame(SLIDE.as_bytes(), 29.0, 100, 100, &[]).unwrap();
        assert_eq!(pixel(&last, 100, 70, 50), [255, 0, 0, 255]);
        assert_eq!(pixel(&last, 100, 30, 50)[3], 0);
        // Back to the first frame on the same (kept) player.
        let (again, _) = render_frame(SLIDE.as_bytes(), 0.0, 100, 100, &[]).unwrap();
        assert!(again == first);
    }

    #[test]
    fn scales_to_the_output_size_from_the_vector_source() {
        // Drawn at 4x, the square's edge is still a hard step: no pixel between the square and the background.
        let (big, _) = render_frame(SLIDE.as_bytes(), 0.0, 400, 400, &[]).unwrap();
        assert_eq!(pixel(&big, 400, 120, 200), [255, 0, 0, 255]);
        assert_eq!(pixel(&big, 400, 159, 200), [255, 0, 0, 255]);
        assert_eq!(pixel(&big, 400, 160, 200)[3], 0);
    }

    #[test]
    fn repeat_renders_are_byte_identical() {
        let (a, _) = render_frame(SLIDE.as_bytes(), 12.5, 256, 256, &[]).unwrap();
        let (b, _) = render_frame(SLIDE.as_bytes(), 3.0, 256, 256, &[]).unwrap();
        let (c, _) = render_frame(SLIDE.as_bytes(), 12.5, 256, 256, &[]).unwrap();
        assert!(a == c && a != b);
    }

    #[test]
    fn colour_slots_override_the_fill() {
        let slots = vec![("fill".to_string(), [0, 0, 255])];
        let (blue, _) = render_frame(SLIDE.as_bytes(), 0.0, 100, 100, &slots).unwrap();
        assert_eq!(pixel(&blue, 100, 30, 50), [0, 0, 255, 255]);
        let (red, _) = render_frame(SLIDE.as_bytes(), 0.0, 100, 100, &[]).unwrap();
        assert_eq!(pixel(&red, 100, 30, 50), [255, 0, 0, 255]);
    }

    #[test]
    fn unsupported_features_are_named() {
        assert!(unsupported(SLIDE.as_bytes()).is_empty());
        let with = SLIDE.replacen(r#""r":{"a":0,"k":0}"#, r#""r":{"a":0,"k":0,"x":"time * 90"}"#, 1);
        assert_eq!(unsupported(with.as_bytes()), vec!["expressions".to_string()]);
        // It still renders.
        assert!(render_frame(with.as_bytes(), 0.0, 100, 100, &[]).is_ok());
    }

    #[test]
    fn corrupt_data_is_refused() {
        assert!(render_frame(b"{\"v\":", 0.0, 64, 64, &[]).is_err());
        assert!(matches!(render_frame(SLIDE.as_bytes(), 0.0, 0, 64, &[]), Err(LottieError::Size { .. })));
    }

    /// Eight threads render different animations at once. Each thread loads more animations than it keeps, so evicted
    /// players are torn down while other threads render, and each thread's kept players are torn down when it ends.
    /// Without the engine lock this crashed the process on Windows.
    #[test]
    fn parallel_renders_of_different_animations_do_not_crash() {
        std::thread::scope(|s| {
            for t in 0..8u32 {
                s.spawn(move || {
                    for round in 0..3u32 {
                        for a in 0..(KEEP as u32 + 2) {
                            // A different fill colour per thread and animation: a different animation and cache key.
                            let green = (t * 16 + a) as u8;
                            let json = SLIDE.replace("[1,0,0,1]", &format!("[0,{},1,1]", green as f32 / 255.0));
                            let size = 64 + 8 * (a % 3);
                            let frame = ((round * 7 + a) % 30) as f32;
                            let (rgba, info) = render_frame(json.as_bytes(), frame, size, size, &[]).unwrap();
                            assert_eq!(info.total_frames, 30.0);
                            assert_eq!(rgba.len(), (size * size * 4) as usize);
                            // The square's centre slides from x = 30 to x = 70 (of 100) over frames 0 to 29.
                            let x = ((30.0 + 40.0 * frame / 29.0) * size as f32 / 100.0).round() as u32;
                            let [r, g, b, alpha] = pixel(&rgba, size, x, size / 2);
                            assert_eq!((r, b, alpha), (0, 255, 255), "thread {t}, animation {a}, frame {frame}");
                            assert!(g.abs_diff(green) <= 1, "thread {t}, animation {a}: green {g}, expected {green}");
                        }
                    }
                });
            }
        });
    }
}
