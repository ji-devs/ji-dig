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
    let d = dist * 0.0044 * (0.95 + 0.12 * drift + 0.35 * low);
    return mix(sky_color(ray / max(dist, 0.001)), color, exp(-d * d));
}

/// Light from the sky above and the sunlit sand below.
fn ambient(n: vec3<f32>) -> vec3<f32> {
    return mix(vec3<f32>(0.40, 0.26, 0.15), vec3<f32>(0.33, 0.41, 0.58), n.y * 0.5 + 0.5);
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

/// Wind ripples: crests that wander, fork and fade out. Waves from scattered
/// points are added up, each slightly turned and shifted, and only the phase of
/// the sum is kept. Where neighbours disagree, crests split or join.
/// Returns the slope (xy), the height (-1..1) and how settled the pattern is.
fn wind_ripples(p: vec2<f32>) -> vec4<f32> {
    const SPACING: f32 = 0.42;
    const WAVES: f32 = 56.0;
    let bend = grain4(p * 0.55, 21.0).xy - 0.5;
    let kink = grain4(p * 1.9, 22.0).xy - 0.5;
    let q = p + bend * 0.62 + kink * 0.13;
    let cell = floor(q / SPACING);
    var sum = vec2<f32>(0.0);
    var run = vec2<f32>(0.0);
    var total = 0.0;
    for (var y = -1; y <= 1; y = y + 1) {
        for (var x = -1; x <= 1; x = x + 1) {
            let c = cell + vec2<f32>(f32(x), f32(y));
            let random = cell_hash(c + 0.5, 23.0);
            let at = (c + 0.2 + 0.6 * random.xy) * SPACING;
            let off = q - at;
            let near = max(1.0 - dot(off, off) / (SPACING * SPACING * 1.45), 0.0);
            let weight = near * near;
            let turn = 0.5026 + (random.z - 0.5) * 0.75;
            let wave = vec2<f32>(cos(turn), sin(turn)) * WAVES;
            let phase = dot(at, vec2<f32>(0.8763, 0.4817)) * WAVES + (random.w - 0.5) * 3.6 + dot(off, wave);
            sum = sum + weight * vec2<f32>(cos(phase), sin(phase));
            run = run + weight * wave;
            total = total + weight;
        }
    }
    let settled = length(sum) / max(total, 0.001);
    let phase = atan2(sum.y, sum.x);
    // Long windward side, short steep lee
    let skewed = phase + 0.5 * sin(phase);
    let slope = -sin(skewed) * (1.0 + 0.5 * cos(phase));
    return vec4<f32>(normalize(run + 0.0001) * slope, cos(skewed), smoothstep(0.1, 0.65, settled));
}

/// How thick the low clouds are, 0..1, over a point on their flat layer.
fn cloud_density(at: vec2<f32>, time: f32) -> f32 {
    let p = at + vec2<f32>(0.0145, 0.0080) * time;
    let boil = time * 0.011;
    let warp = grain4(p * 0.8 + boil, 46.0).xy - 0.5;
    let q = p + warp * 0.55;
    let shape = grain4(q * 0.72, 47.0).x * 0.60 + grain4(q * 1.55 - boil, 48.0).y * 0.40;
    var puffs = 0.0;
    var size = 3.4;
    var weight = 0.5;
    var r = q;
    for (var i = 0; i < 4; i = i + 1) {
        // Billows: bright round tops between narrow creases
        puffs = puffs + weight * (1.0 - abs(grain4(r * size + boil * f32(i + 2), 49.0 + f32(i)).z * 2.0 - 1.0));
        r = vec2<f32>(0.8 * r.x - 0.6 * r.y, 0.6 * r.x + 0.8 * r.y);
        size = size * 2.1;
        weight = weight * 0.52;
    }
    return smoothstep(0.57, 1.0, shape + (puffs - 0.42) * 0.32);
}

/// Sunlight left where cloud shadows drift over the desert.
fn cloud_shade(p: vec2<f32>, time: f32) -> f32 {
    let q = (p + vec2<f32>(5.2, 2.9) * time) * 0.0125;
    let n = grain4(q, 61.0).x * 0.62 + grain4(q * 2.3 + time * 0.004, 62.0).y * 0.38;
    return 1.0 - 0.42 * smoothstep(0.56, 0.74, n);
}
