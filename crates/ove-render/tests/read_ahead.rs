//! Decoding ahead (playback and export) gives the frames of decoding on demand: in order, after jumps back and
//! forward, past the end of a clip, and through `render_later`. Needs the ffmpeg CLI to make the clip
//! (`OVE_FIXTURE_FFMPEG` or `ffmpeg` on PATH); `OVE_ALLOW_MISSING_MEDIA_TOOLS=1` makes the test print "skipped" without
//! it.
#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::unreachable,
    reason = "test code: a failure here is a failed test; clippy.toml only covers #[test] functions, not helpers"
)]

#[path = "../../../tests/media/fixtures.rs"]
mod fixtures;

use std::process::Command;

use ove_core::model::Document;
use ove_core::ops::{Op, apply_batch};
use ove_render::Renderer;
use ove_render::sources::READ_AHEAD_FRAMES;
use serde_json::json;

#[test]
fn decoding_ahead_gives_the_frames_of_decoding_on_demand() {
    let ffmpeg = fixtures::fixture_ffmpeg();
    if !fixtures::require_tool(&ffmpeg, "it makes the clip; set OVE_FIXTURE_FFMPEG") {
        return;
    }
    let dir = tempfile::tempdir().unwrap();
    let clip = dir.path().join("clip.mp4");
    let st = Command::new(&ffmpeg)
        .args(["-loglevel", "error", "-y", "-f", "lavfi", "-i", "testsrc2=s=320x180:r=30", "-t", "4"])
        .args(["-c:v", "libx264", "-g", "30", "-pix_fmt", "yuv420p"])
        .arg(&clip)
        .status()
        .unwrap();
    assert!(st.success());
    let ops = vec![
        Op::SetAspectRatio { aspect_ratio: "16:9".into() },
        Op::AddTrack { track: json!({"id": "main", "name": "Main", "order": 0, "type": "video"}) },
        Op::AddMedia {
            media: json!({"id": "m", "data": {"type": "video", "fileName": "clip.mp4", "duration": 4, "hasAudio": false}}),
            entry: Some(json!({"mediaId": "m", "nativePath": clip.display().to_string(), "ownedByBundle": false})),
        },
        // Two items on the same clip: the second starts 1 s into the source and runs past its end (held frame).
        Op::AddItem {
            item: json!({"id": "a", "trackId": "main", "type": "video", "mediaItemId": "m", "startTime": 0, "endTime": 2}),
        },
        Op::AddItem {
            item: json!({"id": "b", "trackId": "main", "type": "video", "mediaItemId": "m", "startTime": 2, "endTime": 6,
                         "trimStart": 1}),
        },
    ];
    let doc: Document = apply_batch(&Document::new("p", "P", 1), &ops).unwrap().doc;
    let mut on_demand = Renderer::new(None, 180);
    let mut ahead = Renderer::new(None, 180);
    ahead.set_read_ahead(READ_AHEAD_FRAMES);
    let frame = |i: i64| ove_core::time::frame_time(i, 30.0);
    // In order, jumps ahead within the forward window (frames skipped without conversion), a jump back, a jump
    // forward past the window, the second item, past the clip's end, back to 0.
    let mut times: Vec<i64> = (0..20).map(frame).collect();
    times.extend([frame(40), frame(55), frame(56), frame(57)]);
    times.extend([frame(5), frame(6), frame(7), frame(100), frame(101), frame(59), frame(60), frame(61)]);
    times.extend((150..175).map(frame));
    times.extend([frame(0), frame(1)]);
    for (n, &t) in times.iter().enumerate() {
        let a = on_demand.render(&doc, t);
        let b = if n % 2 == 0 { ahead.render(&doc, t) } else { ahead.render_later(&doc, t).into_rgba() };
        assert_eq!((a.w, a.h), (b.w, b.h));
        assert!(a.data == b.data, "frame at {t} µs (step {n}) differs when decoded ahead");
    }
}
