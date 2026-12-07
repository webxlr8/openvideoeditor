//! add-model-runtime R10: reading one stream of a file releases every packet of the other streams it skips. A reused
//! packet leaked them all (`av_read_frame` does not release the packet it is given). These tests measure this
//! process's memory, so they run one at a time in their own test binary.
#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    reason = "test code: a failure here is a failed test; clippy.toml only covers #[test] functions, not helpers"
)]
#![cfg(windows)]

mod common;

use std::sync::Mutex;

use common::media;
use ove_media::{
    AudioDecoder, AudioOutputSpec, DecoderOptions, FfmpegVideoDecoder, HwAccel, OutputFormat, SampleFormat,
    VideoDecoder,
};

/// One measurement at a time: the tests of this binary run on parallel threads.
static ONE: Mutex<()> = Mutex::new(());

fn native() -> DecoderOptions {
    DecoderOptions { hwaccel: HwAccel::Off, output: OutputFormat::Native, inject_hw_failure_after: None }
}

/// Private bytes of this process, in MB.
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
#[test]
fn reading_the_audio_of_a_video_file_releases_the_video_packets() {
    let _one = ONE.lock().unwrap_or_else(|e| e.into_inner());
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

/// Reading the video of a file with sound skips its audio packets, and every skipped packet must be released: the
/// player reads the same files again and again (seeks, loops, scrubbing). A reused packet leaked them all.
#[test]
fn reading_the_video_of_a_file_with_sound_keeps_memory_flat() {
    let _one = ONE.lock().unwrap_or_else(|e| e.into_inner());
    if !common::ready() {
        return;
    }
    let path = media("prores_hq.mov");
    let read = || {
        let mut d = FfmpegVideoDecoder::open(&path, native()).unwrap();
        let mut n = 0;
        while d.next_frame().unwrap().is_some() {
            n += 1;
        }
        assert!(n > 0);
    };
    read();
    let before = private_mb();
    let mut samples = Vec::new();
    for i in 0..40 {
        read();
        if i % 10 == 9 {
            samples.push(private_mb() - before);
        }
    }
    eprintln!("growth after 10, 20, 30, 40 reads of prores_hq.mov: {samples:.1?} MB");
    let grew = samples[samples.len() - 1];
    assert!(grew < 5.0, "private bytes grew {grew:.1} MB over 40 reads: skipped packets leak ({samples:.1?})");
}
