let eye = camera_from_raw(camera_raw).position;
let time = frame_globals_from_raw(frame_globals_raw).time;
let dir = normalize(input.world_position - eye);
let s = max(dot(dir, SUN), 0.0);
var color = sky_color(dir);
var clear = 1.0;
if (dir.y > 0.01) {
    let fade = smoothstep(0.01, 0.16, dir.y);
    // High wisps, slowly
    let high = dir.xz / (dir.y + 0.16) + vec2<f32>(time * 0.004, 0.0);
    let bent = high + (grain4(high * 1.1, 41.0).xy - 0.5) * 0.9;
    let along = vec2<f32>(dot(bent, vec2<f32>(0.94, 0.34)), dot(bent, vec2<f32>(-0.34, 0.94)));
    let wisps = grain4(along * vec2<f32>(0.9, 5.0), 42.0).x * 0.5
        + grain4(along * vec2<f32>(2.6, 15.0), 43.0).y * 0.3
        + grain4(along * vec2<f32>(7.0, 38.0), 44.0).z * 0.2;
    let cover = grain4(high * 0.62 + 3.0, 45.0).x;
    let veil = smoothstep(0.42, 0.95, wisps * (0.55 + 0.9 * cover)) * fade;
    color = mix(color, vec3<f32>(1.0, 0.90, 0.80) * (0.95 + 0.7 * pow(s, 8.0)), veil * 0.45);

    // Low, heaped clouds that sail past and slowly boil
    let low = dir.xz / (dir.y + 0.09) * 0.95;
    let thick = cloud_density(low, time);
    if (thick > 0.0) {
        // The further light had to come through the cloud, the darker it is here
        let step = normalize(SUN.xz) * 0.10;
        let through = cloud_density(low + step, time) + 0.7 * cloud_density(low + step * 2.4, time);
        let light = exp(-1.5 * through) * (1.0 - 0.35 * thick);
        let glow = pow(s, 7.0);
        var cloud = mix(vec3<f32>(0.50, 0.49, 0.56), vec3<f32>(1.32, 1.14, 0.94), light);
        cloud = cloud + vec3<f32>(1.0, 0.72, 0.42) * glow * (1.0 - thick) * 1.3;
        let shown = smoothstep(0.0, 0.42, thick) * fade;
        color = mix(color, mix(sky_color(dir), cloud, 0.35 + 0.65 * smoothstep(0.03, 0.3, dir.y)), shown * 0.94);
        clear = 1.0 - shown;
    }
}
// The sun, its burning rim, and a halo that breathes with the dusty air
let disc = smoothstep(0.99935, 0.99965, s) * 9.0 + pow(s, 1800.0) * 2.2;
let halo = pow(s, 90.0) * (0.30 + 0.05 * sin(time * 0.7) + 0.03 * sin(time * 1.9));
color = color + vec3<f32>(1.0, 0.80, 0.52) * (disc * clear + halo * (0.4 + 0.6 * clear));
return OpaqueShadingOutput(color, 1.0);
