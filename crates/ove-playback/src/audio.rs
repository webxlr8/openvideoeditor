//! Audio ring shared between the engine (producer) and the device callback (consumer), with the clock bookkeeping
//! that makes audio the master clock.

use std::collections::VecDeque;
use std::sync::{Arc, Mutex};

use crate::clock::{AudioPosition, Micros};

#[derive(Debug)]
struct Ring {
    buf: VecDeque<f32>,
    /// Media time of the front sample.
    front_us: Option<Micros>,
    rate: u32,
    channels: u16,
    volume: f32,
    muted: bool,
    paused: bool,
    latency_us: Micros,
    position: Option<AudioPosition>,
    underruns: u64,
    /// Media time per device time: the playback rate the queued audio was resampled for.
    speed: f64,
    /// The producer has no more audio for this run (the end of the sound): see [`AudioRing::set_ended`].
    ended: bool,
}

/// Cloneable handle; all clones share one ring.
#[derive(Debug, Clone)]
pub struct AudioRing(Arc<Mutex<Ring>>);

impl AudioRing {
    pub fn new(rate: u32, channels: u16) -> Self {
        AudioRing(Arc::new(Mutex::new(Ring {
            buf: VecDeque::new(),
            front_us: None,
            rate,
            channels,
            volume: 1.0,
            muted: false,
            paused: true,
            latency_us: 0,
            position: None,
            underruns: 0,
            speed: 1.0,
            ended: false,
        })))
    }

    fn lock(&self) -> std::sync::MutexGuard<'_, Ring> {
        // A panic while holding the lock cannot leave the ring inconsistent: recover the data.
        self.0.lock().unwrap_or_else(|e| e.into_inner())
    }

    pub fn format(&self) -> (u32, u16) {
        let r = self.lock();
        (r.rate, r.channels)
    }

    /// Device format changed (new output device): drop queued audio; the producer must re-decode in the new format.
    pub fn set_format(&self, rate: u32, channels: u16) {
        let mut r = self.lock();
        r.rate = rate;
        r.channels = channels;
        r.buf.clear();
        r.front_us = None;
        r.position = None;
    }

    /// The producer reached the end of the sound. Once the queue runs dry the last position is kept, so the clock goes
    /// on in wall time and playback reaches the end of the picture (or loops) when the sound ends first. Before the
    /// end, an empty queue is a stall and the clock waits for the sound. [`AudioRing::clear`] resets it.
    pub fn set_ended(&self) {
        self.lock().ended = true;
    }

    // --- producer side -------------------------------------------------------------------------------------------

    /// Append interleaved samples starting at media time `pts_us`. A discontinuity re-bases the ring.
    pub fn push(&self, pts_us: Micros, samples: &[f32]) {
        let mut r = self.lock();
        if r.front_us.is_none() || r.buf.is_empty() {
            r.front_us = Some(pts_us);
        }
        r.buf.extend(samples.iter().copied());
    }

    /// Scrub: replaces the queued audio with `grain` (48 kHz stereo frames in the ring's format) for media time
    /// `pts_us`, fading the queued audio out first ([`crate::scrub::splice`]) so the cut makes no click.
    pub fn splice_grain(&self, pts_us: Micros, grain: &[f32]) {
        let mut r = self.lock();
        let queued: Vec<f32> =
            r.buf.iter().take(crate::scrub::SPLICE_FADE_FRAMES * r.channels as usize).copied().collect();
        let joined = crate::scrub::splice(&queued, grain);
        r.buf.clear();
        r.buf.extend(joined);
        r.front_us = Some(pts_us);
    }

    pub fn clear(&self) {
        let mut r = self.lock();
        r.buf.clear();
        r.front_us = None;
        r.position = None;
        r.ended = false;
    }

    /// Queued duration (µs).
    pub fn queued_us(&self) -> Micros {
        let r = self.lock();
        (r.buf.len() / r.channels.max(1) as usize) as Micros * 1_000_000 / r.rate.max(1) as Micros
    }

    /// Media time just after the last queued sample (where the producer continues).
    pub fn end_us(&self) -> Option<Micros> {
        let r = self.lock();
        let device = (r.buf.len() / r.channels.max(1) as usize) as Micros * 1_000_000 / r.rate.max(1) as Micros;
        r.front_us.map(|f| f + (device as f64 * r.speed).round() as Micros)
    }

    /// The playback rate the producer resamples for (media seconds per device second). Queued audio is dropped.
    pub fn set_speed(&self, speed: f64) {
        let mut r = self.lock();
        let speed = if speed.is_finite() && speed > 0.0 { speed } else { 1.0 };
        if r.speed != speed {
            r.speed = speed;
            r.buf.clear();
            r.front_us = None;
            r.position = None;
        }
    }

    pub fn speed(&self) -> f64 {
        self.lock().speed
    }

    pub fn set_volume(&self, v: f32) {
        self.lock().volume = v.clamp(0.0, 2.0);
    }

    pub fn set_muted(&self, m: bool) {
        self.lock().muted = m;
    }

    /// Paused: the callback outputs silence and does not consume (clock stops).
    pub fn set_paused(&self, p: bool) {
        let mut r = self.lock();
        r.paused = p;
        r.position = None;
    }

    pub fn position(&self) -> Option<AudioPosition> {
        self.lock().position
    }

    pub fn underruns(&self) -> u64 {
        self.lock().underruns
    }

    // --- consumer side (device callback) -------------------------------------------------------------------------

    /// Fill `out` (interleaved, device format) at wall time `wall_us`, with `latency_us` until it is heard.
    pub fn fill(&self, out: &mut [f32], wall_us: Micros, latency_us: Micros) {
        let mut r = self.lock();
        r.latency_us = latency_us;
        if r.paused {
            out.fill(0.0);
            return;
        }
        let Some(front) = r.front_us else {
            out.fill(0.0);
            return;
        };
        if r.ended && r.buf.is_empty() {
            out.fill(0.0);
            return;
        }
        r.position = Some(AudioPosition { media_us: front, at_wall_us: wall_us, latency_us });
        let gain = if r.muted { 0.0 } else { r.volume };
        let n = out.len().min(r.buf.len());
        for (o, s) in out.iter_mut().zip(r.buf.drain(..n)) {
            *o = s * gain;
        }
        if n < out.len() {
            r.underruns += 1;
            out[n..].fill(0.0);
        }
        let frames = (n / r.channels.max(1) as usize) as Micros;
        let rate = r.rate.max(1) as Micros;
        let device = frames * 1_000_000 / rate;
        r.front_us = Some(front + (device as f64 * r.speed).round() as Micros);
    }
}

/// Resamples interleaved audio of `channels` channels for playback at `rate` (linear interpolation): `n` frames
/// become `n / rate` frames, so they play `rate` times faster (and higher, as a tape would). Rate 1 is a copy.
pub fn retime(samples: &[f32], channels: usize, rate: f64) -> Vec<f32> {
    let ch = channels.max(1);
    let frames = samples.len() / ch;
    if frames == 0 || !rate.is_finite() || rate <= 0.0 || (rate - 1.0).abs() < 1e-9 {
        return samples.to_vec();
    }
    let out_frames = ((frames as f64) / rate).round().max(1.0) as usize;
    let mut out = Vec::with_capacity(out_frames * ch);
    for i in 0..out_frames {
        let pos = i as f64 * rate;
        let i0 = (pos.floor() as usize).min(frames - 1);
        let i1 = (i0 + 1).min(frames - 1);
        let f = (pos - i0 as f64) as f32;
        for c in 0..ch {
            let (a, b) = (samples[i0 * ch + c], samples[i1 * ch + c]);
            out.push(a + (b - a) * f);
        }
    }
    out
}

/// Whether audio is heard at a playback rate. Only 1× is: a pitch-kept time stretcher waits for a licence decision
/// (add-workspace-modes-and-background-access D2, task 2.3), and resampled audio at another rate plays at the wrong
/// pitch, so it is muted and the interface says so.
pub fn audible_at_rate(rate: f64) -> bool {
    (rate - 1.0).abs() < 1e-9
}

/// What the device plays for `samples` at a playback rate: the samples at 1×; at another rate, silence of the
/// retimed length (`n / rate` frames), so the audio clock still runs at the rate and the picture stays in sync.
pub fn playback_audio(samples: &[f32], channels: usize, rate: f64) -> Vec<f32> {
    if audible_at_rate(rate) {
        return samples.to_vec();
    }
    let mut out = retime(samples, channels, rate);
    out.fill(0.0);
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn audio_is_muted_at_rates_other_than_one_but_keeps_the_retimed_length() {
        let tone: Vec<f32> = (0..4800).flat_map(|i| [(i as f32 * 0.05).sin(), (i as f32 * 0.05).cos()]).collect();
        assert_eq!(playback_audio(&tone, 2, 1.0), tone, "1× plays the samples");
        for rate in [0.5, 1.25, 1.5, 2.0] {
            let out = playback_audio(&tone, 2, rate);
            assert_eq!(out.len(), retime(&tone, 2, rate).len(), "{rate}× keeps the retimed length");
            assert!(out.iter().all(|s| *s == 0.0), "{rate}× is silent");
            assert!(!audible_at_rate(rate));
        }
        assert!(audible_at_rate(1.0));
    }

    #[test]
    fn retime_shortens_by_the_rate_and_the_ring_counts_media_time() {
        let ramp: Vec<f32> = (0..1000).flat_map(|i| [i as f32, -(i as f32)]).collect();
        let fast = retime(&ramp, 2, 1.5);
        assert_eq!(fast.len(), 2 * 667);
        assert_eq!((fast[2], fast[3]), (1.5, -1.5));
        assert_eq!(retime(&ramp, 2, 0.5).len(), 4000);
        assert_eq!(retime(&ramp, 2, 1.0), ramp);
        // 1 kHz mono at 1.5x: 100 device samples are 150 ms of media.
        let ring = AudioRing::new(1000, 1);
        ring.set_speed(1.5);
        ring.push(0, &[0.0; 100]);
        assert_eq!(ring.end_us(), Some(150_000));
        ring.set_paused(false);
        let mut out = [0.0f32; 10];
        ring.fill(&mut out, 0, 0);
        assert_eq!(ring.end_us(), Some(150_000));
        ring.fill(&mut out, 10_000, 0);
        assert_eq!(ring.position().unwrap().media_us, 15_000);
    }

    #[test]
    fn fill_consumes_and_reports_position() {
        let ring = AudioRing::new(1000, 1); // 1 kHz mono: one sample = 1 ms
        ring.push(500_000, &[0.5; 100]);
        let mut out = [1.0f32; 10];
        ring.fill(&mut out, 0, 0);
        assert_eq!(out, [0.0; 10], "paused: silence");
        assert!(ring.position().is_none());
        ring.set_paused(false);
        ring.fill(&mut out, 7_000, 20_000);
        assert_eq!(out, [0.5; 10]);
        let p = ring.position().unwrap();
        assert_eq!((p.media_us, p.at_wall_us, p.latency_us), (500_000, 7_000, 20_000));
        assert_eq!(ring.end_us(), Some(600_000));
        assert_eq!(ring.queued_us(), 90_000);
        ring.fill(&mut out, 17_000, 20_000);
        assert_eq!(ring.position().unwrap().media_us, 510_000);
    }

    /// When the sound has ended and the queue is empty, the last position is kept, so the time heard follows the wall
    /// clock (playback reaches the end of a picture that is longer than its sound); before the end, an empty queue is
    /// a stall and the position is re-stamped (the clock waits); a clear starts over.
    #[test]
    fn after_the_sound_ends_the_clock_keeps_going() {
        let ring = AudioRing::new(1000, 1);
        ring.set_paused(false);
        ring.push(0, &[0.5; 10]);
        let mut out = [1.0f32; 10];
        ring.fill(&mut out, 0, 0);
        // A stall: each callback with an empty queue re-stamps the position at the end of what was played.
        ring.fill(&mut out, 10_000, 0);
        assert_eq!(ring.position().unwrap().heard_at(30_000), 30_000);
        let stalled = ring.position().unwrap();
        ring.fill(&mut out, 30_000, 0);
        assert_eq!(ring.position().unwrap().heard_at(30_000), stalled.media_us, "a stall holds the clock");
        // The end of the sound: the position is kept and the heard time goes on.
        ring.set_ended();
        let last = ring.position().unwrap();
        ring.fill(&mut out, 50_000, 0);
        assert_eq!(out, [0.0; 10]);
        assert_eq!(ring.position(), Some(last));
        assert_eq!(last.heard_at(80_000), last.media_us + 50_000);
        ring.clear();
        ring.push(0, &[0.5; 10]);
        ring.fill(&mut out, 90_000, 0);
        ring.fill(&mut out, 100_000, 0);
        assert_eq!(ring.position().unwrap().at_wall_us, 100_000, "a clear starts a new run");
    }

    #[test]
    fn volume_mute_underrun() {
        let ring = AudioRing::new(1000, 2);
        ring.set_paused(false);
        ring.push(0, &[1.0; 8]);
        ring.set_volume(0.5);
        let mut out = [9.0f32; 4];
        ring.fill(&mut out, 0, 0);
        assert_eq!(out, [0.5; 4]);
        ring.set_muted(true);
        ring.fill(&mut out, 0, 0);
        assert_eq!(out, [0.0; 4], "muted still consumes (clock keeps running)");
        assert_eq!(ring.queued_us(), 0);
        ring.fill(&mut out, 0, 0);
        assert_eq!(ring.underruns(), 1);
    }

    #[test]
    fn clear_and_format_change() {
        let ring = AudioRing::new(48_000, 2);
        ring.push(0, &[0.1; 960]);
        ring.clear();
        assert_eq!(ring.queued_us(), 0);
        assert_eq!(ring.end_us(), None);
        ring.push(1_000_000, &[0.1; 960]);
        ring.set_format(44_100, 2);
        assert_eq!(ring.format(), (44_100, 2));
        assert_eq!(ring.queued_us(), 0);
    }
}
