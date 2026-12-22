let paint = material_vertex_color(input, 0u);
let eye = camera_from_raw(camera_raw).position;
let time = frame_globals_from_raw(frame_globals_raw).time;
let v = input.surface_to_camera;
var n = normalize(input.world_normal);
if (dot(n, v) < 0.0) { n = -n; }
let lit = material_pixel_light_shadow(input, 0u);
let metal = paint.a;
let sun = SUN_LIGHT * lit;
var color = paint.rgb * (sun * max(dot(n, SUN), 0.0) * (1.0 - 0.6 * metal) + ambient(n)) * 0.5;
let shine = pow(max(dot(n, normalize(SUN + v)), 0.0), 60.0);
color = color + metal * (sun * shine * 0.7 + paint.rgb * sky_color(reflect(-v, n)) * 0.4);
return OpaqueShadingOutput(haze(color, input.world_position, eye, time), 1.0);
