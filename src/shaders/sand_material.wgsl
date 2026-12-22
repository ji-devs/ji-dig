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

let mottle = grain4(p * 0.8, 1.0);
let coarse = grain4(p * 150.0, 2.0);
let fine = grain4(p * 420.0, 3.0);
let see_coarse = 1.0 - smoothstep(0.3, 1.2, width * 150.0);
let see_fine = 1.0 - smoothstep(0.3, 1.2, width * 420.0);

let disturbed = smoothstep(0.002, 0.022, surface.x + (coarse.x - 0.5) * 0.008 * see_coarse);
let damp = smoothstep(0.05, 0.65, surface.z) * (1.0 - 0.75 * smoothstep(0.0, 0.035, surface.w));
var albedo = mix(vec3<f32>(0.62, 0.43, 0.245), vec3<f32>(0.70, 0.51, 0.31), grain4(p * 0.0137, 4.0).x * 0.7 + mottle.y * 0.3);
albedo = albedo * mix(1.0, 0.94, disturbed);
albedo = mix(albedo, vec3<f32>(0.40, 0.26, 0.145), damp * 0.85);
albedo = albedo * (1.0 + (coarse.y - 0.5) * 0.34 * see_coarse + (fine.y - 0.5) * 0.42 * see_fine);

// Wind ripples, erased wherever the sand has been moved
let wind = vec2<f32>(0.8645, 0.5026);
let warp = sin(p.y * 1.3 + sin(p.x * 0.7)) * 1.5 + 0.75 * sin(p.y * 3.1 + p.x * 1.7) + 3.0 * sin(p.x * 0.23 + p.y * 0.31);
let phase = dot(p, wind) * 38.0 + warp;
let strength = 0.55 + 0.45 * sin(p.x * 0.19 + 1.3 * sin(p.y * 0.13));
let see_ripples = 1.0 - smoothstep(0.6, 2.2, width * 42.0);
let ripple = (cos(phase) + 0.35 * cos(2.0 * phase)) * 0.21 * strength * see_ripples * (1.0 - disturbed);
var tilt = -heights.zw + wind * ripple;
tilt = tilt + (coarse.zw - 0.5) * (0.30 + 0.35 * disturbed) * see_coarse;
tilt = tilt + (fine.zw - 0.5) * 0.45 * see_fine;
let n = normalize(vec3<f32>(tilt.x, 1.0, tilt.y));

let v = input.surface_to_camera;
let lit = material_pixel_light_shadow(input, 0u);
// Rough grains light up more evenly than a smooth surface would
let facing = max(dot(n, SUN), 0.0);
let sun = SUN_LIGHT * lit * facing * (0.82 + 0.18 * pow(1.0 - max(dot(n, v), 0.0), 2.0));
let open = surface.y;
let bounce = vec3<f32>(0.30, 0.17, 0.08) * (1.0 - open);
var color = albedo * (sun + ambient(n) * open * open + bounce) * 0.5;

// Now and then a grain catches the sun
let spark = cell_hash(p * 260.0, 7.0);
let glint_n = normalize(n + (spark.xyz - 0.5) * 1.5);
let glint = pow(max(dot(glint_n, normalize(SUN + v)), 0.0), 220.0) * step(0.86, spark.w);
color = color + SUN_LIGHT * glint * lit * (1.0 - damp) * (1.0 - smoothstep(0.25, 1.0, width * 260.0)) * 1.4;

// Where the tool will bite
let mark = material_sample_heights(m, vec2<f32>(2.5, 0.5) / {TEX});
if (mark.w > 0.0) {
    let grid = (uv * {TEX} - 8.5) * 0.5;
    let off = abs(length(grid - mark.xy) * m.cell - mark.z);
    let ring = 1.0 - smoothstep(0.004, 0.004 + max(width, 0.003) * 1.5, off);
    color = mix(color, vec3<f32>(1.0, 0.95, 0.84), ring * mark.w);
}
return OpaqueShadingOutput(haze(color, pos, eye, time), 1.0);
