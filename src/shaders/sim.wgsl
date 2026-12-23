// The sand. Each cell holds two amounts in metres, relative to the untouched
// dune: `bed` (packed sand, negative where it was dug out) and `loose` (sand on
// top that is free to run). Loose sand slides wherever it is steeper than its
// angle of repose; packed sand stands much steeper, then crumbles into loose.

const CELL: f32 = {CELL};
const SIM: i32 = {SIM};
const WORLD_MASK: i32 = {WORLD_MASK};
const WORLD: i32 = WORLD_MASK + 1;

const REPOSE: f32 = 0.60;      // slope of a resting heap of dry sand, about 32 degrees
const FLOW: f32 = 0.075;       // share of the excess that moves per step and neighbour
const CREEP: f32 = 0.0009;     // share that evens out even on gentle slopes, so heaps end up smooth
const MAX_DEPTH: f32 = -2.2;

const OP_SCOOP: u32 = 0u;
const OP_DEPOSIT: u32 = 1u;
const OP_DENT: u32 = 2u;

struct Sim {
    origin: vec2<i32>,         // world cell of the simulated window's corner
    world_origin: vec2<i32>,   // same, for the much larger remembered area
    old_world_origin: vec2<i32>,
    op_count: u32,
    pad: u32,
};

struct Op {
    pos: vec2<f32>,            // metres from the window's corner
    dir: vec2<f32>,            // the long axis
    radius: f32,
    amount: f32,
    kind: u32,
    seed: f32,
};

@group(0) @binding(0) var<uniform> sim: Sim;
@group(0) @binding(1) var<storage, read_write> world: array<u32>;
@group(0) @binding(2) var<storage, read_write> front: array<vec2<f32>>;
@group(0) @binding(3) var<storage, read_write> back: array<vec2<f32>>;
/// The untouched dune, and how much steeper (+) or flatter (-) sand rests here.
@group(0) @binding(4) var<storage, read_write> base: array<vec2<f32>>;
@group(0) @binding(5) var<storage, read> ops: array<Op>;
@group(0) @binding(6) var<storage, read_write> result: array<f32>;

fn world_index(cell: vec2<i32>) -> u32 {
    let c = cell & vec2<i32>(WORLD_MASK);
    return u32(c.y * WORLD + c.x);
}

fn inside(id: vec3<u32>) -> bool {
    return all(vec2<i32>(id.xy) < vec2<i32>(SIM));
}

fn index(id: vec3<u32>) -> u32 {
    return id.y * u32(SIM) + id.x;
}

/// The remembered area moved: forget what is now out of range, because the
/// same memory holds the ground that came into range.
@compute @workgroup_size(16, 16)
fn forget(@builtin(global_invocation_id) id: vec3<u32>) {
    let slot = vec2<i32>(id.xy);
    let cell = sim.world_origin + ((slot - sim.world_origin) & vec2<i32>(WORLD_MASK));
    let old = cell - sim.old_world_origin;
    if (any(old < vec2<i32>(0)) || any(old >= vec2<i32>(WORLD))) {
        world[world_index(cell)] = 0u;
    }
}

@compute @workgroup_size(8, 8)
fn load_base(@builtin(global_invocation_id) id: vec3<u32>) {
    if (!inside(id)) { return; }
    let p = vec2<f32>(sim.origin + vec2<i32>(id.xy)) * CELL;
    let uneven = 0.17 * noise2(p * 3.1, 41u) + 0.05 * noise2(p * 11.0, 42u);
    base[index(id)] = vec2<f32>(dune_height(p), uneven);
}

@compute @workgroup_size(8, 8)
fn load_sand(@builtin(global_invocation_id) id: vec3<u32>) {
    if (!inside(id)) { return; }
    let packed = world[world_index(sim.origin + vec2<i32>(id.xy))];
    front[index(id)] = unpack2x16snorm(packed) * 3.0;
}

@compute @workgroup_size(8, 8)
fn apply_ops(@builtin(global_invocation_id) id: vec3<u32>) {
    if (!inside(id)) { return; }
    let i = index(id);
    var bed = front[i].x;
    var loose = front[i].y;
    let p = vec2<f32>(id.xy) * CELL;
    // Hands and blades don't cut perfect circles
    let q0 = vec2<f32>(sim.origin) * CELL + p;
    let rough = noise2(q0 * 5.0, 40u) + 0.22 * noise2(q0 * 13.0, 43u);
    for (var n = 0u; n < sim.op_count; n = n + 1u) {
        let op = ops[n];
        let to = p - op.pos;
        let along = dot(to, op.dir) / 1.18;
        let across = dot(to, vec2<f32>(-op.dir.y, op.dir.x));
        let q = length(vec2<f32>(along, across)) / op.radius * (1.0 + 0.2 * rough);
        if (q >= 1.7) { continue; }
        let bowl = max(1.0 - q * q, 0.0);
        if (op.kind == OP_DEPOSIT) {
            loose = loose + op.amount * bowl * bowl;
            continue;
        }
        let want = op.amount * bowl * bowl;
        let take = clamp(bed + loose - MAX_DEPTH, 0.0, want);
        let from_loose = min(loose, take);
        loose = loose - from_loose;
        bed = bed - (take - from_loose);
        if (op.kind == OP_SCOOP) {
            // The blade breaks up a little more than it carries away
            let crumbs = 0.2 * take * (0.6 + 0.8 * max(rough, 0.0));
            bed = bed - crumbs;
            loose = loose + crumbs;
        } else {
            // A foot pushes up a small rim
            let rim = (q - 1.25) / 0.45;
            loose = loose + 0.22 * op.amount * max(1.0 - rim * rim, 0.0);
        }
    }
    front[i] = vec2<f32>(bed, loose);
}

const NEAR = array<vec2<i32>, 8>(
    vec2<i32>(1, 0), vec2<i32>(-1, 0), vec2<i32>(0, 1), vec2<i32>(0, -1),
    vec2<i32>(1, 1), vec2<i32>(-1, -1), vec2<i32>(1, -1), vec2<i32>(-1, 1));
const WIDE = array<vec2<i32>, 8>(
    vec2<i32>(2, 1), vec2<i32>(-2, -1), vec2<i32>(1, 2), vec2<i32>(-1, -2),
    vec2<i32>(2, -1), vec2<i32>(-2, 1), vec2<i32>(1, -2), vec2<i32>(-1, 2));

/// One step of sliding. Each cell works out both sides of every exchange from
/// the same numbers its neighbour uses, so no sand is made or lost.
///
/// Steps alternate between the 8 nearest cells and the 8 a knight's move away:
/// with 16 directions a heap comes out round instead of eight-sided.
fn slide_step(id: vec3<u32>, wide: bool) {
    let i = index(id);
    let here = front[i];
    let ground = base[i];
    let height = ground.x + here.x + here.y;
    var gain = 0.0;
    var overhang = 0.0;
    // Dry sand near the top gives way early; further down it is damp and stands
    let stands = (0.92 + 1.1 * smoothstep(0.04, 0.55, -here.x)) * (1.0 + 0.8 * ground.y);
    for (var n = 0; n < 8; n = n + 1) {
        let offset = select(NEAR[n], WIDE[n], wide);
        let c = vec2<i32>(id.xy) + offset;
        if (any(c < vec2<i32>(0)) || any(c >= vec2<i32>(SIM))) { continue; }
        let j = u32(c.y * SIM + c.x);
        let there = front[j];
        let run = CELL * length(vec2<f32>(offset));
        let k = FLOW * CELL / run;
        // No two patches of sand rest at quite the same angle
        let repose = REPOSE * (1.0 + 0.5 * (ground.y + base[j].y)) * run;
        let drop = height - (base[j].x + there.x + there.y);
        let leaves = min((max(drop - repose, 0.0) * k + max(drop, 0.0) * CREEP), here.y * 0.125);
        let arrives = min((max(-drop - repose, 0.0) * k + max(-drop, 0.0) * CREEP), there.y * 0.125);
        gain = gain + arrives - leaves;
        overhang = max(overhang, drop - stands * run);
    }
    // A wall that is too steep crumbles, but only where it is bare
    let crumble = clamp(overhang * 0.1, 0.0, 0.0006) * (1.0 - smoothstep(0.002, 0.02, here.y));
    back[i] = vec2<f32>(here.x - crumble, max(here.y + gain, 0.0) + crumble);
}

@compute @workgroup_size(8, 8)
fn slide(@builtin(global_invocation_id) id: vec3<u32>) {
    if (inside(id)) { slide_step(id, false); }
}

@compute @workgroup_size(8, 8)
fn slide_wide(@builtin(global_invocation_id) id: vec3<u32>) {
    if (inside(id)) { slide_step(id, true); }
}

@compute @workgroup_size(8, 8)
fn store_sand(@builtin(global_invocation_id) id: vec3<u32>) {
    if (!inside(id)) { return; }
    let i = index(id);
    let sand = front[i];
    world[world_index(sim.origin + vec2<i32>(id.xy))] = pack2x16snorm(sand / 3.0);
    result[i] = sand.x + sand.y;
}
