//! The two-up viewer (add-edit-planners-and-links 5.3): while a slip, slide or roll is dragged, the viewer shows the
//! two frames at the affected edit points side by side. Each pointer move asks for the frames of the planned edit;
//! the frames come from the frame-grab path (`ove_analyze::video::Grabber`, kept open per file so a drag decodes on
//! instead of seeking), from the proxy when the project uses proxies. The latest request wins: a request that a newer
//! one has overtaken stops before its next decode and answers `stale`.

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Mutex, OnceLock};
use std::time::Instant;

use base64::Engine;
use ove_analyze::video::Grabber;
use ove_core::time::Micros;
use ove_core::{Document, Item};
use serde::{Deserialize, Serialize};
use specta::Type;
use tauri::{AppHandle, Manager};

use crate::AppState;
use crate::error::{AppError, AppResult, ErrorCode};
use crate::projects::lock;

/// Open grabbers kept between requests: the two sides of one drag, plus room for a neighbour.
const KEEP: usize = 4;
/// Widest frame a side asks for.
const MAX_WIDTH: u32 = 960;

/// One side of the two-up view.
#[derive(Debug, Clone, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct TwoUpFrame {
    /// The item whose frame this is.
    pub item: String,
    /// Source time of the frame, seconds.
    pub source: f64,
    /// PNG data URL; absent when the item has no picture to grab.
    pub url: Option<String>,
}

/// The frames of a planned slip, slide or roll.
#[derive(Debug, Clone, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct TwoUpView {
    /// The request number it answers.
    pub seq: f64,
    /// A newer request overtook this one: nothing was decoded for it.
    pub stale: bool,
    /// Outgoing side: the slipped item's first frame, or the last frame before the edit point.
    pub left: Option<TwoUpFrame>,
    /// Incoming side: the slipped item's last frame, or the first frame after the edit point.
    pub right: Option<TwoUpFrame>,
    /// Time spent in the core for this answer, milliseconds.
    pub ms: f64,
}

fn latest() -> &'static AtomicU64 {
    static LATEST: AtomicU64 = AtomicU64::new(0);
    &LATEST
}

fn grabbers() -> &'static Mutex<Vec<Grabber>> {
    static G: OnceLock<Mutex<Vec<Grabber>>> = OnceLock::new();
    G.get_or_init(Default::default)
}

fn bad(msg: impl Into<String>) -> AppError {
    AppError::new(ErrorCode::InvalidArgument, msg)
}

/// Frames for a slip, slide or roll request (the `ove-edit` request JSON the drag would apply), each side at most
/// `width` pixels wide. `seq` numbers the requests of a drag; a lower number than the latest seen answers `stale`.
#[tauri::command]
#[specta::specta]
pub async fn two_up(app: AppHandle, request: String, seq: f64, width: u32) -> AppResult<TwoUpView> {
    let req: ove_edit::Request =
        serde_json::from_str(&request).map_err(|e| bad(format!("the edit request is not valid: {e}")))?;
    latest().fetch_max(seq as u64, Ordering::SeqCst);
    crate::worker::blocking("two_up", move || {
        let t0 = Instant::now();
        let (doc, bundle) = {
            let state = app.state::<AppState>();
            let g = lock(&state.projects.open)?;
            let p = g.as_ref().ok_or_else(|| bad("No project is open."))?;
            (p.doc().clone(), p.bundle().to_path_buf())
        };
        let view = frames(&doc, &bundle, &req, seq, width.clamp(64, MAX_WIDTH))?;
        Ok(TwoUpView { ms: t0.elapsed().as_secs_f64() * 1000.0, ..view })
    })
    .await
}

fn stale(seq: f64) -> bool {
    (seq as u64) < latest().load(Ordering::SeqCst)
}

/// The two edit-point items and timeline times of a planned request (in the planned document).
pub fn edit_points(doc: &Document, req: &ove_edit::Request) -> AppResult<(Document, [(String, Micros); 2])> {
    let plan = ove_edit::plan_with(doc, req, &mut crate::edits::new_item_id)
        .map_err(|r| AppError::new(ErrorCode::InvalidArgument, r.message))?;
    let after = plan.result;
    let frame = (1_000_000.0 / after.fps()).round() as Micros;
    let get = |id: &str| after.item(id).cloned().ok_or_else(|| bad(format!("{id} is not on the timeline")));
    let first = |i: &Item| (i.id.clone(), i.start);
    let last = |i: &Item| (i.id.clone(), (i.end - frame).max(i.start));
    let points = match req {
        ove_edit::Request::Slip { item, .. } => {
            let i = get(item)?;
            [first(&i), last(&i)]
        }
        ove_edit::Request::Slide { item, .. } => {
            // The neighbours' frames at the item's new edges; the item's own edge where it has no neighbour.
            let i = get(item)?;
            let on_track: Vec<&Item> = after.items_on_track(&i.track_id).into_iter().filter(|o| o.id != i.id).collect();
            let before = on_track.iter().filter(|o| o.end <= i.start).max_by_key(|o| o.end);
            let next = on_track.iter().filter(|o| o.start >= i.end).min_by_key(|o| o.start);
            [before.map_or_else(|| first(&i), |o| last(o)), next.map_or_else(|| last(&i), |o| first(o))]
        }
        ove_edit::Request::Roll { left, right, .. } => [last(&get(left)?), first(&get(right)?)],
        _ => return Err(bad("The two-up view shows slips, slides and rolls.")),
    };
    Ok((after, points))
}

fn frames(doc: &Document, bundle: &Path, req: &ove_edit::Request, seq: f64, width: u32) -> AppResult<TwoUpView> {
    let none = TwoUpView { seq, stale: true, left: None, right: None, ms: 0.0 };
    if stale(seq) {
        return Ok(none);
    }
    let (after, points) = edit_points(doc, req)?;
    let mut sides = Vec::with_capacity(2);
    for (id, at) in points {
        if stale(seq) {
            return Ok(none);
        }
        let Some(item) = after.item(&id) else { continue };
        let source = ove_render::eval::source_time(item, at);
        let url = file_of(&after, bundle, item).and_then(|path| grab_url(&path, source as f64 / 1e6, width, seq));
        if stale(seq) {
            return Ok(none);
        }
        sides.push(TwoUpFrame { item: id, source: source as f64 / 1e6, url });
    }
    let mut sides = sides.into_iter();
    Ok(TwoUpView { seq, stale: false, left: sides.next(), right: sides.next(), ms: 0.0 })
}

/// The file a video item's frames are grabbed from: its proxy when the project uses proxies, else the original.
fn file_of(doc: &Document, bundle: &Path, item: &Item) -> Option<PathBuf> {
    let e = doc.registry.get(item.media_id()?)?;
    let original = ove_store::media::resolve_media_path(bundle, &e.native_path);
    Some(match e.fields.get("contentId").and_then(|c| c.as_str()) {
        Some(cid) => crate::proxies::derivative_source(bundle, doc, cid, original),
        None => original,
    })
}

/// A PNG data URL of the frame of `path` at `at` seconds, through a kept grabber. Nothing is decoded when request
/// `seq` went stale while it waited for the grabbers.
fn grab_url(path: &Path, at: f64, width: u32, seq: f64) -> Option<String> {
    let mut list = grabbers().lock().unwrap_or_else(|e| e.into_inner());
    if stale(seq) {
        return None;
    }
    let i = match list.iter().position(|g| g.path() == path && g.width() == width) {
        Some(i) => i,
        None => {
            let g = Grabber::open(path, width).ok()?;
            if list.len() >= KEEP {
                list.remove(0);
            }
            list.push(g);
            list.len() - 1
        }
    };
    // Most recently used last.
    let mut g = list.remove(i);
    let img = g.grab(at);
    list.push(g);
    drop(list);
    let img = img.ok()?;
    png_data_url(img.width, img.height, &img.rgba)
}

fn png_data_url(w: u32, h: u32, rgba: &[u8]) -> Option<String> {
    let mut out = Vec::new();
    {
        let mut enc = png::Encoder::new(&mut out, w, h);
        enc.set_color(png::ColorType::Rgba);
        enc.set_depth(png::BitDepth::Eight);
        // Speed over size: the image lives for one pointer move.
        enc.set_compression(png::Compression::Fast);
        enc.write_header().ok()?.write_image_data(rgba).ok()?;
    }
    Some(format!("data:image/png;base64,{}", base64::engine::general_purpose::STANDARD.encode(out)))
}

#[cfg(test)]
mod tests {
    use ove_core::ops::{Op, apply_batch};
    use serde_json::json;

    use super::*;

    const S: Micros = 1_000_000;

    /// Track `v` at 25 fps: `a` [0, 2 s) and `b` [2, 4 s) touching, `c` [5, 6 s) after a gap; all from media `m`
    /// (`path`, 10 s long), in points 1 s, 3 s and 0 s.
    fn doc(path: &str) -> Document {
        let ops = vec![
            Op::UpdateProject { set: json!({"fps": 25}).as_object().unwrap().clone(), unset: vec![] },
            Op::AddTrack { track: json!({"id": "v", "name": "V", "order": 0, "type": "video"}) },
            Op::AddMedia {
                media: json!({"id": "m", "data": {"type": "video", "fileName": "clip.mp4", "duration": 10}}),
                entry: Some(json!({"mediaId": "m", "nativePath": path, "ownedByBundle": false})),
            },
            Op::AddItem {
                item: json!({"id": "a", "trackId": "v", "type": "video", "startTime": 0, "endTime": 2, "mediaItemId": "m", "trimStart": 1}),
            },
            Op::AddItem {
                item: json!({"id": "b", "trackId": "v", "type": "video", "startTime": 2, "endTime": 4, "mediaItemId": "m", "trimStart": 3}),
            },
            Op::AddItem {
                item: json!({"id": "c", "trackId": "v", "type": "video", "startTime": 5, "endTime": 6, "mediaItemId": "m", "trimStart": 0}),
            },
        ];
        apply_batch(&Document::new("p", "Two-up", 1), &ops).unwrap().doc
    }

    fn req(v: serde_json::Value) -> ove_edit::Request {
        serde_json::from_value(v).unwrap()
    }

    fn sources(doc: &Document, r: &ove_edit::Request) -> Vec<(String, Micros)> {
        let (after, points) = edit_points(doc, r).unwrap();
        points
            .iter()
            .map(|(id, at)| (id.clone(), ove_render::eval::source_time(after.item(id).unwrap(), *at)))
            .collect()
    }

    #[test]
    fn edit_points_of_slip_slide_and_roll() {
        let d = doc("/x/clip.mp4");
        let frame = 40_000;
        // Slip `a` 12 frames (0.48 s) later in the source: its new first and last frames.
        let s = sources(&d, &req(json!({"op": "slip", "item": "a", "delta": 0.48})));
        assert_eq!(s, vec![("a".into(), S + 480_000), ("a".into(), 3 * S + 480_000 - frame)]);
        // Roll the a|b edit point to 2.4 s: a's new last frame and b's new first frame.
        let s = sources(&d, &req(json!({"op": "roll", "left": "a", "right": "b", "to": 2.4})));
        assert_eq!(s, vec![("a".into(), 3 * S + 2 * S / 5 - frame), ("b".into(), 3 * S + 2 * S / 5)]);
        // Slide `b` 0.4 s later: `a` grows to 2.4 s, `b` sits at [2.4, 4.4); the right side is `b`'s own last frame
        // because nothing touches its end.
        let s = sources(&d, &req(json!({"op": "slide", "item": "b", "delta": 0.4})));
        assert_eq!(s[0], ("a".into(), 3 * S + 2 * S / 5 - frame));
        assert_eq!(s[1].0, "c", "the next item after the slid one");
        // Other verbs are not shown two-up.
        assert!(edit_points(&d, &req(json!({"op": "split", "items": ["a"], "at": 1}))).is_err());
    }

    #[test]
    fn frames_come_from_the_file_and_a_newer_request_wins() {
        let dir = tempfile::tempdir().unwrap();
        let clip = crate::tasks::testing::long_video(dir.path(), "clip.mp4", 10.0);
        let d = doc(&clip.display().to_string());
        let r = req(json!({"op": "roll", "left": "a", "right": "b", "to": 2.4}));
        let seq = 2e15;
        latest().fetch_max(seq as u64, Ordering::SeqCst);
        let t = Instant::now();
        let v = frames(&d, dir.path(), &r, seq, 320).unwrap();
        let first = t.elapsed();
        assert!(!v.stale);
        let (l, rt) = (v.left.unwrap(), v.right.unwrap());
        assert_eq!((l.item.as_str(), rt.item.as_str()), ("a", "b"));
        assert!((rt.source - 3.4).abs() < 1e-6, "{}", rt.source);
        for url in [l.url.unwrap(), rt.url.unwrap()] {
            assert!(url.starts_with("data:image/png;base64,"), "a picture on each side");
        }
        // The next pointer move: the kept grabbers decode on.
        let r2 = req(json!({"op": "roll", "left": "a", "right": "b", "to": 2.44}));
        let t = Instant::now();
        let v = frames(&d, dir.path(), &r2, seq + 1.0, 320).unwrap();
        eprintln!("two-up frames: first request {first:?}, next {:?}", t.elapsed());
        assert!(v.left.and_then(|f| f.url).is_some());
        // A request that a newer one overtook decodes nothing.
        latest().fetch_max(seq as u64 + 10, Ordering::SeqCst);
        let v = frames(&d, dir.path(), &r2, seq + 2.0, 320).unwrap();
        assert!(v.stale && v.left.is_none() && v.right.is_none());
    }
}
