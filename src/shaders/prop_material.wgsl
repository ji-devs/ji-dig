let paint = material_vertex_color(input, 0u);
let uv = material_uv(input, 0u);
let eye = camera_from_raw(camera_raw).position;
let time = frame_globals_from_raw(frame_globals_raw).time;
let v = input.surface_to_camera;
var n = normalize(input.world_normal);
if (dot(n, v) < 0.0) { n = -n; }
let lit = material_pixel_light_shadow(input, 0u) * cloud_shade(input.world_position.xz, time);
let sun = SUN_LIGHT * lit;
let sand_color = vec3<f32>(0.60, 0.42, 0.25);

if (paint.a > 1.5 && paint.a < 2.5) {
    // Loose sand. Light passes between the grains, so it has no hard dark side
    let grains = grain4(uv * 42.0, 8.0);
    let lumps = grain4(uv * 6.0, 9.0);
    n = normalize(n + (vec3<f32>(grains.y, 0.5, grains.z) - 0.5) * 0.5 + (vec3<f32>(lumps.y, 0.5, lumps.z) - 0.5) * 0.6);
    let toward = dot(n, SUN);
    let facing = 0.36 + 0.64 * max(toward, 0.0) + 0.24 * min(toward, 0.0);
    let tint = paint.rgb * (0.84 + 0.2 * grains.x + 0.12 * lumps.x);
    let color = tint * (sun * facing + ambient(n)) * 0.5;
    return OpaqueShadingOutput(haze(color, input.world_position, eye, time), 1.0);
}

// What the surface is made of
var base = paint.rgb;
var rough = 0.85;
var metal = 0.0;
var tilt = vec2<f32>(0.0);     // of the normal, across and along the tool
if (paint.a > 2.5) {
    // Wood: long fibres and darker growth rings under worn varnish
    let bend = grain4(uv * vec2<f32>(60.0, 5.0), 51.0);
    let rings = sin(uv.x * 700.0 + bend.x * 9.0 + bend.y * 4.0 + uv.y * 11.0);
    let fibre = grain4(vec2<f32>(uv.x * 1500.0 + bend.y * 3.0, uv.y * 26.0), 52.0);
    let hands = grain4(uv * vec2<f32>(45.0, 9.0), 53.0);
    base = base * (0.84 + 0.12 * rings) * (0.72 + 0.5 * fibre.x);
    let pores = smoothstep(0.72, 0.9, fibre.y);
    base = base * (1.0 - 0.45 * pores);
    let grip = smoothstep(0.45, 0.8, hands.x);
    base = mix(base, base * vec3<f32>(0.62, 0.55, 0.5), grip * 0.7);
    rough = 0.42 + 0.22 * fibre.z + 0.2 * pores - 0.1 * grip;
    tilt = vec2<f32>((fibre.x - 0.5) * 0.22 + pores * 0.1, 0.0);
} else if (paint.a > 0.5) {
    // Steel: scratched along its length, polished where it digs
    let worn = paint.r;
    let fine = grain4(uv * vec2<f32>(2600.0, 34.0), 54.0);
    let deep = grain4(uv * vec2<f32>(520.0, 9.0) + uv.yx * 60.0, 55.0);
    let stains = grain4(uv * 42.0, 56.0).x * 0.6 + grain4(uv * 130.0, 57.0).y * 0.4;
    let scratch = smoothstep(0.78, 0.96, deep.x);
    let rust = smoothstep(0.62, 0.86, stains * 0.75 + paint.b * 0.5) * (1.0 - worn);
    let dust = 0.75 * smoothstep(0.55, 1.25, grain4(uv * 19.0, 58.0).z * 0.35 + grain4(uv * 60.0, 63.0).y * 0.2 + grain4(uv * 420.0, 59.0).x * 0.4 + paint.g * 0.45);
    base = mix(vec3<f32>(0.36, 0.36, 0.37), vec3<f32>(0.66, 0.65, 0.63), clamp(worn + 0.35 * scratch, 0.0, 1.0)) * 0.88;
    base = base * (0.86 + 0.24 * stains);
    base = mix(base, vec3<f32>(0.20, 0.085, 0.035) * (0.6 + 0.8 * fine.y), rust);
    base = mix(base, sand_color, dust * 0.75);
    metal = (1.0 - rust) * (1.0 - dust * 0.85);
    rough = mix(mix(0.42, 0.2, worn) + 0.14 * (stains - 0.5) + 0.1 * scratch, 0.9, max(rust, dust));
    tilt = vec2<f32>((fine.x - 0.5) * 0.1 + (deep.y - 0.5) * 0.12, (stains - 0.5) * 0.06) * (1.0 - dust);
} else {
    let speck = grain4(input.world_position.xz * 210.0 + input.world_position.y * 90.0, 60.0);
    base = base * (0.84 + 0.32 * speck.x);
}
rough = clamp(rough, 0.12, 1.0);
n = normalize(n + input.world_bitangent * tilt.x + input.world_tangent * tilt.y);

// Cook-Torrance: GGX highlights, Smith shadowing, Schlick reflectance
let nv = max(dot(n, v), 0.03);
let nl = max(dot(n, SUN), 0.0);
let h = normalize(SUN + v);
let nh = max(dot(n, h), 0.0);
let a = rough * rough;
let spread = nh * nh * (a * a - 1.0) + 1.0;
let ggx = min(a * a / (3.14159 * spread * spread), 22.0);
let smith = 0.5 / max(nl * sqrt(nv * nv * (1.0 - a * a) + a * a) + nv * sqrt(nl * nl * (1.0 - a * a) + a * a), 0.001);
let f0 = mix(vec3<f32>(0.04), base, metal);
let fresnel = f0 + (1.0 - f0) * pow(1.0 - max(dot(h, v), 0.0), 5.0);
let diffuse = base * (1.0 - metal);
var color = diffuse * (sun * nl + ambient(n)) * 0.5 + sun * nl * ggx * smith * fresnel * 1.4;

// It mirrors the desert: sky above, sunlit sand below, blurred by roughness
let ray = reflect(-v, n);
let blur = 0.05 + rough * 0.75;
let above = smoothstep(-blur, blur, ray.y);
let overhead = mix(sky_color(normalize(vec3<f32>(ray.x, max(ray.y, 0.02), ray.z))), vec3<f32>(0.52, 0.55, 0.62), rough * 0.7);
let world = mix(sand_color * vec3<f32>(1.15, 1.08, 1.0) * (0.45 + 0.55 * lit), overhead, above);
let split = vec4<f32>(-1.0, -0.0275, -0.572, 0.022) * rough + vec4<f32>(1.0, 0.0425, 1.04, -0.04);
let bias = min(split.x * split.x, exp2(-9.28 * nv)) * split.x + split.y;
let ab = vec2<f32>(-1.04, 1.04) * bias + split.zw;
color = color + world * (f0 * ab.x + ab.y);
return OpaqueShadingOutput(haze(color, input.world_position, eye, time), 1.0);
