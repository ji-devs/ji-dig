// Turns the dunes plus the dug sand into what the terrain draws from: for each
// ring of the terrain, one texture of heights and slopes and one of surface
// properties, two texels per grid cell.

const CELL: f32 = {CELL};
const WORLD_MASK: i32 = {WORLD_MASK};
const WORLD: i32 = WORLD_MASK + 1;
const TEX: i32 = {TEX};
const LEVELS: u32 = {LEVELS}u;

struct Level {
    origin: vec2<i32>,         // world position of texel 0, in texels of this level
    world_origin: vec2<i32>,   // corner of the remembered sand, in sand cells
    step: i32,                 // sand cells per texel
    index: u32,
    heights_layer: u32,
    surface_layer: u32,
};

struct Marker {
    center: vec2<f32>,         // the player, in grid cells of the level
    aim: vec2<f32>,            // where the held tool points, same units
    radius: f32,
    strength: f32,
    layer: u32,
    pad: u32,
};

@group(0) @binding(0) var<uniform> level: Level;
@group(0) @binding(1) var<storage, read> world: array<u32>;
@group(0) @binding(2) var<storage, read_write> base: array<f32>;
@group(0) @binding(3) var out: texture_storage_2d_array<rgba16float, write>;
@group(0) @binding(4) var<uniform> markers: array<Marker, {LEVELS}>;

fn base_index(t: vec2<i32>) -> u32 {
    return level.index * u32(TEX * TEX) + u32(t.y * TEX + t.x);
}

fn sand_at(t: vec2<i32>) -> vec2<f32> {
    let cell = (level.origin + t) * level.step;
    let rel = cell - level.world_origin;
    if (any(rel < vec2<i32>(0)) || any(rel >= vec2<i32>(WORLD))) { return vec2<f32>(0.0); }
    let c = cell & vec2<i32>(WORLD_MASK);
    return unpack2x16snorm(world[u32(c.y * WORLD + c.x)]) * 3.0;
}

fn height_at(p: vec2<i32>) -> f32 {
    let t = clamp(p, vec2<i32>(0), vec2<i32>(TEX - 1));
    let sand = sand_at(t);
    return base[base_index(t)] + sand.x + sand.y;
}

@compute @workgroup_size(8, 8)
fn bake_base(@builtin(global_invocation_id) id: vec3<u32>) {
    let t = vec2<i32>(id.xy);
    base[base_index(t)] = dune_height(vec2<f32>((level.origin + t) * level.step) * CELL);
}

@compute @workgroup_size(8, 8)
fn bake_surface(@builtin(global_invocation_id) id: vec3<u32>) {
    let t = vec2<i32>(id.xy);
    // The first row starts with this frame's marker (see `mark`)
    if (t.y == 0 && t.x < 4) { return; }
    let texel = CELL * f32(level.step);
    let h = height_at(t);
    let sand = sand_at(t);

    // Near the rim, use the next ring's coarser slopes so the seam doesn't show
    let from_center = max(abs(f32(t.x) - 128.0), abs(f32(t.y) - 128.0)) / 120.0;
    let wide = smoothstep(0.7, 0.98, from_center);
    let near = vec2<f32>(
        height_at(t + vec2<i32>(1, 0)) - height_at(t - vec2<i32>(1, 0)),
        height_at(t + vec2<i32>(0, 1)) - height_at(t - vec2<i32>(0, 1))) / (2.0 * texel);
    let far = vec2<f32>(
        height_at(t + vec2<i32>(2, 0)) - height_at(t - vec2<i32>(2, 0)),
        height_at(t + vec2<i32>(0, 2)) - height_at(t - vec2<i32>(0, 2))) / (4.0 * texel);
    let slope = mix(near, far, wide);

    // How much sky the ground around here hides
    var hidden = 0.0;
    for (var a = 0; a < 8; a = a + 1) {
        let angle = (f32(a) + 0.5) * 0.78539816;
        let dir = vec2<f32>(cos(angle), sin(angle));
        var rise = 0.0;
        for (var s = 0; s < 4; s = s + 1) {
            let reach = f32(2 << u32(s));
            let q = height_at(t + vec2<i32>(round(dir * reach)));
            rise = max(rise, (q - h) / (reach * texel));
        }
        hidden = hidden + rise / sqrt(1.0 + rise * rise);
    }
    let open = 1.0 - hidden / 8.0;

    // 16-bit floats are too coarse for a whole dune: split off the round part
    let coarse = round(h * 4.0) * 0.25;
    textureStore(out, t, level.heights_layer, vec4<f32>(coarse, h - coarse, slope));
    textureStore(out, t, level.surface_layer, vec4<f32>(abs(sand.x) + sand.y, open, max(-sand.x, 0.0), sand.y));
}

/// Per-frame values for the terrain's shaders, in unused corner texels: it
/// saves updating every ring's material each frame.
@compute @workgroup_size(1)
fn mark(@builtin(global_invocation_id) id: vec3<u32>) {
    if (id.x >= LEVELS) { return; }
    let m = markers[id.x];
    textureStore(out, vec2<i32>(0, 0), m.layer, vec4<f32>(m.center, 0.0, 0.0));
    textureStore(out, vec2<i32>(2, 0), m.layer, vec4<f32>(m.aim, m.radius, m.strength));
}
