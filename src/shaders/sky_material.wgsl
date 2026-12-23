let eye = camera_from_raw(camera_raw).position;
let dir = normalize(input.world_position - eye);
let disc = smoothstep(0.9994, 0.9998, dot(dir, SUN));
// Wisps of high cloud, drawn out by the wind up there
var color = sky_color(dir);
if (dir.y > 0.02) {
    let time = frame_globals_from_raw(frame_globals_raw).time;
    let at = dir.xz / (dir.y + 0.16) + vec2<f32>(time * 0.0016, 0.0);
    let bent = at + (grain4(at * 1.1, 41.0).xy - 0.5) * 0.9;
    let along = vec2<f32>(dot(bent, vec2<f32>(0.94, 0.34)), dot(bent, vec2<f32>(-0.34, 0.94)));
    let wisps = grain4(along * vec2<f32>(0.9, 5.0), 42.0).x * 0.5
        + grain4(along * vec2<f32>(2.6, 15.0), 43.0).y * 0.3
        + grain4(along * vec2<f32>(7.0, 38.0), 44.0).z * 0.2;
    let cover = grain4(at * 0.62 + 3.0, 45.0).x;
    let cloud = smoothstep(0.42, 0.95, wisps * (0.55 + 0.9 * cover)) * smoothstep(0.02, 0.2, dir.y);
    let glow = pow(max(dot(dir, SUN), 0.0), 8.0);
    color = mix(color, vec3<f32>(1.0, 0.90, 0.80) * (0.95 + 0.7 * glow), cloud * 0.6);
}
return OpaqueShadingOutput(color + vec3<f32>(6.0, 4.6, 3.0) * disc, 1.0);
