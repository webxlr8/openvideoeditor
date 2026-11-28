//! A small FLAC writer for derived sound (the cleaned copy behind the denoise amount): mono or stereo, 24-bit,
//! fixed blocks of 4,096 samples, each subframe coded with the best fixed predictor (order 0–4) and one Rice
//! partition. The app's LGPL FFmpeg build decodes FLAC but has no FLAC encoder, so the cache files are written here.

use std::io::{self, Write};

/// Samples per block.
pub const BLOCK: usize = 4096;
const BITS: u32 = 24;

struct Bits {
    out: Vec<u8>,
    acc: u64,
    n: u32,
}

impl Bits {
    fn new() -> Bits {
        Bits { out: Vec::new(), acc: 0, n: 0 }
    }

    /// Writes the low `bits` bits of `v`, most significant first.
    fn put(&mut self, v: u64, bits: u32) {
        for i in (0..bits).rev() {
            self.acc = (self.acc << 1) | ((v >> i) & 1);
            self.n += 1;
            if self.n == 8 {
                self.out.push(self.acc as u8);
                self.acc = 0;
                self.n = 0;
            }
        }
    }

    fn unary_zeros_then_one(&mut self, q: u64) {
        for _ in 0..q {
            self.put(0, 1);
        }
        self.put(1, 1);
    }

    fn align(&mut self) {
        while self.n != 0 {
            self.put(0, 1);
        }
    }
}

fn crc8(data: &[u8]) -> u8 {
    let mut c = 0u8;
    for b in data {
        c ^= b;
        for _ in 0..8 {
            c = if c & 0x80 != 0 { (c << 1) ^ 0x07 } else { c << 1 };
        }
    }
    c
}

fn crc16(data: &[u8]) -> u16 {
    let mut c = 0u16;
    for b in data {
        c ^= (*b as u16) << 8;
        for _ in 0..8 {
            c = if c & 0x8000 != 0 { (c << 1) ^ 0x8005 } else { c << 1 };
        }
    }
    c
}

/// The frame number in FLAC's UTF-8-like coding.
fn utf8_number(v: u64, out: &mut Bits) {
    if v < 0x80 {
        out.put(v, 8);
        return;
    }
    let mut bytes = 2;
    while v >= 1u64 << (5 * bytes + 1) {
        bytes += 1;
    }
    let lead_bits = 7 - bytes;
    let first = (v >> (6 * (bytes - 1))) & ((1 << lead_bits) - 1);
    out.put(((0xFF00u64 >> bytes) & 0xFF) | first, 8);
    for i in (0..bytes - 1).rev() {
        out.put(0x80 | ((v >> (6 * i)) & 0x3F), 8);
    }
}

fn residuals(x: &[i64], order: usize) -> Vec<i64> {
    (order..x.len())
        .map(|n| match order {
            0 => x[n],
            1 => x[n] - x[n - 1],
            2 => x[n] - 2 * x[n - 1] + x[n - 2],
            3 => x[n] - 3 * x[n - 1] + 3 * x[n - 2] - x[n - 3],
            _ => x[n] - 4 * x[n - 1] + 6 * x[n - 2] - 4 * x[n - 3] + x[n - 4],
        })
        .collect()
}

fn zigzag(r: i64) -> u64 {
    ((r << 1) ^ (r >> 63)) as u64
}

/// The Rice parameter (0–14) with the fewest bits, and that count.
fn best_rice(res: &[i64]) -> (u32, u64) {
    (0..15u32)
        .map(|k| (k, res.iter().map(|r| (zigzag(*r) >> k) + 1 + k as u64).sum::<u64>()))
        .min_by_key(|(_, bits)| *bits)
        .unwrap_or((0, 0))
}

fn subframe(out: &mut Bits, x: &[i64]) {
    let max_order = 4.min(x.len());
    let (order, k, _) = (0..=max_order)
        .map(|o| {
            let (k, bits) = best_rice(&residuals(x, o));
            (o, k, bits + o as u64 * BITS as u64)
        })
        .min_by_key(|(_, _, bits)| *bits)
        .unwrap_or((0, 0, 0));
    out.put(0, 1);
    out.put(0b001000 | order as u64, 6); // FIXED, predictor order
    out.put(0, 1); // no wasted bits
    for v in &x[..order] {
        out.put((*v as u64) & ((1 << BITS) - 1), BITS);
    }
    out.put(0, 2); // Rice, 4-bit parameter
    out.put(0, 4); // partition order 0
    out.put(k as u64, 4);
    for r in residuals(x, order) {
        let u = zigzag(r);
        out.unary_zeros_then_one(u >> k);
        out.put(u & ((1u64 << k) - 1), k);
    }
}

fn quantise(v: f32) -> i64 {
    let max = (1i64 << (BITS - 1)) - 1;
    ((v as f64 * max as f64).round() as i64).clamp(-max - 1, max)
}

/// Writes 48 kHz audio (`channels` interleaved, 1 or 2) as a 24-bit FLAC stream.
pub fn write(w: &mut impl Write, samples: &[f32], channels: usize, rate: u32) -> io::Result<()> {
    if !(1..=2).contains(&channels) || rate == 0 || rate >= 1 << 20 {
        return Err(io::Error::new(io::ErrorKind::InvalidInput, "FLAC writer: 1 or 2 channels"));
    }
    let frames = samples.len() / channels;
    let mut head = Bits::new();
    head.out.extend_from_slice(b"fLaC");
    head.put(1, 1); // last metadata block
    head.put(0, 7); // STREAMINFO
    head.put(34, 24);
    let min_block = if frames < BLOCK { frames.max(16) } else { BLOCK };
    head.put(min_block as u64, 16);
    head.put(BLOCK as u64, 16);
    head.put(0, 24); // min frame size unknown
    head.put(0, 24); // max frame size unknown
    head.put(rate as u64, 20);
    head.put(channels as u64 - 1, 3);
    head.put(BITS as u64 - 1, 5);
    head.put(frames as u64, 36);
    head.put(0, 64); // MD5 not computed
    head.put(0, 64);
    w.write_all(&head.out)?;
    let rate_code = match rate {
        44_100 => 0b1001,
        48_000 => 0b1010,
        96_000 => 0b1011,
        _ => 0b0000, // from STREAMINFO
    };
    for (number, start) in (0..frames).step_by(BLOCK).enumerate() {
        let n = BLOCK.min(frames - start);
        let mut f = Bits::new();
        f.put(0b11111111111110, 14);
        f.put(0, 1);
        f.put(0, 1); // fixed block size
        f.put(0b0111, 4); // block size - 1 follows as 16 bits
        f.put(rate_code, 4);
        f.put(channels as u64 - 1, 4); // independent channels
        f.put(0b110, 3); // 24 bits per sample
        f.put(0, 1);
        utf8_number(number as u64, &mut f);
        f.put(n as u64 - 1, 16);
        let c8 = crc8(&f.out);
        f.put(c8 as u64, 8);
        for c in 0..channels {
            let x: Vec<i64> = (start..start + n).map(|i| quantise(samples[i * channels + c])).collect();
            subframe(&mut f, &x);
        }
        f.align();
        let c16 = crc16(&f.out);
        f.put(c16 as u64, 16);
        w.write_all(&f.out)?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn crcs_match_known_values() {
        assert_eq!(crc8(b"123456789"), 0xF4);
        assert_eq!(crc16(b"123456789"), 0xFEE8);
    }

    #[test]
    fn frame_numbers_use_the_utf8_like_coding() {
        let enc = |v| {
            let mut b = Bits::new();
            utf8_number(v, &mut b);
            b.out
        };
        assert_eq!(enc(0x7F), vec![0x7F]);
        assert_eq!(enc(0x80), vec![0xC2, 0x80]);
        assert_eq!(enc(0x7FF), vec![0xDF, 0xBF]);
        assert_eq!(enc(0x800), vec![0xE0, 0xA0, 0x80]);
    }

    #[test]
    fn a_stream_has_the_marker_streaminfo_and_frames() {
        let x: Vec<f32> = (0..10_000).map(|i| (i as f32 * 0.01).sin() * 0.5).collect();
        let mut out = Vec::new();
        write(&mut out, &x, 1, 48_000).unwrap();
        assert_eq!(&out[..4], b"fLaC");
        // A smooth sine codes well below raw 24-bit size.
        assert!(out.len() < x.len() * 3 / 2, "{} bytes", out.len());
    }
}
