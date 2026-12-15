//! The software fallback keeps the position the caller asked for: when the hardware decoder fails on the first frame
//! after a seek (before it delivered anything), the software decoder starts at the seek's target, not at the start of
//! the file.
#![allow(clippy::unwrap_used, reason = "test code: a failure here is a failed test")]

use ove_media::VideoDecoder;
use ove_media::{DecodePath, FallbackDecoder, MediaError, PixelFormat, VideoFrame};

const FRAME_US: i64 = 33_333;

fn frame(n: i64) -> VideoFrame {
    VideoFrame {
        pts_us: n * FRAME_US,
        duration_us: FRAME_US,
        width: 2,
        height: 2,
        format: PixelFormat::Nv12,
        planes: vec![],
        color: Default::default(),
        decode_path: DecodePath::Software,
        copies: 0,
    }
}

/// A software decoder over 600 frames that seeks exactly.
struct Soft {
    next: i64,
}

impl VideoDecoder for Soft {
    fn next_frame(&mut self) -> ove_media::Result<Option<VideoFrame>> {
        if self.next >= 600 {
            return Ok(None);
        }
        self.next += 1;
        Ok(Some(frame(self.next - 1)))
    }
    fn seek(&mut self, t_us: i64) -> ove_media::Result<()> {
        self.next = t_us / FRAME_US;
        Ok(())
    }
    fn decode_path(&self) -> DecodePath {
        DecodePath::Software
    }
}

/// A hardware decoder that accepts seeks and then fails on the next frame.
struct BrokenHardware;

impl VideoDecoder for BrokenHardware {
    fn next_frame(&mut self) -> ove_media::Result<Option<VideoFrame>> {
        Err(MediaError::Hardware("the GPU went away".into()))
    }
    fn seek(&mut self, _: i64) -> ove_media::Result<()> {
        Ok(())
    }
    fn decode_path(&self) -> DecodePath {
        DecodePath::Hardware("test".into())
    }
}

#[test]
fn a_failure_right_after_a_seek_resumes_at_the_seek_target() {
    let mut d = FallbackDecoder::new(Box::new(BrokenHardware), Box::new(|| Ok(Box::new(Soft { next: 0 }))));
    d.seek(180 * FRAME_US).unwrap();
    let f = d.next_frame().unwrap().unwrap();
    assert_eq!(f.pts_us / FRAME_US, 180, "the software decoder started at the file's start");
    assert_eq!(d.next_frame().unwrap().unwrap().pts_us / FRAME_US, 181);
    assert_eq!(d.fallback_count(), 1);
}

#[test]
fn a_failure_before_any_seek_starts_at_the_beginning() {
    let mut d = FallbackDecoder::new(Box::new(BrokenHardware), Box::new(|| Ok(Box::new(Soft { next: 0 }))));
    assert_eq!(d.next_frame().unwrap().unwrap().pts_us, 0);
}
