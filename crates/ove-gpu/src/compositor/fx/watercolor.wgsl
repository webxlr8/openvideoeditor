// stylize::watercolor
// `stylize::pool_step`: a whole level, with a narrow smooth band at each half level (continuous, so an ulp of
// difference in the sampled colour cannot flip a pixel a whole level).
fn pool_step(y: f32) -> f32 {
    let f = floor(y);
    return f + sstep(0.45, 0.55, y - f);
}

fn pool(x: f32) -> f32 {
    return rd(cdiv(pool_step(x * 6.0), 6.0) * 0.6) + rd(x * 0.4);
}

// sqrt((i + 0.5) / 8) for the eight taps, as Rust's correctly rounded f32 square root gives them (a GPU's sqrt
// may be off by an ulp).
const TAP_RADIUS_INIT = array<f32, 8>(0.25, 0.433012694, 0.559017003, 0.661437809, 0.75, 0.82915622, 0.901387811, 0.968245864);

fn effect(u: f32, v: f32) -> vec3<f32> {
    let r = p_brushSize() * 2.0;
    var acc = vec3<f32>(0.0);
    let n = 8u;
    var taps = TAP_RADIUS_INIT; // a function variable: indexed at run time
    let j = rd(noise2(cdiv(rd(u * info.w), 7.0), cdiv(rd(v * info.h), 7.0), 11u) * TAU);
    for (var i = 0u; i < n; i = i + 1u) {
        let a = j + rd(f32(i) * 2.399963);
        let rr = rd(r * taps[i]);
        let sc = psincos(a);
        // The sum rounded in order, as on the CPU: fast maths would otherwise reorder it.
        acc = rd3(acc + samplex(u + cdiv(rd(sc.y * rr), info.w), v + cdiv(rd(sc.x * rr), info.h)));
    }
    let m = acc * (1.0 / f32(n));
    let wash = vec3<f32>(pool(m.x), pool(m.y), pool(m.z));
    let e = cdiv(1.5, info.h);
    let eu = cdiv(e * info.h, info.w);
    let g = abs(luma(samplex(u + eu, v)) - luma(samplex(u - eu, v)))
        + abs(luma(samplex(u, v + e)) - luma(samplex(u, v - e)));
    let pooled = wash * (1.0 - min(g * p_bleed() * 1.2, 0.35));
    let grain = fbm(u * info.aspect * 120.0, v * 120.0, 3u, 5u);
    let paper = p_paper();
    let tex = 1.0 - paper * 0.25 * (grain - 0.5) * 2.0;
    let lit = sstep(0.75, 1.0, luma(pooled)) * paper;
    let out = lerp3(pooled * tex, p_paperColor(), lit);
    return lerp3(samplex(u, v), out, p_strength());
}
