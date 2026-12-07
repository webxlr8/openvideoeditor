//! The seeks of the app e2e flow "transport frames" without the app window: the player over a real decode worker
//! (the single-file viewer's source) must present exactly the frame whose interval holds the seek time, every time.
//! Each frame of the test clips shows its own number as a 12-bit code, so the frame presented is identified from its
//! pixels, not from its timestamp. Needs the `media` feature and an ffmpeg CLI to make the clips
//! (`OVE_FIXTURE_FFMPEG` or `ffmpeg` on PATH); skipped with a message otherwise.
#![cfg(feature = "media")]
#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    reason = "test code: a failure here is a failed test; clippy.toml only covers #[test] functions, not helpers"
)]

use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use ove_media::{DecodeWorker, DecoderOptions, OutputFormat, PixelFormat, VideoFrame};
use ove_playback::{Command, Micros, Player, PlayerConfig, WorkerSource};

/// The coded clip of the e2e flow: 640x360, 30 fps, 20 s, long GOP (60) with B-frames (`cfr`), or irregular
/// timestamps like a phone recording and no B-frames (`vfr`). Returns `None` when no ffmpeg CLI can make it.
fn coded_clip(dir: &Path, kind: &str) -> Option<PathBuf> {
    let ffmpeg = std::env::var("OVE_FIXTURE_FFMPEG").unwrap_or_else(|_| "ffmpeg".into());
    let code = "color=c=gray:s=640x360:r=30:d=20,format=yuv420p,geq=lum='64+160*mod(floor(N/pow(2\\,floor(X*12/W)))\\,2)':cb=128:cr=128";
    let out = dir.join(format!("coded-{kind}.mp4"));
    let mut args: Vec<&str> = vec!["-v", "error", "-y", "-f", "lavfi", "-i", code];
    if kind == "cfr" {
        args.extend(["-c:v", "libx264", "-g", "60", "-bf", "3", "-crf", "12", "-pix_fmt", "yuv420p"]);
    } else {
        args.extend([
            "-vf",
            "settb=1/600,setpts=(N/30+0.012*mod(N\\,3))/TB",
            "-fps_mode",
            "passthrough",
            "-enc_time_base",
            "1/600",
            "-video_track_timescale",
            "600",
            "-c:v",
            "libx264",
            "-bf",
            "0",
            "-g",
            "60",
            "-crf",
            "12",
            "-pix_fmt",
            "yuv420p",
        ]);
    }
    let path = out.to_string_lossy().into_owned();
    args.push(&path);
    match std::process::Command::new(&ffmpeg).args(&args).status() {
        Ok(s) if s.success() => Some(out),
        _ => None,
    }
}

/// The number a frame shows: 12 stripes across the picture, least significant bit on the left, light for 1.
fn code_of(f: &VideoFrame) -> u32 {
    let p = &f.planes[0];
    let y = f.height as usize / 2;
    let (step, offset) = match f.format {
        PixelFormat::Rgba8 => (4, 0),
        _ => (1, 0),
    };
    (0..12)
        .map(|b| {
            let x = ((b as f64 + 0.5) * f.width as f64 / 12.0) as usize;
            let v = p.data[y * p.stride + x * step + offset];
            u32::from(v > 144) << b
        })
        .sum()
}

fn now_us(start: Instant) -> Micros {
    start.elapsed().as_micros() as Micros
}

struct Clip {
    player: Player<WorkerSource>,
    fps: f64,
    /// Presentation time of every frame, in order (from a plain decode).
    pts: Vec<Micros>,
    start: Instant,
    shown: Option<u32>,
}

impl Clip {
    fn open(path: &Path) -> Clip {
        let probe = ove_media::probe(path).unwrap();
        let video = probe.video.unwrap();
        let fps = video.frame_rate.as_f64().filter(|f| *f > 0.0).unwrap_or(30.0);
        let interval = (1_000_000.0 / fps).round() as Micros;
        let duration = probe.duration_us.unwrap_or(0);
        // Every frame's time, from a decode front to back.
        let mut dec = ove_media::open_video(path, options()).unwrap();
        let mut pts = Vec::new();
        while let Some(f) = ove_media::VideoDecoder::next_frame(&mut dec).unwrap() {
            assert_eq!(code_of(&f) as usize, pts.len(), "the plain decode reads frame {} by its code", pts.len());
            pts.push(f.pts_us);
        }
        let worker = DecodeWorker::spawn(
            Box::new(ove_media::open_video(path, options()).unwrap()),
            ove_media::DEFAULT_QUEUE_FRAMES,
        )
        .unwrap();
        let start = Instant::now();
        let player = Player::new(
            WorkerSource::new(worker),
            PlayerConfig { frame_interval_us: interval, last_frame_us: (duration - interval).max(0) },
            None,
            0,
        );
        let mut clip = Clip { player, fps, pts, start, shown: None };
        clip.settle("the first frame");
        clip
    }

    /// Ticks the player until no seek or step waits for its frame, as the engine loop does every 2 ms.
    fn settle(&mut self, what: &str) {
        let deadline = Instant::now() + Duration::from_secs(10);
        loop {
            let out = self.player.tick(now_us(self.start));
            if let Some(e) = out.error {
                panic!("{what}: {e}");
            }
            if let Some(f) = out.present {
                self.shown = Some(code_of(&f));
            }
            if self.player.is_settled() {
                return;
            }
            assert!(Instant::now() < deadline, "{what}: no frame in 10 s");
            std::thread::sleep(Duration::from_millis(2));
        }
    }

    /// The frame whose interval holds `t`.
    fn frame_at(&self, t: Micros) -> u32 {
        let n = self.pts.len();
        (0..n).rev().find(|&i| self.pts[i] <= t).unwrap_or(0) as u32
    }

    /// Seeks as the app's `seekFrame` does (the middle of the frame's interval) and returns (wanted, shown).
    fn seek_frame(&mut self, frame: u32) -> (u32, u32) {
        let t = ((f64::from(frame) + 0.5) / self.fps * 1e6) as Micros;
        self.shown = None;
        self.player.command(Command::Seek(t), now_us(self.start));
        self.settle(&format!("seek to {frame}"));
        let clamped = t.min(self.player.transport().last_frame);
        (self.frame_at(clamped), self.shown.expect("a seek presents a frame"))
    }

    fn step(&mut self) -> u32 {
        self.shown = None;
        self.player.command(Command::StepForward, now_us(self.start));
        self.settle("step");
        self.shown.expect("a step presents a frame")
    }

    /// Plays for `d`, ticking every 2 ms, then pauses.
    fn play(&mut self, d: Duration) {
        self.player.command(Command::Play, now_us(self.start));
        let end = Instant::now() + d;
        while Instant::now() < end {
            if let Some(f) = self.player.tick(now_us(self.start)).present {
                self.shown = Some(code_of(&f));
            }
            std::thread::sleep(Duration::from_millis(2));
        }
        self.player.command(Command::Pause, now_us(self.start));
    }
}

fn options() -> DecoderOptions {
    // As the app's single-file viewer decodes (`viewer_decoder_options`).
    DecoderOptions { output: OutputFormat::DisplayHdr, ..Default::default() }
}

/// B9e: on the CI runner the viewer showed frame 599 after a seek to 100 (the ten-steps check), frame 69 for vfr frame
/// 0, and cfr frame 88 for the first vfr seek. The flow's seeks, repeated 20 times on each clip, in the flow's order:
/// the targets, 100 and ten steps, then 3 s of play from 0 (which leaves the player on a frame near 90).
#[test]
fn seeks_and_steps_present_the_frame_asked_for_every_time() {
    let dir = tempfile_dir();
    let Some(cfr) = coded_clip(&dir, "cfr") else {
        eprintln!("skipped: no ffmpeg CLI to make the coded clips (set OVE_FIXTURE_FFMPEG)");
        return;
    };
    let vfr = coded_clip(&dir, "vfr").unwrap();
    let mut wrong = Vec::new();
    let mut checks = 0;
    for round in 0..20 {
        for (kind, path) in [("cfr", &cfr), ("vfr", &vfr)] {
            let mut clip = Clip::open(path);
            let n = clip.pts.len() as u32;
            assert_eq!(n, 600, "{kind}: frames");
            let targets =
                [0, 1, 59, 60, 61, 97, 133, 179, 180, 241, 299, 300, 377, 419, 455, 512, 538, 589, n - 2, n - 1];
            for frame in targets {
                let (want, shown) = clip.seek_frame(frame);
                checks += 1;
                if want != shown {
                    wrong.push(format!("round {round} {kind}: seek to {frame} showed {shown}, want {want}"));
                }
            }
            // Ten steps from a seek to 100 (after the seek to the last frame) land ten frames on.
            let (want, from) = clip.seek_frame(100);
            checks += 1;
            if want != from {
                wrong.push(format!("round {round} {kind}: seek to 100 after {} showed {from}, want {want}", n - 1));
            }
            let mut stepped = from;
            for _ in 0..10 {
                stepped = clip.step();
            }
            checks += 1;
            if stepped != from + 10 {
                wrong.push(format!("round {round} {kind}: ten steps from {from} showed {stepped}"));
            }
            clip.play(Duration::from_millis(300));
            let (want, shown) = clip.seek_frame(0);
            checks += 1;
            if want != shown {
                wrong.push(format!("round {round} {kind}: seek to 0 after playing showed {shown}, want {want}"));
            }
        }
    }
    eprintln!("{checks} seeks and steps checked, {} wrong", wrong.len());
    assert!(wrong.is_empty(), "{}", wrong.join("\n"));
}

fn tempfile_dir() -> PathBuf {
    let dir = std::env::temp_dir().join(format!("ove-media-seek-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    dir
}
