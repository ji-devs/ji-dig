const SUN: vec3<f32> = vec3<f32>({SUN});
const SUN_LIGHT: vec3<f32> = vec3<f32>(3.5, 2.75, 1.85);

fn sky_color(dir: vec3<f32>) -> vec3<f32> {
    let up = max(dir.y, 0.0);
    let c = mix(vec3<f32>(0.90, 0.69, 0.46), vec3<f32>(0.16, 0.36, 0.68), 1.0 - exp(-up * 3.6));
    let s = max(dot(dir, SUN), 0.0);
    return c + vec3<f32>(1.0, 0.62, 0.30) * (pow(s, 5.0) * 0.22 + pow(s, 48.0) * 0.4);
}

/// Distance haze in exactly the sky's colours, so dunes melt into the horizon.
fn haze(color: vec3<f32>, pos: vec3<f32>, eye: vec3<f32>, time: f32) -> vec3<f32> {
    let ray = pos - eye;
    let dist = length(ray);
    let drift = sin(pos.x * 0.021 + time * 0.11) * sin(pos.z * 0.027 - time * 0.07);
    let low = exp(-max(pos.y, 0.0) * 0.12);
    let d = dist * 0.0052 * (0.95 + 0.12 * drift + 0.35 * low);
    return mix(sky_color(ray / max(dist, 0.001)), color, exp(-d * d));
}

/// Light from the sky above and the sunlit sand below.
fn ambient(n: vec3<f32>) -> vec3<f32> {
    return mix(vec3<f32>(0.46, 0.31, 0.18), vec3<f32>(0.42, 0.50, 0.66), n.y * 0.5 + 0.5);
}

fn cell_hash(p: vec2<f32>, seed: f32) -> vec4<f32> {
    let c = vec2<i32>(floor(p));
    var h = bitcast<u32>(c.x) * 374761393u + bitcast<u32>(c.y) * 668265263u + u32(seed) * 1274126177u;
    h = (h ^ (h >> 13u)) * 1274126177u;
    h = h ^ (h >> 16u);
    return unpack4x8unorm(h);
}

/// Four smooth random values per point.
fn grain4(p: vec2<f32>, seed: f32) -> vec4<f32> {
    let f = fract(p);
    let u = f * f * (3.0 - 2.0 * f);
    return mix(
        mix(cell_hash(p, seed), cell_hash(p + vec2<f32>(1.0, 0.0), seed), u.x),
        mix(cell_hash(p + vec2<f32>(0.0, 1.0), seed), cell_hash(p + vec2<f32>(1.0, 1.0), seed), u.x),
        u.y);
}
