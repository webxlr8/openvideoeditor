//! Footage and inverted text fills (add-viewer-interaction-and-text-fills task 4.2): inside the letters of a footage
//! fill the composite below shows through and the rest of the box is the matte colour; an inverted fill shows the
//! inverse of the composite below; a footage fill with nothing below leaves its letters transparent over the canvas
//! background. Checked pixel by pixel against the layers drawn without the title, and against stored golden frames
//! (`OVE_UPDATE_GOLDEN=1` rewrites them after a check by eye). The backdrops are boxed titles, so no media is needed.
#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    reason = "test code: a failure here is a failed test; clippy.toml only covers #[test] functions, not helpers"
)]

mod golden_util;

use ove_core::model::Document;
use ove_core::ops::{Op, apply_batch};
use ove_render::geometry::{layer_geometry, quad_contains};
use ove_render::{Renderer, Rgba};
use serde_json::{Value, json};

const H: u32 = 180;

/// A red box on the left and a blue box on the right (boxed titles with big padding), and `title` on top.
fn doc(title: Option<Value>, backdrop: bool) -> Document {
    let mut ops = vec![
        Op::AddTrack { track: json!({"id": "top", "name": "Top", "order": 0, "type": "video"}) },
        Op::AddTrack { track: json!({"id": "bg", "name": "Backdrop", "order": 1, "type": "video"}) },
    ];
    if backdrop {
        for (id, x, colour) in [("red", -480, "#e02020"), ("blue", 480, "#2040e0")] {
            ops.push(Op::AddItem {
                item: json!({"id": id, "trackId": "bg", "type": "text", "startTime": 0, "endTime": 2,
                    "textContent": ".", "fontSize": 40, "color": colour, "backgroundColor": colour,
                    "backgroundPadding": 320, "transform": {"x": x}}),
            });
            // One item per track position: put the second box on its own track.
            if id == "red" {
                ops.push(Op::AddTrack {
                    track: json!({"id": "bg2", "name": "Backdrop 2", "order": 2, "type": "video"}),
                });
            }
        }
        if let Some(Op::AddItem { item }) = ops.last_mut() {
            item["trackId"] = json!("bg2");
        }
    }
    if let Some(t) = title {
        ops.push(Op::AddItem { item: t });
    }
    apply_batch(&Document::new("p", "Fills", 1), &ops).unwrap().doc
}

fn title(fill: &str) -> Value {
    json!({"id": "t", "trackId": "top", "type": "text", "startTime": 0, "endTime": 2, "textContent": "FILL",
        "fontSize": 360, "fontWeight": 900, "color": "#ffffff", "textFill": fill, "footageMatteColor": "#204060"})
}

fn render(d: &Document) -> Rgba {
    Renderer::new(None, H).render(d, 500_000)
}

/// The title's glyph coverage: the same title as plain white text drawn alone (the fills draw these letters).
fn glyphs() -> Rgba {
    Renderer::new(None, H).render_layer(&doc(Some(title("color")), false), 500_000, "t").unwrap()
}

fn golden(name: &str, img: &Rgba) {
    let (w, h, want) = golden_util::golden_or_bless(name, img.w, img.h, &img.data);
    assert_eq!((w, h), (img.w, img.h), "{name}: size");
    let d = golden_util::max_diff(&want, &img.data);
    assert!(d <= golden_util::TOLERANCE, "{name}: differs from the golden frame by {d}");
}

#[test]
fn a_footage_fill_shows_the_composite_in_its_letters_and_the_matte_around_them() {
    let below = render(&doc(None, true));
    let filled = render(&doc(Some(title("footage")), true));
    let mask = glyphs();
    let quad = layer_geometry(&doc(Some(title("footage")), true), 500_000, H)
        .layers
        .into_iter()
        .find(|l| l.item_id == "t")
        .unwrap()
        .crop_quad;
    let (mut inside, mut around, mut outside) = (0, 0, 0);
    for y in 0..filled.h {
        for x in 0..filled.w {
            let (got, under, m) = (filled.px(x, y), below.px(x, y), mask.px(x, y)[3]);
            if !quad_contains(&quad, [x as f64 + 0.5, y as f64 + 0.5]) {
                assert_eq!(got, under, "outside the box at ({x}, {y})");
                outside += 1;
            } else if m == 255 {
                assert_eq!(got, under, "in a letter at ({x}, {y})");
                inside += 1;
            } else if m == 0 {
                assert_eq!(got, [0x20, 0x40, 0x60, 255], "around the letters at ({x}, {y})");
                around += 1;
            }
        }
    }
    assert!(inside > 1000 && around > 1000 && outside > 1000, "{inside} {around} {outside}");
    // Red and blue both show through the letters.
    assert!(filled.data.chunks(4).any(|p| p[0] > 200 && p[2] < 60));
    golden("text-fill-footage-320x180.pam", &filled);
}

#[test]
fn a_footage_fill_with_nothing_below_leaves_its_letters_transparent() {
    let mut r = Renderer::new(None, H);
    r.set_transparent(true);
    let alone = r.render(&doc(Some(title("footage")), false), 500_000);
    let mask = glyphs();
    let (mut letters, mut matte) = (0, 0);
    for y in 0..alone.h {
        for x in 0..alone.w {
            match mask.px(x, y)[3] {
                255 => {
                    assert_eq!(alone.px(x, y)[3], 0, "a letter pixel is transparent at ({x}, {y})");
                    letters += 1;
                }
                0 if alone.px(x, y)[3] > 0 => {
                    assert_eq!(alone.px(x, y), [0x20, 0x40, 0x60, 255]);
                    matte += 1;
                }
                _ => {}
            }
        }
    }
    assert!(letters > 1000 && matte > 1000, "{letters} {matte}");
    // On the opaque canvas the letters show its black background.
    let shown = render(&doc(Some(title("footage")), false));
    let (x, y) =
        (0..shown.w * shown.h).map(|i| (i % shown.w, i / shown.w)).find(|&(x, y)| mask.px(x, y)[3] == 255).unwrap();
    assert_eq!(shown.px(x, y), [0, 0, 0, 255]);
    golden("text-fill-footage-alone-320x180.pam", &shown);
}

#[test]
fn an_inverted_fill_shows_the_inverse_of_the_composite_below() {
    let below = render(&doc(None, true));
    let inverted = render(&doc(Some(title("inverted")), true));
    let mask = glyphs();
    let mut n = 0;
    for y in 0..inverted.h {
        for x in 0..inverted.w {
            let (got, under) = (inverted.px(x, y), below.px(x, y));
            match mask.px(x, y)[3] {
                255 => {
                    let want = [255 - under[0], 255 - under[1], 255 - under[2], 255];
                    assert!(got.iter().zip(want).all(|(a, b)| a.abs_diff(b) <= 1), "({x}, {y}): {got:?} vs {want:?}");
                    n += 1;
                }
                0 => assert_eq!(got, under, "outside the letters at ({x}, {y})"),
                _ => {}
            }
        }
    }
    assert!(n > 1000, "{n}");
    golden("text-fill-inverted-320x180.pam", &inverted);
}

#[test]
fn an_inverted_fill_over_white_is_black() {
    let white = json!({"id": "w", "trackId": "bg", "type": "text", "startTime": 0, "endTime": 2, "textContent": ".",
        "fontSize": 40, "color": "#ffffff", "backgroundColor": "#ffffff", "backgroundPadding": 900});
    let mut d = doc(Some(title("inverted")), false);
    d = apply_batch(&d, &[Op::AddItem { item: white }]).unwrap().doc;
    let img = render(&d);
    let mask = glyphs();
    let mut n = 0;
    for (i, p) in img.data.chunks(4).enumerate() {
        if mask.data[i * 4 + 3] == 255 {
            assert_eq!(&p[..3], &[0, 0, 0], "glyph pixel {i}");
            n += 1;
        }
    }
    assert!(n > 1000);
}
