//! Caption style previews (add-speakers-and-caption-tools task 3.1): every style's gallery frames equal the frames an
//! export draws of the same caption, placed elsewhere on a project's timeline, at the same caption times, at 9:16 and
//! 16:9. The previews of most styles move (the frames of a loop differ), and the styles look different from each other.
#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    reason = "test code: a failure here is a failed test; clippy.toml only covers #[test] functions, not helpers"
)]

use ove_core::model::Document;
use ove_core::ops::{Op, apply_batch};
use ove_render::Renderer;
use ove_render::caption_preview::{frames, sample_doc, times};
use ove_render::captions_presets::PRESETS;

/// The preview's caption on a project timeline at 12 s, with a video track and other tracks around it.
fn export_doc(preset: &str, aspect: &str) -> Document {
    let sample = sample_doc(preset, aspect);
    let mut cap = sample.item("cap").unwrap().to_json();
    cap["id"] = "c1".into();
    cap["trackId"] = "t_captions".into();
    cap["startTime"] = 12.into();
    cap["endTime"] = 14.4.into();
    let ops = vec![
        Op::SetAspectRatio { aspect_ratio: aspect.into() },
        Op::AddTrack { track: serde_json::json!({"id": "t_main", "name": "Main", "order": 1, "type": "video"}) },
        Op::AddTrack {
            track: serde_json::json!({"id": "t_captions", "name": "Captions", "order": 0, "type": "caption"}),
        },
        Op::AddItem { item: cap },
    ];
    apply_batch(&Document::new("p", "Export", 1), &ops).unwrap().doc
}

#[test]
fn preview_frames_equal_export_frames_for_every_style() {
    for aspect in ["9:16", "16:9"] {
        let mut firsts = Vec::new();
        let mut moving = 0;
        for p in PRESETS.iter() {
            let preview = frames(p.id, aspect, 270);
            let doc = export_doc(p.id, aspect);
            let mut r = Renderer::new(None, 270);
            for (f, t) in preview.iter().zip(times()) {
                let exported = r.render(&doc, 12_000_000 + t);
                assert!(f == &exported, "{} at {aspect}, {t} µs: the preview differs from the export", p.id);
            }
            moving += usize::from(preview.windows(2).any(|w| w[0] != w[1]));
            firsts.push((p.id, preview[preview.len() / 2].clone()));
        }
        // Static styles (no word mark, no animation) are allowed; most styles move.
        assert!(moving * 2 >= PRESETS.len(), "{aspect}: only {moving} styles move");
        let distinct = firsts.iter().enumerate().filter(|(i, (_, f))| firsts[..*i].iter().all(|(_, g)| g != f)).count();
        assert!(
            distinct * 10 >= firsts.len() * 8,
            "{aspect}: only {distinct} of {} styles look different",
            firsts.len()
        );
    }
}
