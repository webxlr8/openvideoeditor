//! Feedback with an optional window screenshot (add-workspace-modes-and-background-access D8, task 6.1).
//!
//! - The screenshot is off by default; the person turns it on in the feedback dialog. It is the web view's own
//!   snapshot (WebView2 `CapturePreview` on Windows), so no OS screen-recording permission is asked and no other app
//!   is captured. On Windows the viewer is a canvas in the web view (the stream backend), so the snapshot already
//!   holds the frame; compositing a native viewer layer is the macOS (`.b`) half.
//! - The video frame is blurred by default (clients' footage), and the person can crop before saving.
//! - "Save report" writes a folder `<config>/feedback/reports/<time>/` with `report.txt` and, when included,
//!   `screenshot.png`. Nothing is sent anywhere; the folder is the person's to share.

use std::path::PathBuf;
use std::sync::Mutex;

use serde::{Deserialize, Serialize};
use specta::Type;
use tauri::{AppHandle, Manager};

use crate::error::{AppError, AppResult, ErrorCode};
use crate::worker::{self, relock};

/// A rectangle in CSS pixels of the window (what the page measures).
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct CssRect {
    pub x: f64,
    pub y: f64,
    pub width: f64,
    pub height: f64,
}

/// How to render the screenshot.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct ShotOptions {
    /// The viewer's rectangle, blurred when `blur_viewer` is on.
    pub viewer: Option<CssRect>,
    pub blur_viewer: bool,
    /// Keep only this part of the window.
    pub crop: Option<CssRect>,
    /// The window's width in CSS pixels when the snapshot was taken (to scale rectangles to image pixels).
    pub css_width: f64,
}

/// A snapshot the dialog took.
#[derive(Debug, Clone, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct ShotInfo {
    pub width: u32,
    pub height: u32,
}

/// An RGBA image.
#[derive(Debug, Clone, PartialEq)]
pub struct Image {
    pub width: u32,
    pub height: u32,
    pub rgba: Vec<u8>,
}

/// The last snapshot, kept until the dialog closes or the next capture.
#[derive(Default)]
pub struct FeedbackShot(Mutex<Option<Image>>);

/// Image pixels of a CSS rectangle, clamped to the image.
fn to_px(r: &CssRect, scale: f64, w: u32, h: u32) -> Option<(u32, u32, u32, u32)> {
    let x0 = (r.x * scale).floor().clamp(0.0, w as f64) as u32;
    let y0 = (r.y * scale).floor().clamp(0.0, h as f64) as u32;
    let x1 = ((r.x + r.width) * scale).ceil().clamp(0.0, w as f64) as u32;
    let y1 = ((r.y + r.height) * scale).ceil().clamp(0.0, h as f64) as u32;
    (x1 > x0 && y1 > y0).then_some((x0, y0, x1 - x0, y1 - y0))
}

/// Blurs a region strongly (three box-blur passes of a radius of 1/12 of the region's longer side, at least 8 px):
/// shapes and colours stay, faces and text do not.
pub fn blur_region(img: &mut Image, (x0, y0, rw, rh): (u32, u32, u32, u32)) {
    let radius = (rw.max(rh) / 12).max(8) as i64;
    let stride = img.width as usize * 4;
    let mut buf: Vec<[f32; 4]> = Vec::with_capacity((rw * rh) as usize);
    for y in y0..y0 + rh {
        for x in x0..x0 + rw {
            let i = y as usize * stride + x as usize * 4;
            let p = &img.rgba[i..i + 4];
            buf.push([p[0] as f32, p[1] as f32, p[2] as f32, p[3] as f32]);
        }
    }
    let (w, h) = (rw as i64, rh as i64);
    let pass = |src: &Vec<[f32; 4]>, horizontal: bool| -> Vec<[f32; 4]> {
        let mut out = vec![[0.0; 4]; src.len()];
        let (outer, inner) = if horizontal { (h, w) } else { (w, h) };
        for o in 0..outer {
            let at = |i: i64| -> usize {
                let i = i.clamp(0, inner - 1);
                (if horizontal { o * w + i } else { i * w + o }) as usize
            };
            let mut sum = [0.0f32; 4];
            for k in -radius..=radius {
                let p = src[at(k)];
                (0..4).for_each(|c| sum[c] += p[c]);
            }
            let n = (2 * radius + 1) as f32;
            for i in 0..inner {
                out[at(i)] = sum.map(|s| s / n);
                let (add, sub) = (src[at(i + radius + 1)], src[at(i - radius)]);
                (0..4).for_each(|c| sum[c] += add[c] - sub[c]);
            }
        }
        out
    };
    for _ in 0..3 {
        buf = pass(&buf, true);
        buf = pass(&buf, false);
    }
    let mut it = buf.into_iter();
    for y in y0..y0 + rh {
        for x in x0..x0 + rw {
            let i = y as usize * stride + x as usize * 4;
            let p = it.next().unwrap_or_default();
            for (dst, v) in img.rgba[i..i + 4].iter_mut().zip(p) {
                *dst = v.round().clamp(0.0, 255.0) as u8;
            }
        }
    }
}

/// The screenshot as it is saved: the viewer blurred (when asked), then cropped.
pub fn render(src: &Image, o: &ShotOptions) -> Image {
    let mut img = src.clone();
    let scale = if o.css_width > 0.0 { img.width as f64 / o.css_width } else { 1.0 };
    if o.blur_viewer
        && let Some(r) = o.viewer.as_ref().and_then(|v| to_px(v, scale, img.width, img.height))
    {
        blur_region(&mut img, r);
    }
    if let Some((x0, y0, w, h)) = o.crop.as_ref().and_then(|c| to_px(c, scale, img.width, img.height)) {
        let stride = img.width as usize * 4;
        let mut rgba = Vec::with_capacity((w * h * 4) as usize);
        for y in y0..y0 + h {
            let start = y as usize * stride + x0 as usize * 4;
            rgba.extend_from_slice(&img.rgba[start..start + w as usize * 4]);
        }
        img = Image { width: w, height: h, rgba };
    }
    img
}

pub fn encode_png(img: &Image) -> AppResult<Vec<u8>> {
    let mut out = Vec::new();
    let mut enc = png::Encoder::new(&mut out, img.width, img.height);
    enc.set_color(png::ColorType::Rgba);
    enc.set_depth(png::BitDepth::Eight);
    let io =
        |e: png::EncodingError| AppError::new(ErrorCode::Internal, format!("Could not encode the screenshot: {e}"));
    let mut w = enc.write_header().map_err(io)?;
    w.write_image_data(&img.rgba).map_err(io)?;
    w.finish().map_err(io)?;
    Ok(out)
}

pub fn decode_png(bytes: &[u8]) -> AppResult<Image> {
    let bad = |e: String| AppError::new(ErrorCode::Internal, format!("The window snapshot could not be read: {e}"));
    let mut dec = png::Decoder::new(std::io::Cursor::new(bytes));
    dec.set_transformations(png::Transformations::EXPAND | png::Transformations::STRIP_16);
    let mut reader = dec.read_info().map_err(|e| bad(e.to_string()))?;
    let mut buf = vec![0; reader.output_buffer_size().ok_or_else(|| bad("too large".into()))?];
    let info = reader.next_frame(&mut buf).map_err(|e| bad(e.to_string()))?;
    buf.truncate(info.buffer_size());
    let rgba = match info.color_type {
        png::ColorType::Rgba => buf,
        png::ColorType::Rgb => buf.chunks_exact(3).flat_map(|p| [p[0], p[1], p[2], 255]).collect(),
        png::ColorType::GrayscaleAlpha => buf.chunks_exact(2).flat_map(|p| [p[0], p[0], p[0], p[1]]).collect(),
        png::ColorType::Grayscale => buf.iter().flat_map(|g| [*g, *g, *g, 255]).collect(),
        png::ColorType::Indexed => return Err(bad("indexed colour".into())),
    };
    Ok(Image { width: info.width, height: info.height, rgba })
}

/// The window's web view as a PNG.
#[cfg(windows)]
fn snapshot(app: &AppHandle) -> AppResult<Vec<u8>> {
    use webview2_com::CapturePreviewCompletedHandler;
    use webview2_com::Microsoft::Web::WebView2::Win32::COREWEBVIEW2_CAPTURE_PREVIEW_IMAGE_FORMAT_PNG;
    use windows::Win32::System::Com::{IStream, STREAM_SEEK_SET};
    use windows::Win32::UI::Shell::SHCreateMemStream;

    let window = app
        .get_webview_window("main")
        .ok_or_else(|| AppError::new(ErrorCode::Unsupported, "Open the window to take a screenshot."))?;
    let (tx, rx) = std::sync::mpsc::channel::<Result<Vec<u8>, String>>();
    let fail = tx.clone();
    let scheduled = window.with_webview(move |wv| {
        let run = || -> windows::core::Result<()> {
            // SAFETY: WebView2 calls on the main thread (with_webview runs there); the stream lives in the closure.
            unsafe {
                let core = wv.controller().CoreWebView2()?;
                let stream: IStream = SHCreateMemStream(None).ok_or_else(windows::core::Error::from_thread)?;
                let out = stream.clone();
                let done = tx.clone();
                let handler = CapturePreviewCompletedHandler::create(Box::new(move |hr| {
                    let read = || -> windows::core::Result<Vec<u8>> {
                        hr?;
                        out.Seek(0, STREAM_SEEK_SET, None)?;
                        let mut bytes = Vec::new();
                        let mut chunk = vec![0u8; 1 << 16];
                        loop {
                            let mut got = 0u32;
                            out.Read(chunk.as_mut_ptr().cast(), chunk.len() as u32, Some(&mut got)).ok()?;
                            if got == 0 {
                                break;
                            }
                            bytes.extend_from_slice(&chunk[..got as usize]);
                        }
                        Ok(bytes)
                    };
                    let _ = done.send(read().map_err(|e| e.to_string()));
                    Ok(())
                }));
                core.CapturePreview(COREWEBVIEW2_CAPTURE_PREVIEW_IMAGE_FORMAT_PNG, &stream, &handler)
            }
        };
        if let Err(e) = run() {
            let _ = fail.send(Err(e.to_string()));
        }
    });
    scheduled.map_err(|e| AppError::new(ErrorCode::Internal, e.to_string()))?;
    match rx.recv_timeout(std::time::Duration::from_secs(10)) {
        Ok(Ok(bytes)) => Ok(bytes),
        Ok(Err(e)) => Err(AppError::new(ErrorCode::Internal, format!("The window snapshot failed: {e}"))),
        Err(_) => Err(AppError::new(ErrorCode::Internal, "The window snapshot did not finish.")),
    }
}

#[cfg(not(windows))]
fn snapshot(_app: &AppHandle) -> AppResult<Vec<u8>> {
    Err(AppError::new(ErrorCode::Unsupported, "Window screenshots come to this system in a later version."))
}

fn shot(app: &AppHandle) -> AppResult<Image> {
    let state = app.state::<FeedbackShot>();
    relock(&state.0).clone().ok_or_else(|| AppError::new(ErrorCode::InvalidArgument, "Take the screenshot first."))
}

/// Takes a snapshot of the window (the dialog hides itself first). Only on the person's action.
#[tauri::command]
#[specta::specta]
pub async fn feedback_capture(app: AppHandle) -> AppResult<ShotInfo> {
    worker::blocking("feedback_capture", move || {
        let img = decode_png(&snapshot(&app)?)?;
        let info = ShotInfo { width: img.width, height: img.height };
        *relock(&app.state::<FeedbackShot>().0) = Some(img);
        Ok(info)
    })
    .await
}

/// The screenshot as it would be saved, as a PNG data URL (for the preview).
#[tauri::command]
#[specta::specta]
pub async fn feedback_preview(app: AppHandle, options: ShotOptions) -> AppResult<String> {
    use base64::Engine;
    worker::blocking("feedback_preview", move || {
        let png = encode_png(&render(&shot(&app)?, &options))?;
        Ok(format!("data:image/png;base64,{}", base64::engine::general_purpose::STANDARD.encode(png)))
    })
    .await
}

fn reports_dir() -> AppResult<PathBuf> {
    ove_tools::session::config_dir()
        .map(|d| d.join("feedback").join("reports"))
        .ok_or_else(|| AppError::new(ErrorCode::Io, "The app has no configuration folder on this computer."))
}

/// Writes the report folder: `report.txt`, and `screenshot.png` when `shot` is given. Returns the folder.
pub fn save_to(root: &std::path::Path, report: &str, png: Option<&[u8]>) -> AppResult<PathBuf> {
    let io = |e: std::io::Error| AppError::new(ErrorCode::Io, format!("Could not save the report: {e}"));
    let stamp = ove_core::Clock::now_ms(&ove_core::SystemClock);
    let mut dir = root.join(format!("report-{stamp}"));
    let mut n = 1;
    while dir.exists() {
        n += 1;
        dir = root.join(format!("report-{stamp}-{n}"));
    }
    std::fs::create_dir_all(&dir).map_err(io)?;
    std::fs::write(dir.join("report.txt"), report).map_err(io)?;
    if let Some(png) = png {
        std::fs::write(dir.join("screenshot.png"), png).map_err(io)?;
    }
    Ok(dir)
}

/// "Save report": the person's action. Writes the folder on this computer and returns its path.
#[tauri::command]
#[specta::specta]
pub async fn feedback_save(app: AppHandle, report: String, screenshot: Option<ShotOptions>) -> AppResult<String> {
    worker::blocking("feedback_save", move || {
        let png = match &screenshot {
            Some(o) => Some(encode_png(&render(&shot(&app)?, o))?),
            None => None,
        };
        let dir = save_to(&reports_dir()?, &report, png.as_deref())?;
        Ok(dir.display().to_string())
    })
    .await
}

/// The dialog closed: the snapshot is dropped.
#[tauri::command]
#[specta::specta]
pub fn feedback_discard(app: AppHandle) -> AppResult<()> {
    *relock(&app.state::<FeedbackShot>().0) = None;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A sharp checkerboard of 4 px squares, 200×100.
    fn checker() -> Image {
        let (w, h) = (200u32, 100u32);
        let rgba = (0..h)
            .flat_map(|y| {
                (0..w).flat_map(move |x| if (x / 4 + y / 4) % 2 == 0 { [255, 255, 255, 255] } else { [0, 0, 0, 255] })
            })
            .collect();
        Image { width: w, height: h, rgba }
    }

    /// How sharp a region is: the mean absolute difference between neighbouring pixels (red channel).
    fn sharpness(img: &Image, x0: u32, y0: u32, w: u32, h: u32) -> f64 {
        let px = |x: u32, y: u32| img.rgba[(y * img.width + x) as usize * 4] as f64;
        let mut sum = 0.0;
        let mut n = 0.0;
        for y in y0..y0 + h {
            for x in x0..x0 + w - 1 {
                sum += (px(x, y) - px(x + 1, y)).abs();
                n += 1.0;
            }
        }
        sum / n
    }

    fn options(blur: bool, crop: Option<CssRect>) -> ShotOptions {
        // The page is 100 CSS px wide on a 200 px image (scale factor 2); the viewer is its right half.
        ShotOptions {
            viewer: Some(CssRect { x: 50.0, y: 0.0, width: 50.0, height: 50.0 }),
            blur_viewer: blur,
            crop,
            css_width: 100.0,
        }
    }

    #[test]
    fn the_viewer_is_blurred_by_default_and_the_panels_stay_sharp() {
        let src = checker();
        let out = render(&src, &options(true, None));
        assert_eq!((out.width, out.height), (200, 100));
        let panels_before = sharpness(&src, 0, 0, 100, 100);
        assert_eq!(sharpness(&out, 0, 0, 100, 100), panels_before, "outside the viewer is untouched");
        let viewer_after = sharpness(&out, 100, 0, 100, 100);
        assert!(viewer_after < panels_before / 10.0, "viewer {viewer_after} vs {panels_before}");
        // Off: the frame stays as it was.
        assert_eq!(render(&src, &options(false, None)), src);
    }

    #[test]
    fn crop_keeps_the_chosen_part_and_saves_a_folder() {
        let crop = CssRect { x: 10.0, y: 5.0, width: 20.0, height: 10.0 };
        let out = render(&checker(), &options(true, Some(crop)));
        assert_eq!((out.width, out.height), (40, 20));
        let png = encode_png(&out).unwrap();
        assert_eq!(decode_png(&png).unwrap(), out);

        let dir = tempfile::tempdir().unwrap();
        let saved = save_to(dir.path(), "what happened", Some(&png)).unwrap();
        assert_eq!(std::fs::read_to_string(saved.join("report.txt")).unwrap(), "what happened");
        assert!(saved.join("screenshot.png").is_file());
        let text_only = save_to(dir.path(), "no picture", None).unwrap();
        assert_ne!(text_only, saved);
        assert!(!text_only.join("screenshot.png").exists());
    }
}
