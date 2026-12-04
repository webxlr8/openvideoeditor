//! Effects and transition masks ported to WGSL (design D2 port order: blurs first, then transitions, then the
//! per-pixel effects, then distortion). Each shader mirrors its CPU function in `ove-render` (`effects/*.rs`,
//! `effects/util.rs`, `transitions.rs`): the same integer hash, the same sampling and the same 8-bit rounding, so
//! the backends agree within the parity tolerance. The ports in `fx/` started from an earlier experiment's WGSL
//! (one shader per effect against the CPU oracle) and were made exact where a pixel sits on a hard step: rounded
//! products (`rd`), correctly rounded division (`cdiv`), library-grade sine and arctangent, and host-computed
//! constants (`extra`). Effects not listed here run on the CPU for that layer.

/// Effect ids with a GPU version: every effect of the catalogue (the transitions' post effects are glitch,
/// chromatic aberration and light leak).
pub const PORTED: &[&str] = &[
    // Blurs and the first ports (by measured cost).
    "zoom-blur",
    "tilt-shift",
    "aurora",
    "chroma-key",
    // Post effects of transitions.
    "glitch",
    "chromatic-aberration",
    "light-leak",
    // Per-pixel colour and stylize effects.
    "duotone",
    "tritone",
    "gradient-map",
    "posterize",
    "solarize",
    "halftone",
    "dither",
    "engraving",
    "watercolor",
    "pixelate",
    "vhs",
    "crt-screen",
    "lens-flare",
    // Background generators.
    "mesh-gradient",
    "flowing-gradient",
    "plasma",
    "swirl",
    "marble",
    "godrays",
    "sunburst",
    "spiral",
    "conic-gradient",
    "voronoi",
    "stripes",
    "studio-background",
    // Distortion.
    "bulge",
    "spherize",
    "lens-distortion",
    "twirl",
    "wave-distortion",
    "kaleidoscope",
    "mirror",
    "polar-coordinates",
    "fluted-glass",
    "glass-tiles",
];

/// Correctly rounded f32 division, shared by the effect prelude and the blur.
pub const CDIV: &str = r#"
// Correctly rounded division. Rust's `/` is exact to half an ulp; a GPU's is not (D3D allows 2.5 ulp), and a
// pixel centre that lies exactly on a cell, stripe or step edge (`u = (x + 0.5) / w`, then `u * w / cell`) lands on
// the other side. Long division of the 24-bit significands in integers, rounded to nearest even. Zeros,
// subnormals, infinities and NaN use the hardware division.
fn cdiv(a: f32, b: f32) -> f32 {
    let ba = bitcast<u32>(a);
    let bb = bitcast<u32>(b);
    let ea = i32((ba >> 23u) & 0xffu);
    let eb = i32((bb >> 23u) & 0xffu);
    if (ea == 0 || ea == 255 || eb == 0 || eb == 255) {
        return a / b;
    }
    var ma = (ba & 0x7fffffu) | 0x800000u;
    let mb = (bb & 0x7fffffu) | 0x800000u;
    var e = ea - eb + 127;
    if (ma < mb) {
        ma = ma << 1u;
        e = e - 1;
    }
    var q = 0u;
    var r = ma;
    for (var i = 0; i < 25; i = i + 1) {
        q = q << 1u;
        if (r >= mb) {
            r = r - mb;
            q = q | 1u;
        }
        r = r << 1u;
    }
    var m = q >> 1u;
    if ((q & 1u) == 1u && (r != 0u || (m & 1u) == 1u)) {
        m = m + 1u;
    }
    if (m == 0x1000000u) {
        m = m >> 1u;
        e = e + 1;
    }
    if (e <= 0 || e >= 255) {
        return a / b;
    }
    return bitcast<f32>(((ba ^ bb) & 0x80000000u) | (u32(e) << 23u) | (m & 0x7fffffu));
}
"#;

/// Shared by every effect shader: the frame header, parameters (in contract order, packed by
/// `Params::packed`), sampling, the integer hash and the mixing loop.
const PRELUDE: &str = r#"
struct Info {
    w: f32,
    h: f32,
    aspect: f32,
    t: f32,
    amount: f32,
    generator: f32, // 1 for a background generator (fills alpha), else 0
    zero: f32,      // always 0: see `rd`
    pad1: f32,
}
@group(0) @binding(0) var<uniform> info: Info;
@group(0) @binding(1) var src: texture_2d<f32>;
@group(0) @binding(2) var out_tex: texture_storage_2d<rgba8unorm, write>;
@group(0) @binding(3) var<storage, read> prm: array<f32>;

const PI: f32 = 3.1415927;
const TAU: f32 = 6.2831855;

// Rust rounds every operation as written; GPU compilers fuse `a * b + c` into one multiply-add with a single
// rounding, and Metal compiles with fast maths, which also reorders sums and products. Where a pixel sits on a tie
// (a cell or stripe edge, a rounding step, a near-cancelling rotation) that one-ulp difference flips the result.
// `rd(a * b) + c` rounds the product first. The value passes through an integer OR with the bits of a uniform zero:
// no compiler can fold or reorder floating-point maths across it (an addition of the zero could be reordered under
// fast maths), and it keeps the value's bits, also of -0, as Rust does.
fn rd(x: f32) -> f32 {
    return bitcast<f32>(bitcast<u32>(x) | bitcast<u32>(info.zero));
}

fn rd3(x: vec3<f32>) -> vec3<f32> {
    return bitcast<vec3<f32>>(bitcast<vec3<u32>>(x) | vec3<u32>(bitcast<u32>(info.zero)));
}


/// `as i32` of a float in Rust truncates towards zero and saturates; WGSL's i32() matches inside this range.
fn ti(x: f32) -> i32 {
    return i32(clamp(x, -2147483520.0, 2147483520.0));
}

fn finite(x: f32) -> bool {
    return (bitcast<u32>(x) & 0x7f800000u) != 0x7f800000u;
}

fn lerp1(a: f32, b: f32, t: f32) -> f32 {
    return a + rd((b - a) * t);
}

fn fract1(x: f32) -> f32 {
    return x - floor(x);
}

/// `smoothstep` as `util::smoothstep` (also with e0 > e1).
fn sstep(e0: f32, e1: f32, x: f32) -> f32 {
    let t = clamp((x - e0) / max(e1 - e0, 1e-6), 0.0, 1.0);
    return t * t * (3.0 - 2.0 * t);
}

// Trigonometry to about 1 ulp, as Rust's f32 functions (the platform maths library) give. Native GPU sin, cos
// and atan2 are approximations with an absolute error near 1e-6, which effects that sample at a computed angle
// (kaleidoscope, spherize, halftone screens) amplify into visible steps. Range reduction with π/2 in three parts,
// then minimax polynomials on [−π/4, π/4] (the single-precision Cephes coefficients).

/// (sin x, cos x).
fn psincos(x: f32) -> vec2<f32> {
    let j = round(x * 0.63661975); // x / (π/2), nearest quadrant (ties: either side is exact enough)
    let r = ((x - j * 1.5703125) - j * 4.8375129699707031e-4) - j * 7.5497899548918821e-8;
    let z = r * r;
    let s = ((-1.9515295891e-4 * z + 8.3321608736e-3) * z - 1.6666654611e-1) * z * r + r;
    let c = ((2.443315711809948e-5 * z - 1.388731625493765e-3) * z + 4.166664568298827e-2) * z * z - 0.5 * z + 1.0;
    let q = i32(j) & 3;
    if (q == 0) {
        return vec2<f32>(s, c);
    }
    if (q == 1) {
        return vec2<f32>(c, -s);
    }
    if (q == 2) {
        return vec2<f32>(-s, -c);
    }
    return vec2<f32>(-c, s);
}

fn psin(x: f32) -> f32 {
    return psincos(x).x;
}

fn pcos(x: f32) -> f32 {
    return psincos(x).y;
}

/// atan of x ≥ 0.
fn patan_pos(x0: f32) -> f32 {
    var x = x0;
    var y = 0.0;
    if (x > 2.414213562373095) {
        y = 1.5707963267948966;
        x = -1.0 / x;
    } else if (x > 0.4142135623730950) {
        y = 0.7853981633974483;
        x = (x - 1.0) / (x + 1.0);
    }
    let z = x * x;
    return y + (((8.05374449538e-2 * z - 1.38776856032e-1) * z + 1.99777106478e-1) * z - 3.33329491539e-1) * z * x + x;
}

fn patan2(y: f32, x: f32) -> f32 {
    if (x == 0.0) {
        if (y > 0.0) {
            return 1.5707963267948966;
        }
        if (y < 0.0) {
            return -1.5707963267948966;
        }
        return 0.0;
    }
    let a = patan_pos(abs(y / x));
    var r = a;
    if (x < 0.0) {
        r = PI - a;
    }
    return select(r, -r, y < 0.0);
}

fn pasin(x0: f32) -> f32 {
    let a = abs(x0);
    if (a > 1.0) {
        return 0.0;
    }
    var x = a;
    var z: f32;
    let big = a > 0.5;
    if (big) {
        z = 0.5 * (1.0 - a);
        x = sqrt(z);
    } else {
        z = x * x;
    }
    var r = ((((4.2163199048e-2 * z + 2.4181311049e-2) * z + 4.5470025998e-2) * z + 7.4953002686e-2) * z
        + 1.6666752422e-1) * z * x + x;
    if (big) {
        r = 1.5707963267948966 - 2.0 * r;
    }
    return select(r, -r, x0 < 0.0);
}

/// Inverse of `rel` (`Ctx::abs`).
fn unrel(x: f32, y: f32, c: vec2<f32>) -> vec2<f32> {
    return vec2<f32>(x / info.aspect + c.x, y + c.y);
}

fn texel3(x: u32, y: u32) -> vec3<f32> {
    return round(textureLoad(src, vec2<i32>(i32(x), i32(y)), 0).rgb * 255.0);
}

/// Bilinear sample at normalised coordinates, clamped to the edge (`Ctx::sample`).
fn sample(u: f32, v: f32) -> vec3<f32> {
    let w = info.w;
    let h = info.h;
    let x = clamp(rd(u * w) - 0.5, 0.0, w - 1.0);
    let y = clamp(rd(v * h) - 0.5, 0.0, h - 1.0);
    let x0 = u32(x);
    let y0 = u32(y);
    let x1 = min(x0 + 1u, u32(w) - 1u);
    let y1 = min(y0 + 1u, u32(h) - 1u);
    let fx = x - f32(x0);
    let fy = y - f32(y0);
    let a = texel3(x0, y0);
    let b = texel3(x1, y0);
    let c = texel3(x0, y1);
    let d = texel3(x1, y1);
    let top = a + rd3((b - a) * fx);
    let bot = c + rd3((d - c) * fx);
    return (top + rd3((bot - top) * fy)) / 255.0;
}

/// `sample` with the final division by 255 correctly rounded, for effects with a hard step after sampling
/// (watercolor's pigment pools, halftone's ink separation).
fn samplex(u: f32, v: f32) -> vec3<f32> {
    let w = info.w;
    let h = info.h;
    let x = clamp(rd(rd(u) * w) - 0.5, 0.0, w - 1.0);
    let y = clamp(rd(rd(v) * h) - 0.5, 0.0, h - 1.0);
    let x0 = u32(x);
    let y0 = u32(y);
    let x1 = min(x0 + 1u, u32(w) - 1u);
    let y1 = min(y0 + 1u, u32(h) - 1u);
    let fx = x - f32(x0);
    let fy = y - f32(y0);
    let top = texel3(x0, y0) + rd3((texel3(x1, y0) - texel3(x0, y0)) * fx);
    let bot = texel3(x0, y1) + rd3((texel3(x1, y1) - texel3(x0, y1)) * fx);
    let o = top + rd3((bot - top) * fy);
    return vec3<f32>(cdiv(o.x, 255.0), cdiv(o.y, 255.0), cdiv(o.z, 255.0));
}

/// Integer hash to 0..1 (`util::hash21`).
fn hash21(x: i32, y: i32, seed: u32) -> f32 {
    var h = (bitcast<u32>(x) * 0x8da6b343u) ^ (bitcast<u32>(y) * 0xd8163841u) ^ (seed * 0xcb1ab31fu);
    h = h ^ (h >> 13u);
    h = h * 0x5bd1e995u;
    h = h ^ (h >> 15u);
    return f32(h & 0x00ffffffu) / 16777216.0;
}

/// Smooth value noise in 0..1 (`util::noise2`).
fn noise2(x: f32, y: f32, seed: u32) -> f32 {
    let xi = i32(floor(x));
    let yi = i32(floor(y));
    let fx = x - f32(xi);
    let fy = y - f32(yi);
    let ux = fx * fx * (3.0 - 2.0 * fx);
    let uy = fy * fy * (3.0 - 2.0 * fy);
    let a = hash21(xi, yi, seed);
    let b = hash21(xi + 1, yi, seed);
    let c = hash21(xi, yi + 1, seed);
    let d = hash21(xi + 1, yi + 1, seed);
    let top = a + rd((b - a) * ux);
    let bot = c + rd((d - c) * ux);
    return top + rd((bot - top) * uy);
}

/// Fractal noise (`util::fbm`).
fn fbm(x: f32, y: f32, octaves: u32, seed: u32) -> f32 {
    var sum = 0.0;
    var amp = 0.5;
    var freq = 1.0;
    var norm = 0.0;
    for (var o = 0u; o < octaves; o = o + 1u) {
        sum = sum + rd(amp * noise2(x * freq, y * freq, seed + o * 101u));
        norm = norm + amp;
        amp = amp * 0.5;
        freq = freq * 2.02;
    }
    return sum / max(norm, 1e-6);
}

/// `util::mix`: a + (b − a)·t (also for t outside 0..1).
fn lerp3(a: vec3<f32>, b: vec3<f32>, t: f32) -> vec3<f32> {
    return a + rd3((b - a) * t);
}

fn param3(i: u32) -> vec3<f32> {
    return vec3<f32>(prm[i], prm[i + 1u], prm[i + 2u]);
}

fn smoothstep1(e0: f32, e1: f32, x: f32) -> f32 {
    let t = clamp((x - e0) / max(e1 - e0, 1e-6), 0.0, 1.0);
    return t * t * (3.0 - 2.0 * t);
}

fn luma(c: vec3<f32>) -> f32 {
    return rd(rd(0.2126 * c.r) + rd(0.7152 * c.g)) + rd(0.0722 * c.b);
}

/// `rot` with the sine and cosine given. The inputs are rounded first, so their own products are not merged with
/// the rotation's.
fn rot_sc(x0: f32, y0: f32, s: f32, c: f32) -> vec2<f32> {
    let x = rd(x0);
    let y = rd(y0);
    return vec2<f32>(rd(x * c) - rd(y * s), rd(x * s) + rd(y * c));
}

fn rot(x: f32, y: f32, deg: f32) -> vec2<f32> {
    let sc = psincos(deg * 0.017453292); // f32::to_radians
    return rot_sc(x, y, sc.x, sc.y);
}

/// Aspect-corrected offset from a centre point (`Ctx::rel`).
fn rel(u: f32, v: f32, c: vec2<f32>) -> vec2<f32> {
    return vec2<f32>((u - c.x) * info.aspect, v - c.y);
}

fn effect(u: f32, v: f32) -> vec3<f32>;
"#;

const MAIN: &str = r#"
@compute @workgroup_size(8, 8)
fn main(@builtin(global_invocation_id) gid: vec3<u32>) {
    let dims = textureDimensions(src);
    if (gid.x >= dims.x || gid.y >= dims.y) {
        return;
    }
    let at = vec2<i32>(i32(gid.x), i32(gid.y));
    let s = round(textureLoad(src, at, 0) * 255.0) / 255.0;
    let u = cdiv(f32(gid.x) + 0.5, info.w);
    let v = cdiv(f32(gid.y) + 0.5, info.h);
    let e = effect(u, v);
    // A non-finite result keeps the source value, as on the CPU (no dynamic vector writes: FXC rejects them).
    let o = vec3<f32>(select(s.r, e.x, finite(e.x)), select(s.g, e.y, finite(e.y)), select(s.b, e.z, finite(e.z)));
    let amount = info.amount;
    let rgb = floor(rd3(clamp(s.rgb + rd3((o - s.rgb) * amount), vec3<f32>(0.0), vec3<f32>(1.0)) * 255.0) + vec3<f32>(0.5)) / 255.0;
    var a = s.a;
    if (info.generator > 0.5) {
        a = floor(s.a * 255.0 + (255.0 - s.a * 255.0) * amount + 0.5) / 255.0;
    }
    textureStore(out_tex, at, vec4<f32>(rgb, a));
}
"#;

/// `stylize::zoom_blur`: intensity, center.
const ZOOM_BLUR: &str = r#"
fn effect(u: f32, v: f32) -> vec3<f32> {
    let c = vec2<f32>(prm[1], prm[2]);
    let s = prm[0] / 100.0 * 0.35;
    let n = 20;
    let j = hash21(i32(u * info.w), i32(v * info.h), 4u) / f32(n);
    var acc = vec3<f32>(0.0);
    for (var i = 0; i < n; i = i + 1) {
        let k = 1.0 - s * (f32(i) / f32(n) + j);
        acc = acc + sample(c.x + (u - c.x) * k, c.y + (v - c.y) * k);
    }
    return acc * (1.0 / f32(n));
}
"#;

/// `stylize::tilt_shift` with `disc_blur`: intensity, width, falloff, angle, center.
const TILT_SHIFT: &str = r#"
fn disc_blur(u: f32, v: f32, r: f32, taps: i32) -> vec3<f32> {
    if (r * info.h < 0.5) {
        return sample(u, v);
    }
    var acc = vec3<f32>(0.0);
    let j = hash21(i32(u * info.w), i32(v * info.h), 8u) * TAU;
    for (var i = 0; i < taps; i = i + 1) {
        let a = j + f32(i) * 2.399963;
        let rr = r * sqrt((f32(i) + 0.5) / f32(taps));
        acc = acc + sample(u + cos(a) * rr / info.aspect, v + sin(a) * rr);
    }
    return acc * (1.0 / f32(taps));
}

fn effect(u: f32, v: f32) -> vec3<f32> {
    let p = rel(u, v, vec2<f32>(prm[4], prm[5]));
    let d = rot(p.x, p.y, -prm[3]).y;
    let half = prm[1] * 0.5;
    let k = smoothstep1(half, half + max(prm[2], 0.01), abs(d));
    let r = k * prm[0] / 100.0 * 0.02;
    let o = disc_blur(u, v, r, 16);
    let l = luma(o);
    return mix(vec3<f32>(l), o, 1.0 + 0.15 * (1.0 - k));
}
"#;

/// `background::aurora`: sky, colorA, colorB, colorC, intensity, height, waviness, speed.
const AURORA: &str = r#"
fn effect(u: f32, v: f32) -> vec3<f32> {
    let t = info.t * prm[15] * 0.03;
    let x = (u - 0.5) * info.aspect;
    var col = param3(0u);
    let star = hash21(i32(u * info.w / 2.0), i32(v * info.h / 2.0), 77u);
    if (star > 0.997) {
        col = col + vec3<f32>(0.5 * (1.0 - v));
    }
    let wav = prm[14];
    for (var i = 0u; i < 3u; i = i + 1u) {
        let fi = f32(i);
        let cc = param3(3u + i * 3u);
        let curtain = 0.32
            + fi * 0.09
            + sin(x * 2.3 + t * (1.0 + fi * 0.3) + fi * 2.0) * 0.08 * wav
            + (fbm(x * 1.5 + fi * 3.0, t * 0.7, 3u, 31u + i) - 0.5) * 0.25 * wav;
        let hh = 0.12 * prm[13];
        let dy = curtain - v;
        var body: f32;
        if (dy > 0.0) {
            body = exp(-dy / hh);
        } else {
            let q = dy / 0.015;
            body = exp(-(q * q));
        }
        let rays = 0.55 + 0.45 * fbm(x * 18.0 + t * 2.0 + fi * 5.0, fi, 3u, 41u + i);
        col = col + cc * (body * rays * prm[12] * 0.75);
    }
    return col;
}
"#;

/// `key::chroma_key` (written for the GPU from the start): keyColor, tolerance, softness, spill, choke,
/// matteBlack, matteWhite, edgeBlur, matteView. Writes alpha, so it has its own main.
const CHROMA_KEY: &str = r#"
fn effect(u: f32, v: f32) -> vec3<f32> {
    return vec3<f32>(0.0);
}

fn ycc(c: vec3<f32>) -> vec3<f32> {
    let y = 0.2126 * c.r + 0.7152 * c.g + 0.0722 * c.b;
    return vec3<f32>(y, (c.b - y) / 1.8556, (c.r - y) / 1.5748);
}

fn norm_chroma(c: vec3<f32>) -> vec2<f32> {
    let k = ycc(c);
    let l = max(k.x, 0.1);
    return vec2<f32>(k.y / l, k.z / l);
}

/// (matte, distance) of colour `c`.
fn matte(c: vec3<f32>) -> vec2<f32> {
    let key = norm_chroma(param3(0u));
    let len = max(sqrt(key.x * key.x + key.y * key.y), 0.1);
    let n = norm_chroma(c);
    let dx = n.x - key.x;
    let dy = n.y - key.y;
    let d = sqrt(dx * dx + dy * dy) / len;
    let tol = prm[3];
    let soft = max(prm[4], 0.001);
    return vec2<f32>(smoothstep1(tol, tol + soft, d), d);
}

fn key4(u: f32, v: f32, src_a: f32) -> vec4<f32> {
    let w = info.w;
    let h = info.h;
    let s = sample(u, v);
    let md = matte(s);
    var m = md.x;
    let r = prm[9];
    if (r >= 0.5) {
        let taps = 16;
        var acc = 0.0;
        for (var i = 0; i < taps; i = i + 1) {
            let a = f32(i) * 2.399963;
            let rr = r * sqrt((f32(i) + 0.5) / f32(taps));
            acc = acc + matte(sample(u + cos(a) * rr / w, v + sin(a) * rr / h)).x;
        }
        m = acc / f32(taps);
    }
    let ch = prm[6];
    if (ch > 0.0) {
        m = clamp((m - ch) / max(1.0 - ch, 1e-3), 0.0, 1.0);
    } else {
        m = min(m / max(1.0 + ch, 1e-3), 1.0);
    }
    let lo = prm[7];
    let hi = prm[8];
    m = clamp((m - lo) / max(hi - lo, 1e-3), 0.0, 1.0);
    if (prm[10] >= 0.5) {
        return vec4<f32>(m, m, m, 1.0);
    }
    let keyc = param3(0u);
    // The key channel is green or blue (no dynamic vector writes: FXC rejects them).
    let blue = keyc.b > keyc.g;
    let tol = prm[3];
    let soft = max(prm[4], 0.001);
    let near = 1.0 - smoothstep1(tol, tol + soft * 2.0 + 1.0, md.y);
    let keyv = select(s.g, s.b, blue);
    let limit = select((s.r + s.b) * 0.5, (s.r + s.g) * 0.5, blue);
    let spill = max(keyv - limit, 0.0) * prm[5] * near;
    var out = s;
    if (blue) {
        out.b = out.b - spill;
    } else {
        out.g = out.g - spill;
    }
    let dl = spill * select(0.7152, 0.0722, blue);
    out = clamp(out + vec3<f32>(dl), vec3<f32>(0.0), vec3<f32>(1.0));
    return vec4<f32>(out, src_a * m);
}

@compute @workgroup_size(8, 8)
fn main(@builtin(global_invocation_id) gid: vec3<u32>) {
    let dims = textureDimensions(src);
    if (gid.x >= dims.x || gid.y >= dims.y) {
        return;
    }
    let at = vec2<i32>(i32(gid.x), i32(gid.y));
    let s = round(textureLoad(src, at, 0) * 255.0) / 255.0;
    let u = cdiv(f32(gid.x) + 0.5, info.w);
    let v = cdiv(f32(gid.y) + 0.5, info.h);
    let o = key4(u, v, s.a);
    let amount = info.amount;
    let q = floor(clamp(s + (o - s) * amount, vec4<f32>(0.0), vec4<f32>(1.0)) * 255.0 + vec4<f32>(0.5)) / 255.0;
    textureStore(out_tex, at, q);
}
"#;

/// The shader source of a ported effect.
pub fn source(id: &str) -> Option<String> {
    let spec = ove_render::effects::find(id)?;
    // WGSL has no forward declarations: drop the prelude's placeholder line.
    let prelude = PRELUDE.replace("fn effect(u: f32, v: f32) -> vec3<f32>;\n", "") + CDIV;
    let access = accessors(spec);
    if id == "chroma-key" {
        return Some(format!("{prelude}{access}{CHROMA_KEY}"));
    }
    let body = match id {
        "zoom-blur" => ZOOM_BLUR,
        "tilt-shift" => TILT_SHIFT,
        "aurora" => AURORA,
        _ => file(id)?,
    };
    Some(format!("{prelude}{access}{body}{MAIN}"))
}

/// One accessor per contract parameter, `p_<name>()`, reading the packed values (`Params::packed`: a number or
/// toggle takes 1 float, a colour 3, a point 2), so a port reads like its Rust original's `p.n("name")`.
fn accessors(spec: &ove_render::effects::EffectSpec) -> String {
    use ove_render::effects::spec::ParamKind;
    let mut s = String::new();
    let mut at = 0usize;
    for p in spec.params {
        let name: String = p.name.chars().map(|c| if c.is_ascii_alphanumeric() { c } else { '_' }).collect();
        let (ty, expr, n) = match p.kind {
            ParamKind::Color => ("vec3<f32>", format!("vec3<f32>(prm[{at}], prm[{}], prm[{}])", at + 1, at + 2), 3),
            ParamKind::Point => ("vec2<f32>", format!("vec2<f32>(prm[{at}], prm[{}])", at + 1), 2),
            _ => ("f32", format!("prm[{at}]"), 1),
        };
        s.push_str(&format!("fn p_{name}() -> {ty} {{ return {expr}; }}\n"));
        at += n;
    }
    // Values the host computes after the parameters (`extra`), read as `prm[EXTRA + i]`.
    s.push_str(&format!("const EXTRA: u32 = {at}u;\n"));
    s
}

/// Values an effect's shader needs that the host computes as the CPU code does, appended after the packed
/// parameters. Halftone: the sine and cosine of its four screen angles (`rot` in Rust's maths library is exact to
/// the last bit; a screen cell edge is a hard step, so the GPU's own sine would move a few dots).
pub fn extra(id: &str, params: &ove_render::effects::Params) -> Vec<f32> {
    match id {
        "halftone" => {
            let a = params.n("angle");
            [a, a + 15.0, a + 75.0, a + 45.0]
                .iter()
                .flat_map(|d| {
                    let (s, c) = d.to_radians().sin_cos();
                    [s, c]
                })
                .collect()
        }
        _ => Vec::new(),
    }
}

/// The ported per-pixel function of an effect (`fx/<id>.wgsl`), each mirroring its CPU original in `ove-render`.
fn file(id: &str) -> Option<&'static str> {
    Some(match id {
        "bulge" => include_str!("fx/bulge.wgsl"),
        "chromatic-aberration" => include_str!("fx/chromatic-aberration.wgsl"),
        "conic-gradient" => include_str!("fx/conic-gradient.wgsl"),
        "crt-screen" => include_str!("fx/crt-screen.wgsl"),
        "dither" => include_str!("fx/dither.wgsl"),
        "duotone" => include_str!("fx/duotone.wgsl"),
        "engraving" => include_str!("fx/engraving.wgsl"),
        "flowing-gradient" => include_str!("fx/flowing-gradient.wgsl"),
        "fluted-glass" => include_str!("fx/fluted-glass.wgsl"),
        "glass-tiles" => include_str!("fx/glass-tiles.wgsl"),
        "glitch" => include_str!("fx/glitch.wgsl"),
        "godrays" => include_str!("fx/godrays.wgsl"),
        "gradient-map" => include_str!("fx/gradient-map.wgsl"),
        "halftone" => include_str!("fx/halftone.wgsl"),
        "kaleidoscope" => include_str!("fx/kaleidoscope.wgsl"),
        "lens-distortion" => include_str!("fx/lens-distortion.wgsl"),
        "lens-flare" => include_str!("fx/lens-flare.wgsl"),
        "light-leak" => include_str!("fx/light-leak.wgsl"),
        "marble" => include_str!("fx/marble.wgsl"),
        "mesh-gradient" => include_str!("fx/mesh-gradient.wgsl"),
        "mirror" => include_str!("fx/mirror.wgsl"),
        "pixelate" => include_str!("fx/pixelate.wgsl"),
        "plasma" => include_str!("fx/plasma.wgsl"),
        "polar-coordinates" => include_str!("fx/polar-coordinates.wgsl"),
        "posterize" => include_str!("fx/posterize.wgsl"),
        "solarize" => include_str!("fx/solarize.wgsl"),
        "spherize" => include_str!("fx/spherize.wgsl"),
        "spiral" => include_str!("fx/spiral.wgsl"),
        "stripes" => include_str!("fx/stripes.wgsl"),
        "studio-background" => include_str!("fx/studio-background.wgsl"),
        "sunburst" => include_str!("fx/sunburst.wgsl"),
        "swirl" => include_str!("fx/swirl.wgsl"),
        "tritone" => include_str!("fx/tritone.wgsl"),
        "twirl" => include_str!("fx/twirl.wgsl"),
        "vhs" => include_str!("fx/vhs.wgsl"),
        "voronoi" => include_str!("fx/voronoi.wgsl"),
        "watercolor" => include_str!("fx/watercolor.wgsl"),
        "wave-distortion" => include_str!("fx/wave-distortion.wgsl"),
        _ => return None,
    })
}

/// Gaussian blur (`ove_render::blur::gaussian`), horizontal pass: premultiplied code values summed with the host's
/// weights, tap by tap in the CPU's order, into a float buffer. Taps outside the image are transparent (skipped).
pub const BLUR_H: &str = r#"
struct Head {
    w: u32,
    h: u32,
    n: u32,    // taps each side
    zero: u32, // 0, read as a float: rounds products before sums (see the effect prelude's `rd`)
}
@group(0) @binding(0) var<uniform> head: Head;
@group(0) @binding(1) var src: texture_2d<f32>;
@group(0) @binding(2) var<storage, read_write> mid: array<vec4<f32>>;
@group(0) @binding(3) var<storage, read> k: array<f32>;

@compute @workgroup_size(8, 8)
fn main(@builtin(global_invocation_id) gid: vec3<u32>) {
    if (gid.x >= head.w || gid.y >= head.h) {
        return;
    }
    let z = vec4<f32>(bitcast<f32>(head.zero));
    let n = i32(head.n);
    var acc = vec4<f32>(0.0);
    for (var i = 0; i <= 2 * n; i = i + 1) {
        let sx = i32(gid.x) + i - n;
        if (sx < 0 || sx >= i32(head.w)) {
            continue;
        }
        let c = round(textureLoad(src, vec2<i32>(sx, i32(gid.y)), 0) * 255.0);
        let p = vec4<f32>(c.r * c.a, c.g * c.a, c.b * c.a, c.a);
        acc = acc + (k[i] * p + z);
    }
    mid[gid.y * head.w + gid.x] = acc;
}
"#;

/// Gaussian blur, vertical pass: sums the float buffer, then back to straight RGBA8 (division correctly rounded).
pub const BLUR_V: &str = r#"
struct Head {
    w: u32,
    h: u32,
    n: u32,
    zero: u32,
}
@group(0) @binding(0) var<uniform> head: Head;
@group(0) @binding(1) var<storage, read> mid: array<vec4<f32>>;
@group(0) @binding(2) var out_tex: texture_storage_2d<rgba8unorm, write>;
@group(0) @binding(3) var<storage, read> k: array<f32>;

@compute @workgroup_size(8, 8)
fn main(@builtin(global_invocation_id) gid: vec3<u32>) {
    if (gid.x >= head.w || gid.y >= head.h) {
        return;
    }
    let z = vec4<f32>(bitcast<f32>(head.zero));
    let n = i32(head.n);
    var acc = vec4<f32>(0.0);
    for (var i = 0; i <= 2 * n; i = i + 1) {
        let sy = i32(gid.y) + i - n;
        if (sy < 0 || sy >= i32(head.h)) {
            continue;
        }
        acc = acc + (k[i] * mid[u32(sy) * head.w + gid.x] + z);
    }
    let at = vec2<i32>(i32(gid.x), i32(gid.y));
    let a = acc.w;
    if (a <= 0.0) {
        textureStore(out_tex, at, vec4<f32>(0.0));
        return;
    }
    let r = floor(clamp(cdiv(acc.x, a), 0.0, 255.0) + 0.5);
    let g = floor(clamp(cdiv(acc.y, a), 0.0, 255.0) + 0.5);
    let b = floor(clamp(cdiv(acc.z, a), 0.0, 255.0) + 0.5);
    let al = floor(clamp(a, 0.0, 255.0) + 0.5);
    textureStore(out_tex, at, vec4<f32>(r, g, b, al) / 255.0);
}
"#;

/// Scope binning (`ove_render::scopes::bin`): integer arithmetic on code values, atomic counters per bin.
pub const SCOPE: &str = r#"
struct Head {
    a: vec4<u32>, // scope (0 waveform, 1 parade, 2 vectorscope), unused…
}
@group(0) @binding(0) var<uniform> head: Head;
@group(0) @binding(1) var src: texture_2d<f32>;
@group(0) @binding(2) var<storage, read_write> counts: array<atomic<u32>>;

fn floor_div(n: i32, d: i32) -> i32 {
    if (n >= 0) {
        return n / d;
    }
    return -1;
}

@compute @workgroup_size(8, 8)
fn main(@builtin(global_invocation_id) gid: vec3<u32>) {
    let dims = textureDimensions(src);
    if (gid.x >= dims.x || gid.y >= dims.y) {
        return;
    }
    let c = vec3<u32>(round(textureLoad(src, vec2<i32>(i32(gid.x), i32(gid.y)), 0).rgb * 255.0));
    let kind = head.a.x;
    if (kind == 0u) {
        let l = (2126u * c.r + 7152u * c.g + 722u * c.b + 5000u) / 10000u;
        let col = gid.x * 256u / dims.x;
        atomicAdd(&counts[(255u - l) * 256u + col], 1u);
    } else if (kind == 1u) {
        let col = gid.x * 85u / dims.x;
        atomicAdd(&counts[(255u - c.r) * 256u + col], 1u);
        atomicAdd(&counts[(255u - c.g) * 256u + 85u + col], 1u);
        atomicAdd(&counts[(255u - c.b) * 256u + 170u + col], 1u);
    } else {
        let y = 2126 * i32(c.r) + 7152 * i32(c.g) + 722 * i32(c.b);
        let cb = i32(c.b) * 10000 - y;
        let cr = i32(c.r) * 10000 - y;
        let col = u32(clamp(floor_div(2 * cb + 255 * 18556, 2 * 18556), 0, 255));
        let up = u32(clamp(floor_div(2 * cr + 255 * 15748, 2 * 15748), 0, 255));
        atomicAdd(&counts[(255u - up) * 256u + col], 1u);
    }
}
"#;

/// Transition reveal masks (`TransState::apply_mask`): wipe (4 directions), radial wipe, ink bleed, mask glitch.
pub const MASK: &str = r#"
struct Head {
    a: vec4<f32>, // kind (0 wipe, 1 radial, 2 ink bleed, 3 mask glitch), direction (0 left, 1 right, 2 up, 3 down), q, unused
}
@group(0) @binding(0) var<uniform> head: Head;
@group(0) @binding(1) var src: texture_2d<f32>;
@group(0) @binding(2) var out_tex: texture_storage_2d<rgba8unorm, write>;

fn hash21(x: i32, y: i32, seed: u32) -> f32 {
    var h = (bitcast<u32>(x) * 0x8da6b343u) ^ (bitcast<u32>(y) * 0xd8163841u) ^ (seed * 0xcb1ab31fu);
    h = h ^ (h >> 13u);
    h = h * 0x5bd1e995u;
    h = h ^ (h >> 15u);
    return f32(h & 0x00ffffffu) / 16777216.0;
}

fn noise2(x: f32, y: f32, seed: u32) -> f32 {
    let xi = i32(floor(x));
    let yi = i32(floor(y));
    let fx = x - f32(xi);
    let fy = y - f32(yi);
    let ux = fx * fx * (3.0 - 2.0 * fx);
    let uy = fy * fy * (3.0 - 2.0 * fy);
    let a = hash21(xi, yi, seed);
    let b = hash21(xi + 1, yi, seed);
    let c = hash21(xi, yi + 1, seed);
    let d = hash21(xi + 1, yi + 1, seed);
    let top = a + (b - a) * ux;
    let bot = c + (d - c) * ux;
    return top + (bot - top) * uy;
}

fn fbm(x: f32, y: f32, octaves: u32, seed: u32) -> f32 {
    var sum = 0.0;
    var amp = 0.5;
    var freq = 1.0;
    var norm = 0.0;
    for (var o = 0u; o < octaves; o = o + 1u) {
        sum = sum + amp * noise2(x * freq, y * freq, seed + o * 101u);
        norm = norm + amp;
        amp = amp * 0.5;
        freq = freq * 2.02;
    }
    return sum / max(norm, 1e-6);
}

fn smooth1(e0: f32, e1: f32, x: f32) -> f32 {
    let t = clamp((x - e0) / max(e1 - e0, 1e-6), 0.0, 1.0);
    return t * t * (3.0 - 2.0 * t);
}

fn sweep(x: f32, e: f32, q: f32) -> f32 {
    let th = (1.0 - q) * (1.0 + 2.0 * e) - e;
    return smooth1(th - e, th + e, x);
}

fn mask(u: f32, v: f32, aspect: f32) -> f32 {
    let q = clamp(head.a.z, 0.0, 1.0);
    let kind = u32(head.a.x);
    if (kind == 0u) {
        let dir = u32(head.a.y);
        if (dir == 0u) { return sweep(u, 0.02, q); }
        if (dir == 1u) { return sweep(1.0 - u, 0.02, q); }
        if (dir == 2u) { return sweep(v, 0.02, q); }
        return sweep(1.0 - v, 0.02, q);
    }
    if (kind == 1u) {
        let x = (u - 0.5) * aspect;
        let y = v - 0.5;
        let a = fract(atan2(x, -y) / 6.2831855 + 1.0);
        return sweep(1.0 - a, 0.01, q);
    }
    if (kind == 2u) {
        let n = fbm(u * 5.0 * aspect, v * 5.0, 4u, 7u);
        let x = (u - 0.5) * aspect;
        let y = v - 0.5;
        let centre = 1.0 - min(sqrt(x * x + y * y) / (0.5 * sqrt(aspect * aspect + 1.0)), 1.0);
        return sweep(n * 0.55 + centre * 0.45, 0.04, q);
    }
    let bx = i32(floor(u * 16.0));
    let by = i32(floor(v * 9.0 * (1.0 + floor(u * 3.0) * 0.5)));
    if (hash21(bx, by, 13u) < q) {
        return 1.0;
    }
    return 0.0;
}

@compute @workgroup_size(8, 8)
fn main(@builtin(global_invocation_id) gid: vec3<u32>) {
    let dims = textureDimensions(src);
    if (gid.x >= dims.x || gid.y >= dims.y) {
        return;
    }
    let at = vec2<i32>(i32(gid.x), i32(gid.y));
    let c = textureLoad(src, at, 0);
    let w = f32(dims.x);
    let h = f32(dims.y);
    let m = mask((f32(gid.x) + 0.5) / w, (f32(gid.y) + 0.5) / h, w / h);
    let a = floor(round(c.a * 255.0) * m + 0.5) / 255.0;
    textureStore(out_tex, at, vec4<f32>(c.rgb, a));
}
"#;

#[cfg(test)]
mod tests {
    use super::*;

    /// Every ported shader parses and validates (no device needed), so a typo cannot reach a driver.
    #[test]
    fn every_ported_shader_validates() {
        use wgpu::naga::valid::{Capabilities, ValidationFlags, Validator};
        let mut bad = Vec::new();
        for id in PORTED {
            let src = source(id).unwrap_or_default();
            match wgpu::naga::front::wgsl::parse_str(&src) {
                Ok(m) => {
                    if let Err(e) = Validator::new(ValidationFlags::all(), Capabilities::empty()).validate(&m) {
                        bad.push(format!("{id}: {}", e.emit_to_string(&src)));
                    }
                }
                Err(e) => bad.push(format!("{id}: {}", e.emit_to_string(&src))),
            }
        }
        let blur_v = format!("{BLUR_V}{CDIV}");
        for (label, src) in [("scope", SCOPE), ("mask", MASK), ("blur horizontal", BLUR_H), ("blur vertical", &blur_v)]
        {
            match wgpu::naga::front::wgsl::parse_str(src) {
                Ok(m) => {
                    if let Err(e) = Validator::new(ValidationFlags::all(), Capabilities::empty()).validate(&m) {
                        bad.push(format!("{label}: {}", e.emit_to_string(src)));
                    }
                }
                Err(e) => bad.push(format!("{label}: {}", e.emit_to_string(src))),
            }
        }
        assert!(bad.is_empty(), "{}", bad.join("\n"));
    }

    #[test]
    fn every_catalogue_effect_is_ported() {
        let missing: Vec<&str> =
            ove_render::effects::EFFECTS.iter().map(|s| s.id).filter(|id| !PORTED.contains(id)).collect();
        assert!(missing.is_empty(), "on the CPU fallback: {missing:?}");
    }
}
