//! Text perspective tilt (add-viewer-interaction-and-text-fills task 4.3): a boxed title tilted with
//! `transform.rotationX` / `rotationY` lands with its corners within 0.5 px of the analytic projection (computed here
//! independently of the renderer), and the rendered pixels fill that quad (intersection over union ≥ 0.98).
#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    reason = "test code: a failure here is a failed test; clippy.toml only covers #[test] functions, not helpers"
)]

use ove_core::model::Document;
use ove_core::ops::{Op, apply_batch};
use ove_render::Renderer;
use ove_render::geometry::{layer_geometry, quad_contains};
use serde_json::json;

const H: u32 = 540;

fn doc(rx: f64, ry: f64, rotation: f64) -> Document {
    let ops = vec![
        Op::AddTrack { track: json!({"id": "t", "name": "Text", "order": 0, "type": "video"}) },
        Op::AddItem {
            item: json!({"id": "title", "trackId": "t", "type": "text", "startTime": 0, "endTime": 2,
                "textContent": "Tilted title", "fontSize": 120, "backgroundColor": "#3060c0",
                "backgroundPadding": 40, "transform": {"x": 100, "y": -60, "rotationX": rx, "rotationY": ry,
                "rotation": rotation}}),
        },
    ];
    apply_batch(&Document::new("p", "Tilt", 1), &ops).unwrap().doc
}

/// The analytic projection: corners of the untilted box (relative to its centre) rotated about x by `rx` and about y
/// by `ry` (positive takes the top and the right edge away), projected with focal length 2 × the canvas long edge.
fn analytic(flat: [[f64; 2]; 4], rx: f64, ry: f64, long_edge: f64) -> [[f64; 2]; 4] {
    let c = [(flat[0][0] + flat[2][0]) / 2.0, (flat[0][1] + flat[2][1]) / 2.0];
    let f = 2.0 * long_edge;
    let (a, b) = (rx.to_radians(), ry.to_radians());
    flat.map(|[x, y]| {
        let (x, y) = (x - c[0], y - c[1]);
        // R = Ry(b) · Rx(a) applied to (x, y, 0), z away from the viewer.
        let (y1, z1) = (y * a.cos(), -y * a.sin());
        let (x2, z2) = (x * b.cos() - z1 * b.sin(), x * b.sin() + z1 * b.cos());
        [c[0] + x2 * f / (f + z2), c[1] + y1 * f / (f + z2)]
    })
}

#[test]
fn tilted_corners_match_the_analytic_projection() {
    let flat = layer_geometry(&doc(0.0, 0.0, 0.0), 0, H).layers[0].quad;
    let w = layer_geometry(&doc(0.0, 0.0, 0.0), 0, H).width as f64;
    for (rx, ry) in [(0.0, 45.0), (30.0, 0.0), (-25.0, 60.0), (80.0, -80.0), (-60.0, 20.0)] {
        let got = layer_geometry(&doc(rx, ry, 0.0), 0, H).layers[0].quad;
        let want = analytic(flat, rx, ry, w.max(H as f64));
        for (g, wnt) in got.iter().zip(want) {
            let d = ((g[0] - wnt[0]).powi(2) + (g[1] - wnt[1]).powi(2)).sqrt();
            assert!(d <= 0.5, "tilt ({rx}, {ry}): corner {g:?} vs analytic {wnt:?} ({d:.3} px)");
        }
    }
    // rotationY 45: the right edge is further away, so it is shorter than the left edge.
    let q = layer_geometry(&doc(0.0, 45.0, 0.0), 0, H).layers[0].quad;
    assert!(q[2][1] - q[1][1] < q[3][1] - q[0][1], "{q:?}");
}

#[test]
fn the_rendered_title_fills_its_tilted_quad() {
    let mut r = Renderer::new(None, H);
    for (rx, ry, rotation) in [(0.0, 45.0, 0.0), (35.0, -30.0, 0.0), (-50.0, 25.0, 15.0), (70.0, 70.0, -30.0)] {
        let d = doc(rx, ry, rotation);
        let quad = layer_geometry(&d, 0, H).layers[0].quad;
        let img = r.render_layer(&d, 0, "title").unwrap();
        let (mut both, mut either) = (0u64, 0u64);
        for y in 0..img.h {
            for x in 0..img.w {
                let inside = quad_contains(&quad, [x as f64 + 0.5, y as f64 + 0.5]);
                let drawn = img.px(x, y)[3] > 0;
                both += u64::from(inside && drawn);
                either += u64::from(inside || drawn);
            }
        }
        let iou = both as f64 / either as f64;
        eprintln!("tilt ({rx}, {ry}) rotation {rotation}: IoU {iou:.4}");
        assert!(iou >= 0.98, "tilt ({rx}, {ry}) rotation {rotation}: IoU {iou:.4}");
    }
}

#[test]
fn an_untilted_title_draws_as_before() {
    // rotationX/Y of 0 is the affine path: the frame equals the frame of a title without the fields.
    let mut r = Renderer::new(None, H);
    let plain = r.render(&doc(0.0, 0.0, 10.0), 0);
    let ops = [Op::UpdateItem {
        id: "title".into(),
        set: json!({"transform": {"x": 100, "y": -60, "rotation": 10}}).as_object().unwrap().clone(),
    }];
    let without = apply_batch(&doc(0.0, 0.0, 10.0), &ops).unwrap().doc;
    assert_eq!(plain, r.render(&without, 0));
}
