// Sound fixtures and measurements for the audio flows (add-audio-intelligence and add-audio-mixing-and-monitoring
// integration checks): deterministic speech-like recordings, a drifting second recorder, a click track with accented
// downbeats, WAV reading and writing, and level measurements. Everything is made here, so the flows need no media
// beyond what the repository has.
import fs from "node:fs";

export const RATE = 48_000;

/** A seeded pseudo-random generator (xorshift32), values in [0, 1). */
export function rng(seed) {
  let s = seed >>> 0 || 1;
  return () => {
    s ^= s << 13;
    s >>>= 0;
    s ^= s >>> 17;
    s ^= s << 5;
    s >>>= 0;
    return s / 4294967296;
  };
}

/** White noise at `amp` (peak), `n` samples. */
export function noise(n, amp, seed) {
  const r = rng(seed);
  const x = new Float32Array(n);
  for (let i = 0; i < n; i++) x[i] = amp * (2 * r() - 1);
  return x;
}

/**
 * Speech-like sound for `seconds`: bursts of band-limited noise with a voiced buzz, 0.1–0.6 s long with 0.05–0.5 s
 * gaps, at random levels. Never periodic, so sound sync has one clear match.
 */
export function speechLike(seconds, seed) {
  const n = Math.round(seconds * RATE);
  const x = new Float32Array(n);
  const r = rng(seed);
  let i = Math.round(0.2 * RATE);
  while (i < n) {
    const len = Math.round((0.1 + 0.5 * r()) * RATE);
    const amp = 0.15 + 0.25 * r();
    const f0 = 90 + 120 * r();
    let lp = 0;
    for (let k = 0; k < len && i + k < n; k++) {
      // Raised-cosine envelope over the burst.
      const env = 0.5 - 0.5 * Math.cos((2 * Math.PI * k) / len);
      lp += 0.25 * (2 * r() - 1 - lp);
      const buzz = Math.sin((2 * Math.PI * f0 * k) / RATE) + 0.5 * Math.sin((4 * Math.PI * f0 * k) / RATE);
      x[i + k] = amp * env * (0.6 * lp + 0.4 * buzz);
    }
    i += len + Math.round((0.05 + 0.45 * r()) * RATE);
  }
  return x;
}

/** `x` read at source positions `k·t − offset` (seconds), linear interpolation; silence outside. */
export function resampled(x, seconds, k, offset) {
  const n = Math.round(seconds * RATE);
  const y = new Float32Array(n);
  for (let j = 0; j < n; j++) {
    const p = (k * (j / RATE) - offset) * RATE;
    const a = Math.floor(p);
    if (a < 0 || a + 1 >= x.length) continue;
    const f = p - a;
    y[j] = x[a] * (1 - f) + x[a + 1] * f;
  }
  return y;
}

/** A 4/4 click track at `bpm`: a high accented click on each downbeat, a lower one on the other beats. */
export function clickTrack(seconds, bpm) {
  const n = Math.round(seconds * RATE);
  const x = new Float32Array(n);
  const beat = (60 / bpm) * RATE;
  for (let b = 0; b * beat < n; b++) {
    const down = b % 4 === 0;
    const f = down ? 1500 : 800;
    const amp = down ? 0.8 : 0.45;
    const at = Math.round(b * beat);
    for (let k = 0; k < 0.06 * RATE && at + k < n; k++) {
      x[at + k] += amp * Math.exp(-k / (0.012 * RATE)) * Math.sin((2 * Math.PI * f * k) / RATE);
    }
  }
  return x;
}

/** A soft chord (music bed) for `seconds`. */
export function musicBed(seconds, amp = 0.2) {
  const n = Math.round(seconds * RATE);
  const x = new Float32Array(n);
  for (let i = 0; i < n; i++) {
    const t = i / RATE;
    x[i] = (amp / 3) * (Math.sin(2 * Math.PI * 220 * t) + Math.sin(2 * Math.PI * 277.2 * t) + Math.sin(2 * Math.PI * 329.6 * t));
  }
  return x;
}

export function add(a, b, at = 0) {
  for (let i = 0; i < b.length && at + i < a.length; i++) a[at + i] += b[i];
  return a;
}

/** Writes mono 16-bit PCM (48 kHz unless `rate` says otherwise). */
export function writeWav(file, x, rate = RATE) {
  const data = Buffer.alloc(x.length * 2);
  for (let i = 0; i < x.length; i++) data.writeInt16LE(Math.max(-32768, Math.min(32767, Math.round(x[i] * 32767))), i * 2);
  const h = Buffer.alloc(44);
  h.write("RIFF", 0);
  h.writeUInt32LE(36 + data.length, 4);
  h.write("WAVEfmt ", 8);
  h.writeUInt32LE(16, 16);
  h.writeUInt16LE(1, 20);
  h.writeUInt16LE(1, 22);
  h.writeUInt32LE(rate, 24);
  h.writeUInt32LE(rate * 2, 28);
  h.writeUInt16LE(2, 32);
  h.writeUInt16LE(16, 34);
  h.write("data", 36);
  h.writeUInt32LE(data.length, 40);
  fs.writeFileSync(file, Buffer.concat([h, data]));
  return file;
}

/** Reads a PCM (16/24/32-bit) or float WAV; returns { rate, channels, samples: Float32Array[] } (one per channel). */
export function readWav(file) {
  const b = fs.readFileSync(file);
  let p = 12;
  let fmt = null;
  while (p + 8 <= b.length) {
    const id = b.toString("ascii", p, p + 4);
    let size = b.readUInt32LE(p + 4);
    const body = p + 8;
    if (id === "fmt ") {
      fmt = { format: b.readUInt16LE(body), channels: b.readUInt16LE(body + 2), rate: b.readUInt32LE(body + 4), bits: b.readUInt16LE(body + 14) };
      if (fmt.format === 0xfffe) fmt.format = b.readUInt16LE(body + 24);
    } else if (id === "data") {
      if (size === 0 || size === 0xffffffff || body + size > b.length) size = b.length - body;
      const { channels, bits, format } = fmt;
      const bytes = bits / 8;
      const frames = Math.floor(size / (bytes * channels));
      const out = Array.from({ length: channels }, () => new Float32Array(frames));
      for (let i = 0; i < frames; i++) {
        for (let c = 0; c < channels; c++) {
          const o = body + (i * channels + c) * bytes;
          let v;
          if (format === 3) v = bits === 64 ? b.readDoubleLE(o) : b.readFloatLE(o);
          else if (bits === 16) v = b.readInt16LE(o) / 32768;
          else if (bits === 24) v = b.readIntLE(o, 3) / 8388608;
          else v = b.readInt32LE(o) / 2147483648;
          out[c][i] = v;
        }
      }
      return { rate: fmt.rate, channels, samples: out };
    }
    p = body + size + (size % 2);
  }
  throw new Error(`no audio data in ${file}`);
}

/** RMS level in dB of `x` from `a` to `b` seconds. */
export function levelDb(x, a, b, rate = RATE) {
  const from = Math.max(0, Math.round(a * rate));
  const to = Math.min(x.length, Math.round(b * rate));
  let s = 0;
  for (let i = from; i < to; i++) s += x[i] * x[i];
  return 10 * Math.log10(s / Math.max(1, to - from) + 1e-20);
}
