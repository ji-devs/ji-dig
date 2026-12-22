// Grid vertices take their height from the ring's texture. Towards the outer
// edge, odd vertices slide onto the next ring's coarser surface: no cracks.
let texel = 1.0 / {TEX};
let grid = round((input.uv[0] * {TEX} - 8.5) * 0.5);
let center = material_sample_heights(input.material, vec2<f32>(0.5, 0.5) * texel).xy;
let here = material_sample_heights(input.material, input.uv[0]);
let off = abs(grid - center) / {MORPH_END};
let morph = smoothstep(0.7, 1.0, max(off.x, off.y));
var height = here.x + here.y;
let odd = vec2<f32>(vec2<i32>(grid) & vec2<i32>(1));
if (morph > 0.0 && odd.x + odd.y > 0.0) {
    let side = vec2<f32>(odd.x, -odd.y) * 2.0 * texel;
    let a = material_sample_heights(input.material, input.uv[0] + side);
    let b = material_sample_heights(input.material, input.uv[0] - side);
    height = mix(height, 0.5 * (a.x + a.y + b.x + b.y), morph);
}
// The ring's transform scales x and z by its cell size, so undo that in the normal
var o: VertexDisplaceOutput;
o.position = vec3<f32>(grid.x, height, grid.y);
o.normal = normalize(vec3<f32>(-here.z * input.material.cell, 1.0, -here.w * input.material.cell));
o.tangent = input.tangent;
return o;
