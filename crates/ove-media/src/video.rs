//! Video decoding: one FFmpeg decoder per open file, hardware first, exact seeking, frame conversion.

use std::collections::VecDeque;
use std::path::{Path, PathBuf};
use std::ptr;

use ffmpeg_the_third::ffi;
use ffmpeg_the_third::frame::Video as AvFrame;
use ffmpeg_the_third::media::Type as MediaType;
use ffmpeg_the_third::{Error as AvError, Packet};

use crate::convert::Transfer;
use crate::error::{MediaError, Result};
use crate::frame::{DecodePath, OutputFormat, PixelFormat, Plane, VideoFrame};
use crate::util::{Micros, NOPTS, Rational, check_online, open_input, ts_to_us, us_to_ts};

/// A source of decoded video frames in presentation order, with exact seeking.
///
/// `seek(t)` positions the decoder so that the next `next_frame()` returns the frame whose presentation interval
/// contains `t` (the frame with the largest pts ≤ t; the first frame if `t` precedes it), followed by the frames
/// after it in order.
pub trait VideoDecoder: Send {
    fn next_frame(&mut self) -> Result<Option<VideoFrame>>;
    /// The next frame whose interval ends after `min_end_us`: frames that end at or before it may be decoded and
    /// dropped without being converted (a reader that jumped ahead does not pay for the frames it skips). Frames of
    /// unknown duration are returned, and so is the last frame of the stream when every frame left was skipped.
    fn next_frame_from(&mut self, min_end_us: Micros) -> Result<Option<VideoFrame>> {
        let _ = min_end_us;
        self.next_frame()
    }
    fn seek(&mut self, t_us: Micros) -> Result<()>;
    fn decode_path(&self) -> DecodePath;
}

/// Hardware acceleration preference.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub enum HwAccel {
    /// The platform decoder: VideoToolbox on macOS, D3D11VA on Windows; none elsewhere.
    #[default]
    Auto,
    Off,
    /// A named FFmpeg device type (`vaapi`, `cuda`, …) — development only.
    Named(String),
}

impl HwAccel {
    /// `Auto`, overridden by `OVE_HWACCEL=off|<device>` for diagnostics.
    pub fn from_env() -> HwAccel {
        match std::env::var("OVE_HWACCEL").ok().as_deref() {
            None | Some("") | Some("auto") => HwAccel::Auto,
            Some("off") | Some("none") | Some("software") => HwAccel::Off,
            Some(name) => HwAccel::Named(name.to_string()),
        }
    }

    fn device_name(&self) -> Option<&str> {
        match self {
            HwAccel::Off => None,
            HwAccel::Named(n) => Some(n),
            HwAccel::Auto => {
                if cfg!(target_os = "macos") {
                    Some("videotoolbox")
                } else if cfg!(target_os = "windows") {
                    Some("d3d11va")
                } else {
                    None
                }
            }
        }
    }
}

#[derive(Debug, Clone, Default)]
pub struct DecoderOptions {
    pub hwaccel: HwAccel,
    pub output: OutputFormat,
    /// Fault injection for tests: on the hardware path, fail with a hardware error when this many frames have been
    /// returned. Lets the mid-stream fallback be exercised on real hardware.
    pub inject_hw_failure_after: Option<u64>,
}

struct HwDevice {
    device: *mut ffi::AVBufferRef,
    pix_fmt: ffi::AVPixelFormat,
    api: String,
}

// SAFETY: `device` is a counted reference to an AVHWDeviceContext, which FFmpeg allows to be used and released
// from any thread. `HwDevice` holds its own reference, is not `Clone`, and only reads the pointer (to hand it to
// `av_buffer_ref`) or releases it in `drop`, so moving it between threads cannot race.
unsafe impl Send for HwDevice {}

impl Drop for HwDevice {
    fn drop(&mut self) {
        // SAFETY: `self.device` is the one reference `av_hwdevice_ctx_create` gave us; it is released exactly once,
        // here (`av_buffer_unref` nulls the pointer). Codec contexts that use the device hold their own references.
        unsafe { ffi::av_buffer_unref(&mut self.device) };
    }
}

struct RawFrame {
    frame: AvFrame,
    pts_us: Micros,
    dur_us: Micros,
}

/// FFmpeg-backed decoder for the best video stream of a file.
pub struct FfmpegVideoDecoder {
    path: PathBuf,
    input: ffmpeg_the_third::format::context::Input,
    stream_index: usize,
    tb: Rational,
    start_ts: i64,
    dec: ffmpeg_the_third::decoder::Video,
    hw: Option<HwDevice>,
    hw_active: bool,
    hw_fallback_reason: Option<String>,
    opts: DecoderOptions,
    sws: Sws,
    pending: VecDeque<RawFrame>,
    demux_eof: bool,
    eof_sent: bool,
    last_pts: Option<Micros>,
    frames_out: u64,
    reads_since_check: u32,
    /// Frames the decoder produced (decode work, for derivative tasks that try to do little of it).
    frames_decoded: u64,
}

impl FfmpegVideoDecoder {
    pub fn open(path: &Path, opts: DecoderOptions) -> Result<Self> {
        let input = open_input(path)?;
        let st = input.streams().best(MediaType::Video).ok_or(MediaError::NoStream("video"))?;
        let stream_index = st.index();
        let tb: Rational = st.time_base().into();
        let start = st.start_time();
        let start_ts = if start == NOPTS { 0 } else { start };
        let mut ctx = ffmpeg_the_third::codec::context::Context::from_parameters(st.parameters())
            .map_err(|e| MediaError::from_open(path, e))?;

        // SAFETY: `ctx` owns a valid AVCodecContext (from_parameters succeeded) that has not been opened yet, so
        // the pointer is non-null and exclusively ours; these are plain-data fields read when it is opened.
        unsafe {
            let c = ctx.as_mut_ptr();
            (*c).thread_type = ffi::FF_THREAD_FRAME | ffi::FF_THREAD_SLICE;
            (*c).pkt_timebase = ffi::AVRational { num: tb.num, den: tb.den };
        }
        let codec_id = ctx.id();
        // SAFETY: `ctx` owns a valid AVCodecContext; `pix_fmt` is a plain-data field copied from the stream.
        let src_fmt = unsafe { (*ctx.as_ptr()).pix_fmt };
        let mut hw_fallback_reason = None;
        let declined = opts.hwaccel.device_name().and_then(|name| software_only(name, codec_id.into(), src_fmt));
        let hw = match opts.hwaccel.device_name() {
            None => None,
            Some(_) if declined.is_some() => {
                hw_fallback_reason = declined.map(str::to_string);
                None
            }
            Some(name) => match create_hw_device(name, codec_id.into(), hw_decoder_name(codec_id.into())) {
                Ok(dev) => {
                    // SAFETY: `ctx` is a valid, unopened codec context we own and `dev.device` a live device
                    // reference; the context gets a new reference of its own (freed with the context) and the
                    // field was null before, so nothing leaks.
                    unsafe { (*ctx.as_mut_ptr()).hw_device_ctx = ffi::av_buffer_ref(dev.device) };
                    Some(dev)
                }
                Err(reason) => {
                    hw_fallback_reason = Some(reason);
                    None
                }
            },
        };

        // SAFETY: `ctx` is still the valid, unopened codec context we own; `width`/`height` were copied from the
        // stream parameters and `thread_count` is read when it is opened.
        unsafe {
            let c = ctx.as_mut_ptr();
            (*c).thread_count = decoder_threads(hw.is_some(), i64::from((*c).width) * i64::from((*c).height));
        }
        // On the hardware path, open the decoder the device's configuration was found on (see `hw_decoder_name`).
        let hw_codec =
            hw.as_ref().and(hw_decoder_name(codec_id.into())).and_then(ffmpeg_the_third::decoder::find_by_name);
        let opened = match hw_codec {
            Some(codec) => ctx.decoder().open_as(codec).and_then(|o| o.video()),
            None => ctx.decoder().video(),
        };
        let dec = opened.map_err(|e| match e {
            AvError::DecoderNotFound => MediaError::Unsupported {
                path: path.to_owned(),
                reason: format!("no decoder for {}", crate::util::codec_name(codec_id.into())),
            },
            e => MediaError::from_open(path, e),
        })?;

        Ok(FfmpegVideoDecoder {
            path: path.to_owned(),
            input,
            stream_index,
            tb,
            start_ts,
            dec,
            hw_active: hw.is_some(),
            hw,
            hw_fallback_reason,
            opts,
            sws: Sws::default(),
            pending: VecDeque::new(),
            demux_eof: false,
            eof_sent: false,
            last_pts: None,
            frames_out: 0,
            reads_since_check: 0,
            frames_decoded: 0,
        })
    }

    /// Why the hardware path is not in use, if it is not.
    pub fn hw_fallback_reason(&self) -> Option<&str> {
        self.hw_fallback_reason.as_deref()
    }

    /// For derivative work (skim sheets): skip decoding frames no other frame refers to (most B-frames). Their
    /// output is dropped, so the decoder does less work; frames it still returns are unchanged.
    pub fn skip_non_reference(&mut self, skip: bool) {
        let discard = if skip { ffi::AVDiscard::NONREF } else { ffi::AVDiscard::DEFAULT };
        // SAFETY: `self.dec` owns an open AVCodecContext for as long as `self` lives; `skip_frame` is a plain-data
        // field the decoder reads per frame and the user may change between frames.
        unsafe { (*self.dec.as_mut_ptr()).skip_frame = discard };
    }

    /// Frames decoded so far (including any a seek decoded on the way to its target).
    pub fn frames_decoded(&self) -> u64 {
        self.frames_decoded
    }

    /// The time of the keyframe at or before `t_us`, from the container's index (`None` when the container has no
    /// index entry there).
    pub fn keyframe_before(&mut self, t_us: Micros) -> Option<Micros> {
        let ts = self.start_ts + us_to_ts(t_us, self.tb);
        // SAFETY: `self.input` owns an open AVFormatContext and `stream_index` is one of its streams, so the stream
        // pointer is valid; the index functions only read the stream's index and return null or a pointer into it,
        // read before anything can change it.
        unsafe {
            let st = *(*self.input.as_mut_ptr()).streams.add(self.stream_index);
            let i = ffi::av_index_search_timestamp(st, ts, ffi::AVSEEK_FLAG_BACKWARD);
            if i < 0 {
                return None;
            }
            let e = ffi::avformat_index_get_entry(st, i);
            if e.is_null() {
                return None;
            }
            Some(ts_to_us((*e).timestamp - self.start_ts, self.tb))
        }
    }

    /// Jumps to the keyframe at or before `t_us` without decoding up to `t_us` (unlike [`VideoDecoder::seek`]): the
    /// next frame returned is that keyframe or a frame shortly after it.
    pub fn seek_keyframe(&mut self, t_us: Micros) -> Result<()> {
        let ts = self.start_ts + us_to_ts(t_us.max(0), self.tb);
        self.seek_container(ts)
    }

    fn hw_or_decode(&self, e: AvError) -> MediaError {
        if self.hw_active { MediaError::Hardware(e.to_string()) } else { MediaError::Decode(e.to_string()) }
    }

    /// Feed one packet of our stream to the decoder (or EOF). Returns false when nothing more can be fed.
    fn feed(&mut self) -> Result<bool> {
        if self.demux_eof {
            if !self.eof_sent {
                self.eof_sent = true;
                let _ = self.dec.send_eof();
                return Ok(true);
            }
            return Ok(false);
        }
        loop {
            // A new packet per read: `av_read_frame` overwrites the packet it is given without releasing it, so a
            // reused one leaked every skipped packet (the audio stream's, and damaged video packets).
            let mut packet = Packet::empty();
            self.reads_since_check += 1;
            if self.reads_since_check >= 32 {
                self.reads_since_check = 0;
                check_online(&self.path)?;
            }
            match packet.read(&mut self.input) {
                Ok(()) => {
                    if packet.stream() != self.stream_index {
                        continue;
                    }
                    match self.dec.send_packet(&packet) {
                        Ok(()) => return Ok(true),
                        Err(AvError::InvalidData) if !self.hw_active => continue, // damaged packet: skip it
                        Err(AvError::Other { errno }) if errno == libc::EAGAIN => {
                            // Decoder full: caller drains frames first. Keep the packet by re-sending after drain.
                            return Err(MediaError::Decode("decoder refused input while full".into()));
                        }
                        Err(e) => return Err(self.hw_or_decode(e)),
                    }
                }
                Err(AvError::Eof) => {
                    self.demux_eof = true;
                    return self.feed();
                }
                Err(e) => {
                    // Read errors: the file went away (offline) or it is truncated/damaged (treat as end).
                    check_online(&self.path)?;
                    if matches!(e, AvError::Other { .. }) && !self.path.exists() {
                        return Err(MediaError::Offline { path: self.path.clone(), reason: e.to_string() });
                    }
                    self.demux_eof = true;
                    return self.feed();
                }
            }
        }
    }

    fn decode_raw(&mut self) -> Result<Option<RawFrame>> {
        loop {
            let mut f = AvFrame::empty();
            match self.dec.receive_frame(&mut f) {
                Ok(()) => {
                    self.frames_decoded += 1;
                    // SAFETY: `receive_frame` succeeded, so `f` owns a valid AVFrame; these are plain-data reads.
                    let (best, dur, fmt) = unsafe {
                        let p = f.as_ptr();
                        ((*p).best_effort_timestamp, (*p).duration, (*p).format)
                    };
                    // The frame's own timestamp when it has one. `best_effort_timestamp` is FFmpeg's guess and switches
                    // to the decode timestamp when its heuristic finds the presentation timestamps faulty; with
                    // B-frames that is the reorder delay off (CI's clips from a newer x264: a seek to frame 180 showed
                    // frame 184). The guess is only for streams without timestamps.
                    let ts = f.pts().or((best != NOPTS).then_some(best));
                    let pts_us = match ts {
                        Some(ts) => ts_to_us(ts - self.start_ts, self.tb),
                        None => self.last_pts.map(|p| p + 1).unwrap_or(0),
                    };
                    if let Some(hw) = &self.hw
                        && self.hw_active
                        && fmt != hw.pix_fmt.0
                    {
                        // The platform decoder declined this stream (e.g. HEVC 4:2:2 on a GPU without it) and FFmpeg
                        // went on in software inside this context, with the hardware path's thread count. Report it as
                        // a hardware failure instead: `open_video`'s fallback reopens a software decoder (full thread
                        // count) at the same position.
                        self.hw_active = false;
                        let reason = "stream not supported by the hardware decoder";
                        self.hw_fallback_reason = Some(reason.into());
                        return Err(MediaError::Hardware(reason.into()));
                    }
                    let dur_us = if dur > 0 { ts_to_us(dur, self.tb) } else { 0 };
                    return Ok(Some(RawFrame { frame: f, pts_us, dur_us }));
                }
                Err(AvError::Other { errno }) if errno == libc::EAGAIN => {
                    if !self.feed()? {
                        return Ok(None);
                    }
                }
                Err(AvError::Eof) => return Ok(None),
                Err(AvError::InvalidData) if !self.hw_active => continue,
                Err(e) => return Err(self.hw_or_decode(e)),
            }
        }
    }

    fn convert(&mut self, raw: RawFrame) -> Result<VideoFrame> {
        let mut copies = 1;
        let mut frame = raw.frame;
        // SAFETY: `frame` owns a valid decoded AVFrame; `format` is a plain-data field.
        let fmt = unsafe { (*frame.as_ptr()).format };
        let is_hw = self.hw.as_ref().is_some_and(|h| fmt == h.pix_fmt.0);
        if is_hw {
            let mut sw = AvFrame::empty();
            // SAFETY: `frame` is a valid hardware frame (its format is the device's) and `sw` a valid empty frame
            // we own; `av_hwframe_transfer_data` allocates `sw`'s buffers, and props are copied only on success.
            let r = unsafe {
                let r = ffi::av_hwframe_transfer_data(sw.as_mut_ptr(), frame.as_ptr(), 0);
                if r >= 0 {
                    ffi::av_frame_copy_props(sw.as_mut_ptr(), frame.as_ptr());
                }
                r
            };
            if r < 0 {
                return Err(MediaError::Hardware(AvError::from(r).to_string()));
            }
            frame = sw;
            copies += 1;
        }
        let path = if is_hw {
            DecodePath::Hardware(self.hw.as_ref().map(|h| h.api.clone()).unwrap_or_default())
        } else {
            DecodePath::Software
        };
        let (w, h) = (frame.width(), frame.height());
        // SAFETY: `frame` owns a valid AVFrame; `format` is a plain-data field.
        let src_fmt = ffi::AVPixelFormat(unsafe { (*frame.as_ptr()).format });
        // SAFETY: `frame` owns a valid AVFrame for the duration of the call (the contract of `color_info`).
        let mut color = unsafe { crate::convert::color_info(frame.as_ptr()) };
        let hdr = color.transfer != Transfer::Sdr;
        let (format, planes) = match self.opts.output {
            OutputFormat::Native => {
                let name = crate::util::pix_fmt_info(src_fmt).map(|i| i.name).unwrap_or_default();
                (PixelFormat::Native(name), pack_planes(&frame, src_fmt)?)
            }
            OutputFormat::Display if hdr => {
                copies += 1;
                self.rgba(&frame, src_fmt, w, h, &mut color)?
            }
            OutputFormat::Display | OutputFormat::DisplayHdr => {
                if src_fmt == ffi::AVPixelFormat::NV12 {
                    (PixelFormat::Nv12, pack_planes(&frame, src_fmt)?)
                } else if src_fmt == ffi::AVPixelFormat::P010LE {
                    (PixelFormat::P010, pack_planes(&frame, src_fmt)?)
                // SAFETY: `frame` is a valid software frame in CPU memory (hardware frames were transferred above)
                // and outlives the call (the contract of `to_semiplanar`).
                } else if let Some(out) = unsafe { crate::convert::to_semiplanar(frame.as_ptr()) } {
                    out
                // SAFETY: as above: a valid CPU frame that outlives the call.
                } else if let Some(out) = unsafe { crate::convert::semiplanar_422_to_420(frame.as_ptr()) } {
                    out
                } else {
                    copies += 1;
                    let target = ffi::AVPixelFormat::RGBA;
                    let out = self.sws.convert(&frame, src_fmt, target, w, h)?;
                    (PixelFormat::Rgba8, pack_planes(&out, target)?)
                }
            }
            OutputFormat::Rgba { max_width, max_height } => {
                let fit = |limit: u32, v: u32| if limit == 0 { 1.0 } else { (limit as f64 / v as f64).min(1.0) };
                let s = fit(max_width, w).min(fit(max_height, h));
                let (ow, oh) = (((w as f64 * s).round() as u32).max(1), ((h as f64 * s).round() as u32).max(1));
                copies += 1;
                self.rgba(&frame, src_fmt, ow, oh, &mut color)?
            }
        };
        let (w, h) = match format {
            PixelFormat::Rgba8 => (planes[0].width, planes[0].height),
            _ => (w, h),
        };
        Ok(VideoFrame {
            color,
            pts_us: raw.pts_us,
            duration_us: raw.dur_us,
            width: w,
            height: h,
            format,
            planes,
            decode_path: path,
            copies,
        })
    }

    /// RGBA8 at `ow`×`oh`: HDR (PQ/HLG) is tone-mapped to SDR BT.709, everything else goes through swscale.
    fn rgba(
        &mut self,
        frame: &AvFrame,
        src_fmt: ffi::AVPixelFormat,
        ow: u32,
        oh: u32,
        color: &mut crate::convert::ColorInfo,
    ) -> Result<(PixelFormat, Vec<Plane>)> {
        if color.transfer != Transfer::Sdr {
            let scaled;
            let (w, h) = (frame.width(), frame.height());
            // SAFETY: `frame` (a software frame) and `scaled` (allocated by swscale) are valid CPU frames, and the
            // returned view borrows one of them; both outlive `src`, which is used only within this function
            // (the contract of `yuv_source`).
            let src = unsafe {
                match crate::convert::yuv_source(frame.as_ptr()) {
                    Some(src) if (ow, oh) == (w, h) => Some(src),
                    _ => {
                        // Scale (and widen other layouts) in Y'CbCr first, so only output pixels are tone-mapped.
                        let target = ffi::AVPixelFormat::YUV444P16LE;
                        scaled = self.sws.convert_yuv(frame, src_fmt, target, ow, oh)?;
                        crate::convert::yuv_source(scaled.as_ptr())
                    }
                }
            };
            if let Some(src) = src {
                let (kr, kb) = color.matrix.coefficients();
                let params = crate::tonemap::YuvParams { kr, kb, full_range: color.full_range };
                let mut data = vec![0u8; src.width * src.height * 4];
                crate::tonemap::tone_map_yuv(&src, params, color.transfer, color.bt2020_primaries, &mut data);
                color.transfer = Transfer::Sdr;
                let plane = Plane { data, stride: src.width * 4, width: src.width as u32, height: src.height as u32 };
                return Ok((PixelFormat::Rgba8, vec![plane]));
            }
        }
        let data = self.sws.convert_rgba(frame, src_fmt, ow, oh)?;
        let plane = Plane { data, stride: ow as usize * 4, width: ow, height: oh };
        Ok((PixelFormat::Rgba8, vec![plane]))
    }

    fn next_raw(&mut self) -> Result<Option<RawFrame>> {
        if let Some(f) = self.pending.pop_front() {
            return Ok(Some(f));
        }
        self.decode_raw()
    }

    fn reset_decoder(&mut self) {
        self.dec.flush();
        self.pending.clear();
        self.demux_eof = false;
        self.eof_sent = false;
    }

    fn seek_container(&mut self, ts: i64) -> Result<()> {
        // SAFETY: `self.input` owns an open AVFormatContext for as long as `self` lives and `stream_index` is one
        // of its streams; the call only takes plain values besides the context.
        let r =
            unsafe { ffi::avformat_seek_file(self.input.as_mut_ptr(), self.stream_index as i32, i64::MIN, ts, ts, 0) };
        if r < 0 {
            // Some demuxers only support backward seeking by timestamp.
            // SAFETY: same context and stream as the `avformat_seek_file` call above.
            let r2 = unsafe {
                ffi::av_seek_frame(self.input.as_mut_ptr(), self.stream_index as i32, ts, ffi::AVSEEK_FLAG_BACKWARD)
            };
            if r2 < 0 {
                check_online(&self.path)?;
                return Err(MediaError::Decode(format!("seek failed: {}", AvError::from(r2))));
            }
        }
        self.reset_decoder();
        Ok(())
    }
}

impl VideoDecoder for FfmpegVideoDecoder {
    fn next_frame(&mut self) -> Result<Option<VideoFrame>> {
        self.next_frame_from(Micros::MIN)
    }

    fn next_frame_from(&mut self, min_end_us: Micros) -> Result<Option<VideoFrame>> {
        use crate::stages::{Stage, time};
        // The last frame skipped: returned after all at the end of the stream, where readers hold the last frame.
        let mut skipped: Option<RawFrame> = None;
        loop {
            if let Some(k) = self.opts.inject_hw_failure_after
                && self.hw_active
                && self.frames_out >= k
            {
                return Err(MediaError::Hardware(format!("injected failure after {k} frames")));
            }
            let Some(raw) = time(Stage::Decode, || self.next_raw())? else {
                return match skipped {
                    Some(last) => time(Stage::Scale, || self.convert(last)).map(Some),
                    None => Ok(None),
                };
            };
            self.last_pts = Some(raw.pts_us);
            self.frames_out += 1;
            if raw.dur_us > 0 && raw.pts_us.saturating_add(raw.dur_us) <= min_end_us {
                skipped = Some(raw);
                continue;
            }
            // The copy back from a hardware decoder happens in `convert` and is counted as scaling.
            return time(Stage::Scale, || self.convert(raw)).map(Some);
        }
    }

    fn seek(&mut self, t_us: Micros) -> Result<()> {
        let target = self.start_ts + us_to_ts(t_us, self.tb);
        let mut back_us: Micros = 0;
        for _ in 0..12 {
            let seek_ts = target - us_to_ts(back_us, self.tb);
            let at_start = seek_ts <= self.start_ts;
            self.seek_container(if at_start { self.start_ts.min(seek_ts) } else { seek_ts })?;
            let mut before: Option<RawFrame> = None;
            let mut after: Option<RawFrame> = None;
            while let Some(f) = self.decode_raw()? {
                if f.pts_us <= t_us {
                    before = Some(f);
                } else {
                    after = Some(f);
                    break;
                }
            }
            match (before, after) {
                (Some(b), a) => {
                    self.pending.push_back(b);
                    self.pending.extend(a);
                    return Ok(());
                }
                (None, Some(a)) if at_start => {
                    // Target precedes the first frame: show the first frame.
                    self.pending.push_back(a);
                    return Ok(());
                }
                (None, None) if at_start => return Ok(()), // empty stream
                _ => {
                    // Landed after the target (imprecise index): go further back.
                    back_us = if back_us == 0 { 1_000_000 } else { back_us * 2 };
                }
            }
        }
        Err(MediaError::Decode(format!("could not seek to {t_us} µs")))
    }

    fn decode_path(&self) -> DecodePath {
        match (&self.hw, self.hw_active) {
            (Some(h), true) => DecodePath::Hardware(h.api.clone()),
            _ => DecodePath::Software,
        }
    }
}

/// Decoder threads. FFmpeg's default (0) starts one frame thread per logical CPU, and each holds frames of its own:
/// on a 32-thread CPU a 4K H.264 decoder held about 450 MB, and every seek had to refill a 32-frame pipeline.
/// Measured with `ove-bench` on a Ryzen 9 5950X + RTX 4070 (4K H.264):
/// - software, 8 threads: peak 550 → 357 MB, seek p50 77 → 57 ms; fewer CPUs keep their own count;
/// - hardware, 2 threads: peak 614 → 383 MB, seek p50 132 → 91 ms. The GPU decodes; the second thread overlaps the
///   copy back to memory (14.9 → 11.1 ms per frame against one thread), more threads only add latency and memory.
///
/// Above 1920×1080 software decode uses at most 4 threads: each thread holds frames of the full size, so at 4K
/// 8 → 4 threads lowers peak memory 358 → 261 MB (and the app's idle memory with a 4K clip open by about 100 MB)
/// for the same seek p50 (60 ms; p95 75 → 84 ms) and no dropped frames at 4K60. Smaller frames keep 8 threads: the
/// memory is small and seeks are faster (HEVC 720p p50 23–27 → 29–32 ms with 4).
fn decoder_threads(hardware: bool, pixels: i64) -> i32 {
    if hardware {
        return 2;
    }
    let cap = if pixels > 1920 * 1080 { 4 } else { 8 };
    std::thread::available_parallelism().map_or(0, |n| n.get().min(cap) as i32)
}

/// The decoder to use with a hardware device when it is not FFmpeg's default for the codec. AV1's default is libdav1d
/// (software only); hardware AV1 goes through FFmpeg's native `av1` decoder, which decodes only with a hwaccel.
fn hw_decoder_name(codec: ffi::AVCodecID) -> Option<&'static str> {
    (codec == ffi::AVCodecID::AV1).then_some("av1")
}

/// Why a stream that the platform decoder accepts stays in software: the decoder's picture is wrong for it.
///
/// VideoToolbox decodes ProRes 4444 (4:4:4 chroma, with or without alpha) with wrong chroma: on an M4 with macOS 26 the
/// chroma planes of `tests/media/files/prores_4444.mov` are off by a mean of 25–42 and up to 1,324 of 4,095 against
/// the source picture, at colour edges, while FFmpeg's decoder is off by 0.5–0.6 and luma is right in both
/// (2026-12-13). ProRes is intra-only, so the software decoder keeps up with playback.
///
/// In a macOS virtual machine VideoToolbox's decoder is the hypervisor's, not Apple silicon's: on GitHub's macos-15
/// runner its H.264 frames were off by up to 360 of 1,023 steps (mean 2.5) where a real Mac matches FFmpeg bit for bit
/// (CI, 2026-12-13). In a virtual machine every stream decodes in software.
fn software_only(device: &str, codec: ffi::AVCodecID, pix_fmt: ffi::AVPixelFormat) -> Option<&'static str> {
    if device == "videotoolbox" && in_virtual_machine() {
        return Some(
            "macOS runs in a virtual machine, whose VideoToolbox decodes inaccurately; video is decoded in software",
        );
    }
    let full_chroma = crate::util::pix_fmt_info(pix_fmt).is_some_and(|i| i.chroma == "4:4:4");
    (device == "videotoolbox" && codec == ffi::AVCodecID::PRORES && full_chroma)
        .then_some("VideoToolbox decodes ProRes 4444 colour inaccurately; this file is decoded in software")
}

/// Whether macOS runs under a hypervisor (`kern.hv_vmm_present`). Read once.
fn in_virtual_machine() -> bool {
    #[cfg(target_os = "macos")]
    {
        static VM: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
        *VM.get_or_init(|| {
            let mut value: libc::c_int = 0;
            let mut len = std::mem::size_of::<libc::c_int>();
            // SAFETY: a NUL-terminated name, a buffer of `len` bytes for an int, no new value.
            let r = unsafe {
                libc::sysctlbyname(
                    c"kern.hv_vmm_present".as_ptr(),
                    (&mut value as *mut libc::c_int).cast(),
                    &mut len,
                    std::ptr::null_mut(),
                    0,
                )
            };
            r == 0 && value == 1
        })
    }
    #[cfg(not(target_os = "macos"))]
    false
}

fn create_hw_device(
    name: &str,
    codec: ffi::AVCodecID,
    decoder_name: Option<&str>,
) -> std::result::Result<HwDevice, String> {
    let cname = std::ffi::CString::new(name).map_err(|e| e.to_string())?;
    // SAFETY: `cname` is a NUL-terminated string that outlives the lookup. `avcodec_find_decoder` and
    // `avcodec_get_hw_config` return null or pointers into static tables (null ends the loop before any
    // dereference). `device` starts null and is either left null on failure or set to a context we then own
    // (released by `HwDevice::drop`). The device string, when given, is NUL-terminated and outlives the call.
    unsafe {
        let ty = ffi::av_hwdevice_find_type_by_name(cname.as_ptr());
        if ty == ffi::AVHWDeviceType::NONE {
            return Err(format!("{name} is not available in this FFmpeg build"));
        }
        let codec_ptr = match decoder_name.map(std::ffi::CString::new) {
            Some(Ok(n)) => ffi::avcodec_find_decoder_by_name(n.as_ptr()),
            _ => ffi::avcodec_find_decoder(codec),
        };
        if codec_ptr.is_null() {
            return Err("no decoder".into());
        }
        let mut pix_fmt = None;
        let mut i = 0;
        loop {
            let cfg = ffi::avcodec_get_hw_config(codec_ptr, i);
            if cfg.is_null() {
                break;
            }
            // C enums are u32 in the bindings on Linux and macOS but i32 under MSVC: the cast is needed off Windows.
            #[allow(clippy::unnecessary_cast)]
            let device_ctx = ffi::AV_CODEC_HW_CONFIG_METHOD_HW_DEVICE_CTX.0 as i32;
            if (*cfg).device_type == ty && ((*cfg).methods & device_ctx) != 0 {
                pix_fmt = Some((*cfg).pix_fmt);
                break;
            }
            i += 1;
        }
        let Some(pix_fmt) = pix_fmt else {
            return Err(format!("{name} cannot decode this codec"));
        };
        let mut device = ptr::null_mut();
        // `OVE_HWACCEL_DEVICE`: the device FFmpeg opens (for D3D11VA the adapter index), for diagnostics such as
        // decoding on the software adapter as on a machine without a GPU.
        let chosen = std::env::var("OVE_HWACCEL_DEVICE").ok().and_then(|d| std::ffi::CString::new(d).ok());
        let r = ffi::av_hwdevice_ctx_create(
            &mut device,
            ty,
            chosen.as_ref().map_or(ptr::null(), |d| d.as_ptr()),
            ptr::null_mut(),
            0,
        );
        if r < 0 {
            return Err(format!("{name} device unavailable: {}", AvError::from(r)));
        }
        Ok(HwDevice { device, pix_fmt, api: name.to_string() })
    }
}

/// Copy a frame's planes into tightly packed buffers, exactly like `av_image_copy_to_buffer(align = 1)`.
fn pack_planes(frame: &AvFrame, fmt: ffi::AVPixelFormat) -> Result<Vec<Plane>> {
    let (w, h) = (frame.width() as i32, frame.height() as i32);
    // SAFETY: the descriptor is a non-null pointer into FFmpeg's static table (checked). `frame` is a valid CPU
    // frame whose format is `fmt` (all callers pass its own format, or the format it was allocated with), so plane
    // `i` holds at least `ph` rows of `linesize` bytes, each at least `av_image_get_linesize` bytes long: every
    // slice read stays inside the plane.
    unsafe {
        let desc = ffi::av_pix_fmt_desc_get(fmt);
        if desc.is_null() {
            return Err(MediaError::Decode("unknown pixel format".into()));
        }
        let n = ffi::av_pix_fmt_count_planes(fmt);
        let p = frame.as_ptr();
        let mut planes = Vec::with_capacity(n as usize);
        for i in 0..n {
            let row = ffi::av_image_get_linesize(fmt, w, i);
            if row < 0 {
                return Err(MediaError::Decode("bad plane layout".into()));
            }
            let chroma = (i == 1 || i == 2) && ((*desc).flags & ffi::AV_PIX_FMT_FLAG_RGB as u64) == 0;
            let ph = if chroma { (h + (1 << (*desc).log2_chroma_h) - 1) >> (*desc).log2_chroma_h } else { h };
            let pw = if chroma { (w + (1 << (*desc).log2_chroma_w) - 1) >> (*desc).log2_chroma_w } else { w };
            let src = (*p).data[i as usize];
            let ls = (*p).linesize[i as usize] as isize;
            let mut data = Vec::with_capacity((row * ph) as usize);
            for y in 0..ph as isize {
                let line = std::slice::from_raw_parts(src.offset(y * ls), row as usize);
                data.extend_from_slice(line);
            }
            planes.push(Plane { data, stride: row as usize, width: pw as u32, height: ph as u32 });
        }
        Ok(planes)
    }
}

// swscale constants as plain values: their binding types differ between FFmpeg major versions.
/// `SWS_BILINEAR | SWS_ACCURATE_RND`.
const SWS_FLAGS: i32 = 0x2 | 0x40000;
const SWS_CS_ITU709: i32 = 1;
const SWS_CS_ITU601: i32 = 5;

/// Slice threads of a converter for frames above 1920×1088: a 4K frame converted to RGBA took 10–17 ms on one thread,
/// on the decoder's read-ahead thread, which also decodes (two source frames per output frame for 60 fps clips in a
/// 30 fps timeline).
const CONVERT_THREADS: i64 = 4;

/// The free callback of a buffer that borrows memory it does not own.
unsafe extern "C" fn borrowed_free(_opaque: *mut libc::c_void, _data: *mut u8) {}

/// A converter for `key` (source width, height, format, output width, height, format) with `threads` slice
/// threads. Each slice reads the whole source, so the output is the single-threaded output. Null on failure.
///
/// # Safety
/// The returned context is owned by the caller and freed with `sws_freeContext`.
unsafe fn make_context(
    key: [i32; 6],
    from: ffi::AVPixelFormat,
    to: ffi::AVPixelFormat,
    threads: i64,
) -> *mut ffi::SwsContext {
    // SAFETY: `sws_alloc_context` returns null or a context we own; options are set by name (independent of the
    // binding's field layout); a failed init frees the context before null is returned.
    unsafe {
        let c = ffi::sws_alloc_context();
        if c.is_null() {
            return c;
        }
        let set = |k: &std::ffi::CStr, v: i64| ffi::av_opt_set_int(c.cast(), k.as_ptr(), v, 0) >= 0;
        #[allow(clippy::unnecessary_cast, reason = "C enums are i32 under MSVC and u32 elsewhere")]
        let ok = set(c"srcw", i64::from(key[0]))
            && set(c"srch", i64::from(key[1]))
            && set(c"src_format", from.0 as i64)
            && set(c"dstw", i64::from(key[3]))
            && set(c"dsth", i64::from(key[4]))
            && set(c"dst_format", to.0 as i64)
            && set(c"sws_flags", i64::from(SWS_FLAGS))
            && set(c"threads", threads);
        if !ok || ffi::sws_init_context(c, ptr::null_mut(), ptr::null_mut()) < 0 {
            ffi::sws_freeContext(c);
            return ptr::null_mut();
        }
        c
    }
}

/// Cached swscale context for format conversion (and scaling).
#[derive(Default)]
struct Sws {
    ctx: Option<*mut ffi::SwsContext>,
    /// (source width, height, format, output width, height, format) the context was made for.
    key: Option<[i32; 6]>,
    /// Slice threads for a source of this many pixels or more; `None`: the default (above 1920×1088).
    threads_from: Option<i64>,
}

// SAFETY: an SwsContext has no thread affinity. `Sws` owns its context exclusively (not `Clone`, never shared) and
// only uses it through `&mut self`, so moving it to another thread cannot cause concurrent access.
unsafe impl Send for Sws {}

impl Sws {
    fn convert(
        &mut self,
        src: &AvFrame,
        from: ffi::AVPixelFormat,
        to: ffi::AVPixelFormat,
        out_w: u32,
        out_h: u32,
    ) -> Result<AvFrame> {
        self.convert_with(src, from, to, out_w, out_h, false)
    }

    /// Y'CbCr → Y'CbCr (scaling, re-layout) keeping the source's range and matrix.
    fn convert_yuv(
        &mut self,
        src: &AvFrame,
        from: ffi::AVPixelFormat,
        to: ffi::AVPixelFormat,
        out_w: u32,
        out_h: u32,
    ) -> Result<AvFrame> {
        self.convert_with(src, from, to, out_w, out_h, true)
    }

    /// The cached context for `src` → `out_w`×`out_h` in `to`, with the colour matrix and range set.
    fn context(
        &mut self,
        src: &AvFrame,
        from: ffi::AVPixelFormat,
        to: ffi::AVPixelFormat,
        out_w: u32,
        out_h: u32,
        keep_yuv: bool,
    ) -> Result<*mut ffi::SwsContext> {
        let (w, h) = (src.width() as i32, src.height() as i32);
        let (ow, oh) = (out_w as i32, out_h as i32);
        #[allow(clippy::unnecessary_cast, reason = "C enums are i32 under MSVC and u32 elsewhere")]
        let key = [w, h, from.0 as i32, ow, oh, to.0 as i32];
        // SAFETY: a context is replaced only by one made for the new key (the old one is freed first, once);
        // `make_context` returns null or a context we own. `src` is a valid frame (only its colour fields are read
        // here). The coefficient tables are static.
        unsafe {
            if self.key != Some(key) || self.ctx.is_none() {
                if let Some(c) = self.ctx.take() {
                    ffi::sws_freeContext(c);
                }
                self.key = None;
                let big = i64::from(w) * i64::from(h) >= self.threads_from.unwrap_or(1920 * 1088 + 1);
                let c = make_context(key, from, to, if big { CONVERT_THREADS } else { 1 });
                if c.is_null() {
                    return Err(MediaError::Decode("no pixel format converter".into()));
                }
                self.ctx = Some(c);
                self.key = Some(key);
            }
            let ctx = self.ctx.unwrap_or(ptr::null_mut());
            let sp = src.as_ptr();
            // Colour matrix and range from the frame; BT.709 for HD and up when unspecified.
            let space = match (*sp).colorspace {
                ffi::AVColorSpace::UNSPECIFIED | ffi::AVColorSpace::RGB => {
                    if h >= 720 {
                        SWS_CS_ITU709
                    } else {
                        SWS_CS_ITU601
                    }
                }
                // C enums are u32 in the bindings on Linux and macOS but i32 under MSVC: the cast is needed off
                // Windows.
                #[allow(clippy::unnecessary_cast)]
                s => s.0 as i32,
            };
            let full = ((*sp).color_range == ffi::AVColorRange::JPEG) as i32;
            let coeffs = ffi::sws_getCoefficients(space);
            let (dst_coeffs, dst_full) =
                if keep_yuv { (coeffs, full) } else { (ffi::sws_getCoefficients(SWS_CS_ITU601), 1) };
            ffi::sws_setColorspaceDetails(ctx, coeffs, full, dst_coeffs, dst_full, 0, 1 << 16, 1 << 16);
            Ok(ctx)
        }
    }

    fn convert_with(
        &mut self,
        src: &AvFrame,
        from: ffi::AVPixelFormat,
        to: ffi::AVPixelFormat,
        out_w: u32,
        out_h: u32,
        keep_yuv: bool,
    ) -> Result<AvFrame> {
        let ctx = self.context(src, from, to, out_w, out_h, keep_yuv)?;
        let mut out = AvFrame::new(to.into(), out_w, out_h);
        // SAFETY: `ctx` converts `src`'s size and format to `out_w`×`out_h` in `to` (made just above for exactly
        // these), and `out` was allocated with that size and format; both are reference-counted frames, as
        // `sws_scale_frame` needs, so it stays inside both.
        let r = unsafe { ffi::sws_scale_frame(ctx, out.as_mut_ptr(), src.as_ptr()) };
        if r < 0 {
            return Err(MediaError::Decode(format!("pixel format conversion failed: {}", AvError::from(r))));
        }
        Ok(out)
    }

    /// `src` as packed RGBA rows (`out_w` × 4 bytes each) written straight into one buffer: no frame of its own and
    /// no copy after (two 8 MB allocations and a copy per 1080p frame before).
    fn convert_rgba(&mut self, src: &AvFrame, from: ffi::AVPixelFormat, out_w: u32, out_h: u32) -> Result<Vec<u8>> {
        let ctx = self.context(src, from, ffi::AVPixelFormat::RGBA, out_w, out_h, false)?;
        let stride = out_w as usize * 4;
        let mut data = vec![0u8; stride * out_h as usize];
        // SAFETY: `ctx` converts `src`'s size and format to `out_w`×`out_h` RGBA. The output frame borrows `data`
        // (a buffer with a no-op free; `data` outlives it, and it is freed before `data` is returned): `out_h` rows
        // of `stride` bytes, the single plane the converter writes. `src` is a reference-counted frame.
        let r = unsafe {
            let mut out = ffi::av_frame_alloc();
            if out.is_null() {
                return Err(MediaError::Decode("out of memory".into()));
            }
            (*out).buf[0] =
                ffi::av_buffer_create(data.as_mut_ptr(), data.len(), Some(borrowed_free), ptr::null_mut(), 0);
            let r = if (*out).buf[0].is_null() {
                ffi::AVERROR(libc::ENOMEM)
            } else {
                (*out).data[0] = data.as_mut_ptr();
                (*out).linesize[0] = stride as i32;
                (*out).width = out_w as i32;
                (*out).height = out_h as i32;
                (*out).format = ffi::AVPixelFormat::RGBA.0;
                ffi::sws_scale_frame(ctx, out, src.as_ptr())
            };
            ffi::av_frame_free(&mut out);
            r
        };
        if r < 0 {
            return Err(MediaError::Decode(format!("pixel format conversion failed: {}", AvError::from(r))));
        }
        Ok(data)
    }
}

impl Drop for Sws {
    fn drop(&mut self) {
        if let Some(c) = self.ctx.take() {
            // SAFETY: `c` came from `sws_getCachedContext`, is owned only by `self` and was taken out of `self.ctx`,
            // so it is freed exactly once.
            unsafe { ffi::sws_freeContext(c) };
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A 4:2:0 test picture with detail in every plane.
    fn picture(w: u32, h: u32) -> AvFrame {
        let mut f = AvFrame::new(ffi::AVPixelFormat::YUV420P.into(), w, h);
        for plane in 0..3 {
            let stride = f.stride(plane);
            let rows = if plane == 0 { h } else { h / 2 } as usize;
            let data = f.data_mut(plane);
            for y in 0..rows {
                for x in 0..stride {
                    data[y * stride + x] = ((x * 7 + y * 13 + plane * 50) ^ (x / 9 + y / 5)) as u8;
                }
            }
        }
        f
    }

    #[test]
    fn slice_threaded_conversion_matches_one_thread() {
        crate::init();
        let src = picture(3840, 2160);
        let fmt = ffi::AVPixelFormat::YUV420P;
        for (ow, oh) in [(1920, 1080), (3840, 2160)] {
            let mut one = Sws { threads_from: Some(i64::MAX), ..Sws::default() };
            let mut many = Sws { threads_from: Some(0), ..Sws::default() };
            let a = one.convert_rgba(&src, fmt, ow, oh).unwrap();
            let b = many.convert_rgba(&src, fmt, ow, oh).unwrap();
            assert_eq!(a.len(), (ow * oh * 4) as usize);
            assert!(a == b, "{ow}x{oh}: threaded conversion differs");
            let a = one.convert(&src, fmt, ffi::AVPixelFormat::RGBA, ow, oh).unwrap();
            let b = many.convert(&src, fmt, ffi::AVPixelFormat::RGBA, ow, oh).unwrap();
            assert!(a.data(0) == b.data(0), "{ow}x{oh}: threaded frame conversion differs");
        }
    }
}
