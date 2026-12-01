//! The `lottie` item type in the projection (add-viewer-interaction-and-text-fills task 5.2): it prints as a
//! `<lottie>` element, reads back unchanged, and its fields are range-checked.
#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    reason = "test code: a failure here is a failed test; clippy.toml only covers #[test] functions, not helpers"
)]

use ove_core::model::Document;
use ove_core::ops::{Op, apply_batch};
use ove_projection::{ApplyInput, Plan, Prefer, Refusal, plan, print};
use serde_json::json;

fn doc() -> Document {
    let mut d = Document::new("p", "Lottie", 100);
    let ops = vec![
        Op::AddTrack { track: json!({"id": "o", "name": "Overlay", "order": 0, "type": "video"}) },
        Op::AddMedia {
            media: json!({"id": "m1", "data": {"type": "lottie", "fileName": "badge.json", "duration": 2,
                "width": 512, "height": 512}}),
            entry: Some(json!({"mediaId": "m1", "nativePath": "/x/badge.json", "ownedByBundle": false})),
        },
        Op::AddItem {
            item: json!({"id": "L", "trackId": "o", "type": "lottie", "startTime": 0, "endTime": 5,
                "mediaItemId": "m1", "speed": 1.5, "loop": true, "colorSlots": {"accent": "#ff3366"},
                "transform": {"scale": 3}}),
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

#[test]
fn a_lottie_item_round_trips() {
    let d = doc();
    let text = print(&d, &Default::default());
    assert!(text.contains("<lottie\n") && text.contains("id=\"L\""), "{text}");
    for want in ["speed={1.5}", "loop={true}", "colorSlots={{accent: \"#ff3366\"}}"] {
        assert!(text.contains(want), "`{want}` missing:\n{text}");
    }
    // holdLast is on by default and not printed.
    assert!(!text.contains("holdLast"));
    let p = try_apply(&text, &d).unwrap();
    assert!(p.ops.is_empty(), "{:?}", p.ops);
    // Changing a field is an update; a speed of 0 is refused.
    let p = try_apply(&text.replacen("speed={1.5}", "speed={2} holdLast={false}", 1), &d).unwrap();
    let out = apply_batch(&d, &p.ops).unwrap().doc;
    let item = out.item("L").unwrap();
    assert_eq!((item.fields["speed"].as_f64(), item.fields["holdLast"].as_bool()), (Some(2.0), Some(false)));
    let r = try_apply(&text.replacen("speed={1.5}", "speed={0}", 1), &d).unwrap_err();
    assert!(r.to_string().contains("speed must be ≥ 0.01"), "{r}");
}
