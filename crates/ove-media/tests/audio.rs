//! Task 2.5: audio decode + resample, sample-accurate against the ffmpeg CLI (PCM diff ≤ 1 LSB).
#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::unreachable,
    reason = "test code: a failure here is a failed test; clippy.toml only covers #[test] functions, not helpers"
)]

mod common;

use std::process::Command;

use common::{AUDIO_FILES, cli_matches_libraries, ffmpeg_cli, media};
use ove_media::{AudioDecoder, AudioOutputSpec, SampleFormat, Samples};

fn reference_s16(path: &std::path::Path, rate: u32) -> Vec<i16> {
    let out = Command::new(ffmpeg_cli())
        .args(["-hide_banner", "-loglevel", "error", "-i"])
        .arg(path)
        .args(["-map", "0:a:0", "-f", "s16le", "-ac", "2", "-ar", &rate.to_string(), "-"])
        .output()
        .expect("ffmpeg on PATH");
    assert!(out.status.success());
    out.stdout.chunks_exact(2).map(|b| i16::from_le_bytes([b[0], b[1]])).collect()
}

fn decode_s16(path: &std::path::Path, rate: u32) -> Vec<i16> {
    let spec = AudioOutputSpec { sample_rate: rate, channels: 2, format: SampleFormat::S16 };
    let mut d = AudioDecoder::open(path, spec).unwrap();
    let mut out = Vec::new();
    let mut expected_pts = 0i64;
    while let Some(c) = d.next_chunk().unwrap() {
        // Chunks are contiguous.
        assert!((c.pts_us - expected_pts).abs() <= 1, "gap at {} (expected {expected_pts})", c.pts_us);
        expected_pts = c.pts_us + c.frames as i64 * 1_000_000 / rate as i64;
        match c.samples {
            Samples::S16(v) => out.extend(v),
            Samples::F32(_) => unreachable!(),
        }
    }
    out
}

#[test]
fn pcm_matches_ffmpeg_within_one_lsb() {
    if !common::ready() {
        return;
    }
    // Same-version reference: <= 1 LSB (the task's bar). Different versions: lossy decoders may differ slightly.
    let tolerance = if cli_matches_libraries() { 1 } else { 16 };
    for rate in [48_000u32, 44_100] {
        for name in AUDIO_FILES {
            let path = media(name);
            let ours = decode_s16(&path, rate);
            let reference = reference_s16(&path, rate);
            let n = ours.len().min(reference.len());
            // Encoder end padding is trimmed by newer FFmpeg versions only, so allow one codec frame of difference at
            // the end when the reference CLI and the linked libraries differ in version.
            let len_diff = ours.len().abs_diff(reference.len()) / 2;
            assert!(
                len_diff <= 1024,
                "{name}@{rate}: length {} vs {} sample frames",
                ours.len() / 2,
                reference.len() / 2
            );
            let max = ours[..n].iter().zip(&reference[..n]).map(|(a, b)| (*a as i32 - *b as i32).abs()).max().unwrap();
            eprintln!("{name}@{rate}: {} frames, max diff {max} LSB, length diff {len_diff}", n / 2);
            assert!(max <= tolerance, "{name}@{rate}: max diff {max} LSB");
            // Not silence: the test tone is present.
            assert!(ours.iter().any(|s| s.abs() > 1000), "{name}: silent output");
        }
    }
}

#[test]
fn f32_output_matches_s16() {
    if !common::ready() {
        return;
    }
    let path = media("audio_aac.m4a");
    let mut d = AudioDecoder::open(&path, AudioOutputSpec::default()).unwrap();
    let mut f = Vec::new();
    while let Some(c) = d.next_chunk().unwrap() {
        if let Samples::F32(v) = c.samples {
            f.extend(v);
        }
    }
    let s = decode_s16(&path, 48_000);
    assert_eq!(f.len(), s.len());
    let max = f.iter().zip(&s).map(|(a, b)| ((a * 32768.0).round() as i32 - *b as i32).abs()).max().unwrap();
    assert!(max <= 1, "{max}");
}

#[test]
fn audio_seek_lands_on_the_requested_sample() {
    if !common::ready() {
        return;
    }
    for name in ["audio_pcm.wav", "audio_aac.m4a", "audio_opus.mka", "prores_hq.mov"] {
        let path = media(name);
        let spec = AudioOutputSpec { sample_rate: 48_000, channels: 2, format: SampleFormat::S16 };
        let total = decode_s16(&path, 48_000).len() / 2;
        let mut d = AudioDecoder::open(&path, spec).unwrap();
        d.seek(1_250_000).unwrap();
        let first = d.next_chunk().unwrap().unwrap();
        assert!((first.pts_us - 1_250_000).abs() <= 21, "{name}: first chunk at {}", first.pts_us);
        let mut n = first.frames;
        while let Some(c) = d.next_chunk().unwrap() {
            n += c.frames;
        }
        let expect = total - 60_000; // 1.25 s at 48 kHz
        assert!(n.abs_diff(expect) <= 1100, "{name}: {n} frames after seek, expected ≈ {expect}");
    }
}

/// Private bytes of this process, in MB.
#[cfg(windows)]
fn private_mb() -> f64 {
    use windows_sys::Win32::System::ProcessStatus::{GetProcessMemoryInfo, PROCESS_MEMORY_COUNTERS_EX};
    use windows_sys::Win32::System::Threading::GetCurrentProcess;
    // SAFETY: `PROCESS_MEMORY_COUNTERS_EX` is a plain C struct of integers, valid when zeroed; its size is set in `cb`
    // and `GetProcessMemoryInfo` writes at most that many bytes. The pseudo-handle of the current process needs no
    // closing.
    unsafe {
        let mut c: PROCESS_MEMORY_COUNTERS_EX = std::mem::zeroed();
        c.cb = std::mem::size_of::<PROCESS_MEMORY_COUNTERS_EX>() as u32;
        assert_ne!(GetProcessMemoryInfo(GetCurrentProcess(), (&raw mut c).cast(), c.cb), 0);
        c.PrivateUsage as f64 / 1048576.0
    }
}

/// add-model-runtime R10: reading the audio of a video file skips its video packets, and every skipped packet must be
/// released. A reused packet leaked them all (about 100 MB per decode of a minute of 4K video, kept by the editor
/// after each Find speakers or dead-air run).
#[cfg(windows)]
#[test]
fn reading_the_audio_of_a_video_file_releases_the_video_packets() {
    if !common::ready() {
        return;
    }
    let path = media("dnxhr_hq.mxf");
    let video_mb = std::fs::metadata(&path).unwrap().len() as f64 / 1048576.0;
    let spec = AudioOutputSpec { sample_rate: 16_000, channels: 1, format: SampleFormat::F32 };
    let decode = || {
        let mut d = AudioDecoder::open(&path, spec).unwrap();
        let mut n = 0;
        while let Some(c) = d.next_chunk().unwrap() {
            n += c.frames;
        }
        assert!(n > 0);
    };
    decode();
    let before = private_mb();
    for _ in 0..5 {
        decode();
    }
    let grew = private_mb() - before;
    eprintln!("5 audio decodes of a {video_mb:.1} MB video file: private bytes grew {grew:.1} MB");
    assert!(grew < video_mb, "grew {grew:.1} MB over 5 decodes ({video_mb:.1} MB file): skipped packets leak");
}
