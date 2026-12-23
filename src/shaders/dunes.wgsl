// The untouched desert. `src/dunes.rs` computes exactly the same heights on the
// CPU; change them together (its tests compare fixed values).

fn hash2(x: i32, y: i32, seed: u32) -> u32 {
    var h = bitcast<u32>(x) * 374761393u + bitcast<u32>(y) * 668265263u + seed * 1274126177u;
    h = (h ^ (h >> 13u)) * 1274126177u;
    h = (h ^ (h >> 16u)) * 2246822519u;
    return h ^ (h >> 13u);
}

fn lattice(cell: vec2<i32>, seed: u32, f: vec2<f32>) -> f32 {
    let angle = f32(hash2(cell.x, cell.y, seed) >> 26u) * 0.09817477;
    return cos(angle) * f.x + sin(angle) * f.y;
}

/// 2D gradient noise, roughly -1..1.
fn noise2(p: vec2<f32>, seed: u32) -> f32 {
    let cell = vec2<i32>(floor(p));
    let f = p - floor(p);
    let u = f * f * f * (f * (f * 6.0 - 15.0) + 10.0);
    let a = lattice(cell, seed, f);
    let b = lattice(cell + vec2<i32>(1, 0), seed, f - vec2<f32>(1.0, 0.0));
    let c = lattice(cell + vec2<i32>(0, 1), seed, f - vec2<f32>(0.0, 1.0));
    let d = lattice(cell + vec2<i32>(1, 1), seed, f - vec2<f32>(1.0, 1.0));
    return 1.41 * mix(mix(a, b, u.x), mix(c, d, u.x), u.y);
}

fn dune_height(p: vec2<f32>) -> f32 {
    let w = p + 14.0 * vec2<f32>(noise2(p / 90.0, 1u), noise2(p / 90.0, 2u));
    let r = noise2(w / vec2<f32>(130.0, 75.0), 3u);
    let ridge = 1.0 - sqrt(r * r + 0.0081);
    let dunes = ridge * ridge * ridge * 8.0;
    let swell = noise2(w / vec2<f32>(38.0, 30.0), 4u) * 1.6;
    let bumps = noise2(p / vec2<f32>(7.0, 6.0), 5u) * 0.14;
    let hummocks = noise2(p / vec2<f32>(1.9, 1.4), 6u) * 0.017;
    let open = 0.34 + 0.66 * smoothstep(10.0, 60.0, length(p));
    return (dunes + swell) * open + bumps + hummocks;
}
