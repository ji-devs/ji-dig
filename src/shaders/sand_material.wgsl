let m = input.material;
let uv = material_uv(input, 0u);
let heights = material_sample_heights(m, uv);
let surface = material_sample_surface(m, uv);
let eye = camera_from_raw(camera_raw).position;
let time = frame_globals_from_raw(frame_globals_raw).time;
let pos = input.world_position;
let p = pos.xz;
let dist = length(pos - eye);

// Width of this pixel on the ground: patterns finer than that must fade out
let d = material_uv_derivs(input) * {TEX} * 0.5 * m.cell;
let width = max(max(length(d.xz), length(d.yw)), 0.0004);

let broad = grain4(p * 0.045, 1.0);
let patches = grain4(p * 0.31, 2.0);
let lumps = grain4(p * 2.3, 3.0);
let clods = grain4(p * 34.0, 4.0);
let grains = grain4(p * 330.0, 5.0);
let specks = grain4(p * 120.0, 8.0);
let see_specks = 1.0 - smoothstep(0.35, 1.3, width * 120.0);
let see_clods = 1.0 - smoothstep(0.3, 1.2, width * 34.0);
let see_grains = 1.0 - smoothstep(0.3, 1.2, width * 330.0);

let disturbed = smoothstep(0.002, 0.03, surface.x + (clods.x - 0.5) * 0.012 * see_clods + (lumps.x - 0.5) * 0.008);
let damp = smoothstep(0.06, 0.7, surface.z + (lumps.y - 0.5) * 0.08) * (1.0 - 0.8 * smoothstep(0.0, 0.03, surface.w));

// Ripples come and go with the shelter of the ground, and stop at moved sand
let strength = smoothstep(0.24, 0.72, patches.x * 0.62 + lumps.z * 0.2 + broad.w * 0.18);
let see_ripples = (1.0 - smoothstep(0.5, 2.2, width * 56.0)) * (1.0 - disturbed);
var ripples = vec4<f32>(0.0);
if (see_ripples > 0.0) {
    ripples = wind_ripples(p);
    ripples = ripples * vec4<f32>(vec3<f32>(ripples.w), 1.0) * see_ripples * (0.12 + 0.88 * strength);
}

// Pale, golden and iron-red sand, sorted by the wind: coarse and light on crests
var albedo = mix(vec3<f32>(0.64, 0.43, 0.235), vec3<f32>(0.74, 0.55, 0.345), broad.x * 0.65 + patches.y * 0.35);
albedo = mix(albedo, vec3<f32>(0.63, 0.365, 0.19), 0.45 * smoothstep(0.45, 0.95, broad.y * 0.7 + patches.z * 0.3));
albedo = albedo * (1.0 + 0.09 * ripples.z);
albedo = mix(albedo, albedo * vec3<f32>(0.93, 0.90, 0.86), disturbed);
albedo = mix(albedo, vec3<f32>(0.37, 0.235, 0.13), damp * 0.85);
// Thrown-up sand comes from below: darker, and patchy where it dried or slid
let dug = smoothstep(0.012, 0.07, surface.w + (lumps.x - 0.5) * 0.03 + (clods.z - 0.5) * 0.02 * see_clods);
albedo = mix(albedo, vec3<f32>(0.565, 0.38, 0.22) * (0.88 + 0.24 * lumps.w), dug * 0.8);
albedo = albedo * (1.0 + (grains.y - 0.5) * 0.2 * see_grains + (specks.y - 0.5) * 0.13 * see_specks + (clods.y - 0.5) * 0.05 * disturbed * see_clods);

var tilt = -heights.zw - ripples.xy * 0.2;
tilt = tilt + (lumps.zw - 0.5) * 0.05 + (patches.zw - 0.5) * 0.05;
// Heaps are lumpy: clods, small slips and hollows
let slips = grain4(p * 8.5 + lumps.xy * 1.3, 9.0);
let crumbs = grain4(p * 19.0 + slips.xy, 10.0);
tilt = tilt + ((slips.zw - 0.5) * 0.42 + (crumbs.zw - 0.5) * 0.34 * (1.0 - smoothstep(0.3, 1.2, width * 19.0))) * dug;
tilt = tilt + (clods.zw - 0.5) * (0.02 + 0.13 * disturbed) * see_clods;
tilt = tilt + (specks.zw - 0.5) * (0.07 + 0.09 * disturbed) * see_specks;
tilt = tilt + (grains.zw - 0.5) * (0.16 + 0.1 * disturbed) * see_grains;
let n = normalize(vec3<f32>(tilt.x, 1.0, tilt.y));

let v = input.surface_to_camera;
let lit = material_pixel_light_shadow(input, 0u) * cloud_shade(p, time);
let toward = dot(n, SUN);
// Light seeps between the grains: the edge of shade is soft and warm
let facing = max(toward, 0.0) + 0.09 * max(1.0 - abs(toward) * 2.5, 0.0);
let rim = pow(1.0 - max(dot(n, v), 0.0), 3.0) * max(dot(-v, SUN), 0.0);
let sun = SUN_LIGHT * lit * (facing * 1.12 + rim * 0.22);
let seep = vec3<f32>(0.30, 0.10, 0.02) * lit * max(1.0 - abs(toward) * 3.0, 0.0) * 0.35;
let open = surface.y;
let bounce = vec3<f32>(0.34, 0.19, 0.085) * (1.0 - open);
var color = albedo * (sun + seep + ambient(n) * open * open + bounce) * 0.5;

// Now and then a grain catches the sun
let spark = cell_hash(p * 260.0, 7.0);
let glint_n = normalize(n + (spark.xyz - 0.5) * 1.5);
let glint = pow(max(dot(glint_n, normalize(SUN + v)), 0.0), 220.0) * step(0.86, spark.w);
color = color + SUN_LIGHT * glint * lit * (1.0 - damp) * (1.0 - smoothstep(0.25, 1.0, width * 260.0)) * 1.4;

// Sand on the move: thin veils sliding over the ground with the wind
let along = dot(p, vec2<f32>(0.8763, 0.4817));
let across = dot(p, vec2<f32>(-0.4817, 0.8763));
let veil = grain4(vec2<f32>(along * 0.22 - time * 1.15, across * 1.5 + 0.5 * sin(along * 0.4 - time * 0.6)), 6.0).x
    * grain4(vec2<f32>(along * 0.07 - time * 0.42, across * 0.16), 7.0).y;
let drift = smoothstep(0.36, 0.72, veil) * smoothstep(3.0, 14.0, dist) * (1.0 - max(dot(n, v), 0.0) * 0.8);
color = mix(color, vec3<f32>(0.80, 0.60, 0.39) * (0.55 + 0.75 * lit), drift * 0.32);

// Where the tool will bite
let mark = material_sample_heights(m, vec2<f32>(2.5, 0.5) / {TEX});
if (mark.w > 0.0) {
    let grid = (uv * {TEX} - 8.5) * 0.5;
    let off = abs(length(grid - mark.xy) * m.cell - mark.z);
    let ring = 1.0 - smoothstep(0.004, 0.004 + max(width, 0.003) * 1.5, off);
    color = mix(color, vec3<f32>(1.0, 0.95, 0.84), ring * mark.w);
}
return OpaqueShadingOutput(haze(color, pos, eye, time), 1.0);
