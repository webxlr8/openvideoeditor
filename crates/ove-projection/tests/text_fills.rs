//! Text fills, tilt and per-word spans in the projection (add-viewer-interaction-and-text-fills task 4.1): the new
//! fields print and read back unchanged, an out-of-range tilt is refused with its range, and a span past the last
//! word after a text edit is dropped with a warning naming the item.
#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    reason = "test code: a failure here is a failed test; clippy.toml only covers #[test] functions, not helpers"
)]

use ove_core::model::Document;
use ove_core::ops::{Op, apply_batch};
use ove_projection::{ApplyInput, Plan, Prefer, Refusal, plan, print};
use serde_json::{Value, json};

fn doc() -> Document {
    let mut d = Document::new("p", "Fills", 100);
    let ops = vec![
        Op::AddTrack { track: json!({"id": "t", "name": "Text", "order": 0, "type": "video"}) },
        Op::AddTrack { track: json!({"id": "c", "name": "Captions", "order": 1, "type": "caption"}) },
        Op::AddItem {
            item: json!({"id": "title", "trackId": "t", "type": "text", "startTime": 0, "endTime": 4,
                "textContent": "one two three four five six", "textFill": "footage", "footageMatteColor": "#102030",
                "transform": {"rotationX": 20, "rotationY": -35.5},
                "textSpans": [{"from": 0, "to": 0, "color": "#ffdd00", "fontWeight": 800},
                              {"from": 4, "to": 5, "fontStyle": "italic", "backgroundColor": "#000000", "scale": 1.5}]}),
        },
        Op::AddItem {
            item: json!({"id": "cap", "trackId": "c", "type": "caption", "startTime": 0, "endTime": 4,
                "captionText": "hello there friend", "textSpans": [{"from": 2, "to": 2, "color": "#ff0000"}]}),
        },
        Op::AddItem {
            item: json!({"id": "inv", "trackId": "t", "type": "text", "startTime": 4, "endTime": 6,
                "textContent": "Inverted", "textFill": "inverted"}),
        },
    ];
    d = apply_batch(&d, &ops).unwrap().doc;
    d.project.rev = 100;
    d
}

fn try_apply(text: &str, d: &Document) -> Result<Plan, Refusal> {
    let b = d.clone();
    plan(&ApplyInput {
        text,
        current: d,
        base_for: &move |_| Ok(b.clone()),
        bundle: None,
        prefer: Prefer::File,
        now_ms: 1_000,
    })
}

fn edit(text: &str, from: &str, to: &str) -> String {
    assert!(text.contains(from), "`{from}` not in projection:\n{text}");
    text.replacen(from, to, 1)
}

#[test]
fn the_new_fields_round_trip() {
    let d = doc();
    let text = print(&d, &Default::default());
    for want in [
        "textFill=\"footage\"",
        "footageMatteColor=\"#102030\"",
        "rotationX: 20",
        "rotationY: -35.5",
        "textSpans={[",
        "textFill=\"inverted\"",
    ] {
        assert!(text.contains(want), "`{want}` missing:\n{text}");
    }
    // The default fill is not printed.
    assert!(!text.contains("textFill=\"color\""));
    let p = try_apply(&text, &d).unwrap();
    assert!(p.ops.is_empty(), "printing and reading back changes nothing: {:?}", p.ops);
}

#[test]
fn a_tilt_out_of_range_is_refused_with_the_range() {
    let d = doc();
    let text = print(&d, &Default::default());
    let r = try_apply(&edit(&text, "rotationX: 20", "rotationX: 120"), &d).unwrap_err();
    let all = r.to_string();
    assert!(all.contains("transform.rotationX must be ≤ 80, got 120"), "{all}");
    let r = try_apply(&edit(&text, "rotationY: -35.5", "rotationY: -81"), &d).unwrap_err();
    assert!(r.to_string().contains("transform.rotationY must be ≥ -80"), "{r}");
    // An unknown fill is refused too.
    let r = try_apply(&edit(&text, "textFill=\"inverted\"", "textFill=\"glow\""), &d).unwrap_err();
    assert!(r.to_string().contains("textFill"), "{r}");
}

#[test]
fn a_shortened_text_drops_spans_past_its_last_word_with_a_warning() {
    let d = doc();
    let text = print(&d, &Default::default());
    let short = edit(&text, "one two three four five six", "one two three");
    let p = try_apply(&short, &d).unwrap();
    let w: Vec<_> = p.warnings.iter().filter(|w| w.code == "textSpans.dropped").collect();
    assert_eq!(w.len(), 1, "{:?}", p.warnings);
    assert_eq!(w[0].message, "item title has 3 words: its text span for words 4 to 5 is dropped");
    let out = apply_batch(&d, &p.ops).unwrap().doc;
    let spans = out.item("title").unwrap().fields["textSpans"].as_array().unwrap().clone();
    assert_eq!(spans, vec![json!({"from": 0, "to": 0, "color": "#ffdd00", "fontWeight": 800})]);
    // Other items keep their spans; an edit that leaves the words alone drops nothing.
    assert!(out.item("cap").unwrap().fields.contains_key("textSpans"));
    let p = try_apply(&edit(&text, "#102030", "#000000"), &d).unwrap();
    assert!(p.warnings.iter().all(|w| w.code != "textSpans.dropped"));
    // A caption whose text loses the spanned word loses the span.
    let p = try_apply(&edit(&text, "hello there friend", "hello there"), &d).unwrap();
    let out = apply_batch(&d, &p.ops).unwrap().doc;
    assert_eq!(out.item("cap").unwrap().fields.get("textSpans"), None::<&Value>);
}
