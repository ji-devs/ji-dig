let paint = material_vertex_color(input, 0u);
let eye = camera_from_raw(camera_raw).position;
let time = frame_globals_from_raw(frame_globals_raw).time;
let v = input.surface_to_camera;
var n = normalize(input.world_normal);
if (dot(n, v) < 0.0) { n = -n; }
let lit = material_pixel_light_shadow(input, 0u);
let metal = select(paint.a, 0.0, paint.a > 1.5);
var tint = paint.rgb;
if (paint.a > 1.5) {
    let uv = material_uv(input, 0u);
    let grains = grain4(uv * 42.0, 8.0);
    let lumps = grain4(uv * 6.0, 9.0);
    tint = tint * (0.86 + 0.18 * grains.x + 0.1 * lumps.x);
    n = normalize(n + (vec3<f32>(grains.y, 0.5, grains.z) - 0.5) * 0.5 + (vec3<f32>(lumps.y, 0.5, lumps.z) - 0.5) * 0.5);
}
let sun = SUN_LIGHT * lit;
// Light passes between grains and around them, so loose sand has no hard dark side
let toward = dot(n, SUN);
let facing = select(max(toward, 0.0), 0.38 + 0.62 * toward * step(0.0, toward) + 0.24 * min(toward, 0.0), paint.a > 1.5);
var color = tint * (sun * facing * (1.0 - 0.6 * metal) + ambient(n)) * 0.5;
let shine = pow(max(dot(n, normalize(SUN + v)), 0.0), 60.0);
color = color + metal * (sun * shine * 0.7 + paint.rgb * sky_color(reflect(-v, n)) * 0.4);
return OpaqueShadingOutput(haze(color, input.world_position, eye, time), 1.0);
