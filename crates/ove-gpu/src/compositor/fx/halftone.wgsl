// stylize::halftone
// The ink to print at (u, v): mode 0 is 1 − luma, modes 1..4 are the C, M, Y, K separations.
fn ink(u: f32, v: f32, mode: i32) -> f32 {
    let s = samplex(u, v);
    if (mode == 0) {
        return 1.0 - luma(s);
    }
    let k = 1.0 - max(max(s.x, s.y), s.z);
    let d = max(1.0 - k, 1e-3);
    if (mode == 1) {
        return cdiv(1.0 - s.x - k, d);
    }
    if (mode == 2) {
        return cdiv(1.0 - s.y - k, d);
    }
    if (mode == 3) {
        return cdiv(1.0 - s.z - k, d);
    }
    return k;
}

// Dot coverage for screen `n`, `freq` cells per frame height (stylize::screen). The screen angles are a, a + 15°,
// a + 75° and a + 45°; their sine and cosine come from the host (`extra`), computed as Rust does.
fn screen(u: f32, v: f32, freq: f32, n: u32, mode: i32) -> f32 {
    let s = prm[EXTRA + n * 2u];
    let c = prm[EXTRA + n * 2u + 1u];
    // Each step rounded as Rust rounds it: a pixel centre can sit exactly on a cell edge, and `floor` then picks
    // the cell (a misprinted screen adds its offset to u or v first).
    let p = rot_sc(rd(rd(u) - 0.5) * info.aspect, rd(v) - 0.5, s, c);
    let gx = rd(p.x) * freq;
    let gy = rd(p.y) * freq;
    let cx = floor(gx) + 0.5;
    let cy = floor(gy) + 0.5;
    let b = rot_sc(cdiv(cx, freq), cdiv(cy, freq), -s, c);
    let amount = clamp(ink(cdiv(b.x, info.aspect) + 0.5, b.y + 0.5, mode), 0.0, 1.0);
    let r = sqrt(amount) * 0.62;
    let dx = gx - cx;
    let dy = gy - cy;
    let d = sqrt(rd(dx * dx) + rd(dy * dy));
    let aa = max(cdiv(freq, info.h), 0.02) * 1.5;
    return 1.0 - sstep(r - aa, r + aa, d);
}

fn effect(u: f32, v: f32) -> vec3<f32> {
    let f = p_frequency();
    if (p_cmyk() < 0.5) {
        let k = screen(u, v, f, 0u, 0);
        return vec3<f32>(1.0 - k);
    }
    let mis = p_misprint();
    let cc = screen(u + mis, v, f, 1u, 1);
    let mm = screen(u, v + mis, f, 2u, 2);
    let yy = screen(u - mis, v, f, 0u, 3);
    let kk = screen(u, v - mis, f, 3u, 4);
    return vec3<f32>((1.0 - cc) * (1.0 - kk), (1.0 - mm) * (1.0 - kk), (1.0 - yy) * (1.0 - kk));
}
