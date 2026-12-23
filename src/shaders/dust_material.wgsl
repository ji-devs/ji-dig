let eye = camera_from_raw(camera_raw).position;
let time = frame_globals_from_raw(frame_globals_raw).time;
let at = material_uv(input, 0u) * 2.0 - 1.0;
let seed = input.material.seed;
let drift = vec2<f32>(time * 0.22, -time * 0.16);
let bent = at + (grain4(at * 1.3 + seed * 5.7 + drift, 33.0).xy - 0.5) * 0.7;
let swirl = grain4(bent * 1.9 + seed * 7.3, 31.0).x * 0.55
    + grain4(bent * 4.3 - seed * 3.1 - drift, 32.0).y * 0.3
    + grain4(bent * 9.7 + seed * 1.9 + drift, 34.0).z * 0.15;
let body = max(1.0 - dot(at, at), 0.0);
let thick = body * smoothstep(0.34, 0.8, swirl * (0.55 + 0.75 * body));
let alpha = min(input.material.fade * thick * 0.8, 0.5);
// Bright where thin or facing the sun, shaded underneath
let through = pow(max(dot(-input.surface_to_camera, SUN), 0.0), 6.0);
let light = mix(0.72, 1.12, clamp(0.5 + 0.35 * at.y - 0.35 * at.x + (0.5 - swirl) * 0.9, 0.0, 1.0));
let color = vec3<f32>(1.0, 0.75, 0.49) * (light + 0.9 * through) * (0.35 + 0.65 * cloud_shade(input.world_position.xz, time));
return TransparentShadingOutput(vec4<f32>(haze(color, input.world_position, eye, time) * alpha, alpha));
