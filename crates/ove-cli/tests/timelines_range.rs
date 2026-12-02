//! add-timelines-nesting-and-multicam 4.2: save range as media with replace (from extend-export-formats-and-queue)
//! on a project with several timelines: the rendered clip shows the nested content (SSIM against the timeline before
//! the replace), only main-timeline items are replaced, other timelines are untouched, tracks of other timelines are
//! refused, and one undo restores the replaced items. Needs `--features media`.
#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    reason = "test code: a failure here is a failed test; clippy.toml only covers #[test] functions, not helpers"
)]
#![cfg(feature = "media")]

use std::path::{Path, PathBuf};
use std::process::{Command, Output};
use std::sync::Arc;

use ove_core::model::Document;
use serde_json::{Value, json};

fn clock() -> Arc<dyn ove_core::Clock> {
    Arc::new(ove_core::SystemClock)
}

/// Main: a nest of tl_b over [0, 14) on Text. tl_b: a title. tl_c (not nested): another title.
fn setup() -> (tempfile::TempDir, PathBuf, PathBuf) {
    let d = tempfile::tempdir().unwrap();
    let lib = d.path().join("lib");
    let library = ove_store::Library::open(&lib, clock()).unwrap();
    let mut p = library.create("Nested").unwrap();
    let ops: Vec<ove_core::Op> = serde_json::from_value(json!([
        {"op": "addTimeline", "timeline": {"id": "tl_b", "name": "B", "aspectRatio": "16:9"}},
        {"op": "addTimeline", "timeline": {"id": "tl_c", "name": "C", "aspectRatio": "16:9"}},
        {"op": "addTrack", "track": {"id": "text", "name": "Text", "order": 0, "type": "video"}},
        {"op": "addTrack", "track": {"id": "b1", "name": "B1", "order": 1, "type": "video", "timelineId": "tl_b"}},
        {"op": "addTrack", "track": {"id": "c1", "name": "C1", "order": 2, "type": "video", "timelineId": "tl_c"}},
        {"op": "addItem", "item": {"id": "tb", "trackId": "b1", "type": "text", "startTime": 0, "endTime": 20, "textContent": "NESTED TITLE", "fontSize": 150, "color": "#ffcc00"}},
        {"op": "addItem", "item": {"id": "tc", "trackId": "c1", "type": "text", "startTime": 0, "endTime": 20, "textContent": "OTHER"}},
        {"op": "addItem", "item": {"id": "n", "trackId": "text", "type": "nest", "startTime": 0, "endTime": 14, "timeline": "tl_b"}}
    ]))
    .unwrap();
    p.apply(ops, ove_core::Source::Gui, None).unwrap();
    let bundle = p.bundle().to_path_buf();
    p.close().unwrap();
    (d, lib, bundle)
}

fn ove(lib: &Path, cwd: &Path, args: &[&str]) -> Output {
    Command::new(env!("CARGO_BIN_EXE_ove"))
        .current_dir(cwd)
        .arg("--library")
        .arg(lib)
        .arg("--json")
        .args(args)
        .env_remove("OVE_LIBRARY")
        .env("OVE_EXPORT_QUEUE_DIR", cwd.join("queue"))
        .output()
        .unwrap()
}

fn ok_json(out: &Output) -> Value {
    assert!(
        out.status.success(),
        "stdout: {}\nstderr: {}",
        String::from_utf8_lossy(&out.stdout),
        String::from_utf8_lossy(&out.stderr)
    );
    serde_json::from_str(String::from_utf8_lossy(&out.stdout).lines().last().unwrap()).unwrap()
}

fn doc(bundle: &Path) -> Document {
    ove_store::Project::open(bundle, ove_store::Mode::ReadOnly, clock()).unwrap().doc().clone()
}

fn items(d: &Document) -> Vec<(String, String, i64, i64)> {
    let mut v: Vec<_> = d.project.items.values().map(|i| (i.id.clone(), i.track_id.clone(), i.start, i.end)).collect();
    v.sort();
    v
}

/// Mean SSIM of the luma of two equal-size RGBA frames, over 8×8 blocks.
fn ssim(a: &ove_render::Rgba, b: &ove_render::Rgba) -> f64 {
    let luma = |img: &ove_render::Rgba, x: u32, y: u32| {
        let p = img.px(x, y);
        0.299 * p[0] as f64 + 0.587 * p[1] as f64 + 0.114 * p[2] as f64
    };
    let (c1, c2) = ((0.01f64 * 255.0).powi(2), (0.03f64 * 255.0).powi(2));
    let (mut total, mut n) = (0.0, 0.0);
    for by in (0..a.h - 7).step_by(8) {
        for bx in (0..a.w - 7).step_by(8) {
            let (mut sa, mut sb, mut saa, mut sbb, mut sab) = (0.0, 0.0, 0.0, 0.0, 0.0);
            for y in by..by + 8 {
                for x in bx..bx + 8 {
                    let (p, q) = (luma(a, x, y), luma(b, x, y));
                    sa += p;
                    sb += q;
                    saa += p * p;
                    sbb += q * q;
                    sab += p * q;
                }
            }
            let k = 64.0;
            let (ma, mb) = (sa / k, sb / k);
            let (va, vb, cov) = (saa / k - ma * ma, sbb / k - mb * mb, sab / k - ma * mb);
            total += ((2.0 * ma * mb + c1) * (2.0 * cov + c2)) / ((ma * ma + mb * mb + c1) * (va + vb + c2));
            n += 1.0;
        }
    }
    total / n
}

#[test]
fn render_in_place_of_a_nest_keeps_its_picture_and_other_timelines() {
    let (d, lib, bundle) = setup();
    let before = doc(&bundle);
    let frame_before = ove_render::Renderer::new(Some(&bundle), 360).render(&before, 8_000_000);
    assert!(frame_before.data.chunks(4).any(|p| p[0] > 200 && p[1] > 150 && p[2] < 80), "the nested title shows");
    let v = ok_json(&ove(&lib, d.path(), &["export", "Nested", "--as-media", "--range", "5-12", "--replace"]));
    assert_eq!(v["tracks"], json!(["text"]), "only main-timeline tracks");
    let after = doc(&bundle);
    for tl in ["tl_b", "tl_c"] {
        assert_eq!(after.timeline_view(tl).project.items, before.timeline_view(tl).project.items, "{tl}");
    }
    let frame_after = ove_render::Renderer::new(Some(&bundle), 360).render(&after, 8_000_000);
    let s = ssim(&frame_before, &frame_after);
    assert!(s >= 0.98, "SSIM {s}");
    // A track of another timeline cannot be rendered in place.
    let o = ove(&lib, d.path(), &["export", "Nested", "--as-media", "--range", "1-2", "--replace", "--tracks", "c1"]);
    assert!(!o.status.success());
    assert!(
        String::from_utf8_lossy(&o.stdout).contains("timeline.scope")
            || String::from_utf8_lossy(&o.stderr).contains("timeline.scope")
    );
    ok_json(&ove(&lib, d.path(), &["undo", "Nested"]));
    assert_eq!(items(&doc(&bundle)), items(&before));
    eprintln!("RESULT render in place of a nest 5–12 s: SSIM at 8 s {s:.4}");
}
