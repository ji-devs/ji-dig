let eye = camera_from_raw(camera_raw).position;
let dir = normalize(input.world_position - eye);
let disc = smoothstep(0.9994, 0.9998, dot(dir, SUN));
return OpaqueShadingOutput(sky_color(dir) + vec3<f32>(6.0, 4.6, 3.0) * disc, 1.0);
