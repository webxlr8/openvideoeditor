//! Per-word styles (`textSpans`, add-viewer-interaction-and-text-fills task 4.4): a span colours, weights, slants,
//! boxes and scales the words it covers on titles and captions, and combines with text and caption animations. A
//! golden frame pins a title with every span style (`OVE_UPDATE_GOLDEN=1` rewrites it after a check by eye). The
//! apply-time drop of spans past the last word is tested in crates/ove-projection/tests/text_fills.rs.
#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    reason = "test code: a failure here is a failed test; clippy.toml only covers #[test] functions, not helpers"
)]

mod golden_util;

use ove_core::model::Document;
use ove_core::ops::{Op, apply_batch};
use ove_render::{Renderer, Rgba};
use serde_json::{Value, json};

fn doc(items: Vec<Value>) -> Document {
    let mut ops = vec![
        Op::AddTrack { track: json!({"id": "t", "name": "Text", "order": 0, "type": "video"}) },
        Op::AddTrack { track: json!({"id": "c", "name": "Captions", "order": 1, "type": "caption"}) },
    ];
    ops.extend(items.into_iter().map(|item| Op::AddItem { item }));
    apply_batch(&Document::new("p", "Spans", 1), &ops).unwrap().doc
}

/// Pixels close to `c` and their mean x (`None` when there are none).
fn colour_x(img: &Rgba, c: [u8; 3]) -> (usize, Option<f64>) {
    let (mut n, mut sum) = (0usize, 0f64);
    for y in 0..img.h {
        for x in 0..img.w {
            let p = img.px(x, y);
            if p[3] > 250 && (0..3).all(|k| p[k].abs_diff(c[k]) <= 8) {
                n += 1;
                sum += x as f64;
            }
        }
    }
    (n, (n > 0).then(|| sum / n as f64))
}

const YELLOW: [u8; 3] = [255, 221, 0];

#[test]
fn a_span_colours_only_its_words_on_a_title() {
    let title = |spans: Value| {
        json!({"id": "a", "trackId": "t", "type": "text", "startTime": 0, "endTime": 2, "textContent": "aaa bbb ccc",
            "fontSize": 140, "color": "#ffffff", "textSpans": spans})
    };
    let mut r = Renderer::new(None, 540);
    let img = r.render_layer(&doc(vec![title(json!([{"from": 2, "to": 2, "color": "#ffdd00"}]))]), 0, "a").unwrap();
    let (yellow, yx) = colour_x(&img, YELLOW);
    let (white, wx) = colour_x(&img, [255, 255, 255]);
    assert!(yellow > 500 && white > 1000, "{yellow} {white}");
    // The third word is the rightmost: yellow sits right of the white words.
    assert!(yx.unwrap() > wx.unwrap() + 100.0, "{yx:?} {wx:?}");
    // Without spans nothing is yellow; a span past the words changes nothing.
    let plain = r.render_layer(&doc(vec![title(json!([]))]), 0, "a").unwrap();
    assert_eq!(colour_x(&plain, YELLOW).0, 0);
    let past = r.render_layer(&doc(vec![title(json!([{"from": 7, "to": 9, "color": "#ffdd00"}]))]), 0, "a").unwrap();
    assert_eq!(past, plain);
}

#[test]
fn spans_combine_with_a_text_animation() {
    let item = json!({"id": "a", "trackId": "t", "type": "text", "startTime": 0, "endTime": 2, "textContent": "aaa bbb",
        "fontSize": 140, "color": "#ffffff", "textAnimation": {"preset": "rise"},
        "textSpans": [{"from": 0, "to": 0, "color": "#ffdd00"}]});
    let mut r = Renderer::new(None, 540);
    let mid = r.render(&doc(vec![item.clone()]), 150_000);
    let end = r.render(&doc(vec![item]), 1_500_000);
    assert!(colour_x(&end, YELLOW).0 > 500, "the span shows once the animation settles");
    assert_ne!(mid, end, "the animation still moves the words");
}

#[test]
fn a_caption_span_colours_its_word_and_keeps_the_caption_style_elsewhere() {
    let caption = |spans: Value| {
        json!({"id": "c", "trackId": "c", "type": "caption", "startTime": 0, "endTime": 4, "captionText": "one two three",
            "captionSegments": [{"id": "s", "text": "one two three", "startTime": 0, "endTime": 3,
                "wordTimings": [{"word": "one", "start": 0, "end": 0.5}, {"word": "two", "start": 0.5, "end": 1},
                                {"word": "three", "start": 1, "end": 1.5}]}],
            "captionHighlightColor": "#ff00ff", "captionFontSize": 120, "textSpans": spans})
    };
    let mut r = Renderer::new(None, 540);
    let with =
        r.render(&doc(vec![caption(json!([{"from": 2, "to": 2, "color": "#ffdd00", "scale": 1.3}]))]), 2_500_000);
    let without = r.render(&doc(vec![caption(json!([]))]), 2_500_000);
    let (yellow, yx) = colour_x(&with, YELLOW);
    assert!(yellow > 200, "{yellow}");
    assert_eq!(colour_x(&without, YELLOW).0, 0);
    // "three" is the last word: the yellow is right of the frame centre, and the other words are as before.
    assert!(yx.unwrap() > with.w as f64 / 2.0, "{yx:?}");
    let left = |img: &Rgba| -> Vec<u8> {
        (0..img.h).flat_map(|y| (0..img.w / 2 - 60).flat_map(move |x| img.px(x, y))).collect::<Vec<u8>>()
    };
    assert_eq!(left(&with), left(&without), "words without a span keep the caption style");
}

#[test]
fn golden_title_with_every_span_style() {
    let item = json!({"id": "a", "trackId": "t", "type": "text", "startTime": 0, "endTime": 2,
        "textContent": "Bold italic boxed big plain", "fontSize": 64, "color": "#ffffff",
        "textSpans": [{"from": 0, "to": 0, "fontWeight": 900, "color": "#ffdd00"},
                      {"from": 1, "to": 1, "fontStyle": "italic"},
                      {"from": 2, "to": 2, "backgroundColor": "#c02040"},
                      {"from": 3, "to": 3, "scale": 1.6, "color": "#40e0ff"}]});
    let img = Renderer::new(None, 180).render(&doc(vec![item]), 0);
    let (w, h, want) = golden_util::golden_or_bless("text-spans-320x180.pam", img.w, img.h, &img.data);
    assert_eq!((w, h), (img.w, img.h));
    let d = golden_util::max_diff(&want, &img.data);
    assert!(d <= golden_util::TOLERANCE, "differs from the golden frame by {d}");
}
