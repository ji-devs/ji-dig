//! The held tool: aiming, and digging strokes. A stroke is one movement of the
//! tool through the world: it drives into the sand, loads, lifts and throws.
//! What it cuts is what it carries, and what it carries is what lands.

use std::f32::consts::{PI, TAU};

use awsm_renderer::meshes::MeshKey;
use awsm_renderer::shadows::light_shadow::MeshShadowFlags;
use awsm_renderer::transforms::{Transform, TransformKey};
use awsm_renderer::AwsmRenderer;
use glam::{EulerRot, Mat3, Quat, Vec2, Vec3};

use crate::dust::Dust;
use crate::gpu::{OrJs, Result};
use crate::grains::Grains;
use crate::materials::Materials;
use crate::props::{self, Model};
use crate::protocol::{Controls, Sound};
use crate::rng::Rng;
use crate::sand::{Op, OpKind, Sand};
use crate::terrain::Marker;

struct Tool {
    model: fn() -> Model,
    /// Where the business end is along the model's Z axis.
    tip: f32,
    radius: f32,
    depth: f32,
    /// Seconds per stroke.
    period: f32,
    /// How far the blade pushes forward through the sand.
    push: f32,
    /// How far away the sand lands.
    toss: f32,
    /// Sizes of the movements in the air, relative to the shovel's.
    reach: f32,
    /// Flying grains per stroke.
    grains: usize,
    /// Size of the heap on the blade: across, along, high.
    heap: Vec3,
}

const TOOLS: [Tool; 3] = [
    Tool {
        model: props::shovel,
        tip: -0.74,
        radius: 0.27,
        depth: 0.17,
        period: 1.3,
        push: 0.24,
        toss: 1.45,
        reach: 1.0,
        grains: 950,
        heap: Vec3::new(0.1, 0.15, 0.085),
    },
    Tool {
        model: props::trowel,
        tip: -0.25,
        radius: 0.15,
        depth: 0.08,
        period: 0.78,
        push: 0.13,
        toss: 0.7,
        reach: 0.55,
        grains: 300,
        heap: Vec3::new(0.042, 0.075, 0.035),
    },
    Tool {
        model: props::brush,
        tip: -0.185,
        radius: 0.12,
        depth: 0.02,
        period: 0.62,
        push: 0.0,
        toss: 0.3,
        reach: 0.55,
        grains: 90,
        heap: Vec3::ZERO,
    },
];
const BRUSH: usize = 2;

const REACH: f32 = 3.0;
/// Clumps that carry the thrown sand to where it lands.
const CLUMPS: usize = 44;

// The parts of a stroke, as shares of its period.
const TOUCH: f32 = 0.17;
const STAB: f32 = 0.27;
const CUT: f32 = 0.45;
const LIFTED: f32 = 0.62;
const SWUNG: f32 = 0.74;
const FOLLOWED: f32 = 0.84;
/// While the sand leaves the blade.
const THROW: std::ops::Range<f32> = 0.675..0.755;

struct Stroke {
    time: f32,
    at: Vec3,
    forward: Vec2,
    /// Where the load is thrown.
    target: Vec2,
    side: f32,
    cut: f32,
    thrown: f32,
    /// Cubic metres on the blade.
    load: f32,
    spilled: f32,
}

/// Where a tool's tip is and how the tool is turned.
#[derive(Clone, Copy)]
struct Pose {
    tip: Vec3,
    turn: Quat,
}

impl Pose {
    /// `handle` points from the tip to the grip, `face` out of the blade.
    fn new(tip: Vec3, handle: Vec3, face: Vec3) -> Self {
        let z = handle.normalize();
        let x = face.cross(z).normalize_or(Vec3::X);
        Self { tip, turn: Quat::from_mat3(&Mat3::from_cols(x, z.cross(x), z)) }
    }

    fn towards(self, to: Self, t: f32) -> Self {
        let t = t.clamp(0.0, 1.0);
        let t = t * t * (3.0 - 2.0 * t);
        Self { tip: self.tip.lerp(to.tip, t), turn: self.turn.slerp(to.turn, t) }
    }
}

struct Hand {
    mesh: MeshKey,
    transform: TransformKey,
}

pub struct Toolbelt {
    selected: Option<usize>,
    hands: Vec<Hand>,
    heap: Hand,
    stroke: Option<Stroke>,
    raise: f32,
    aim: Option<Vec3>,
    /// The view's own movement, as angles (pitch, roll) and their speeds.
    kick: Vec2,
    kick_speed: Vec2,
    rng: Rng,
}

/// Where the player's eyes are and which way they look.
#[derive(Clone, Copy)]
pub struct Look {
    pub eye: Vec3,
    pub rotation: Quat,
    pub yaw: f32,
    pub aspect: f32,
}

/// What a stroke stirs up.
pub struct World<'a> {
    pub sand: &'a mut Sand,
    pub grains: &'a mut Grains,
    pub dust: &'a mut Dust,
    pub sounds: &'a mut Vec<(Sound, f32)>,
}

impl Toolbelt {
    pub fn new(renderer: &mut AwsmRenderer, materials: &Materials, rng: Rng) -> Result<Self> {
        let mut hand = |model: Model, receive: bool| {
            let transform = renderer.transforms.insert(Transform::IDENTITY, None);
            let mesh = renderer
                .add_raw_mesh(model.mesh(), transform, materials.prop)
                .or_js("tool mesh")?;
            renderer.set_mesh_hidden(mesh, true).or_js("tool mesh")?;
            renderer
                .set_mesh_shadow_flags(mesh, MeshShadowFlags { cast: true, receive })
                .or_js("tool shadow")?;
            Ok::<_, wasm_bindgen::JsValue>(Hand { mesh, transform })
        };
        let hands = TOOLS.iter().map(|tool| hand((tool.model)(), false)).collect::<Result<_>>()?;
        let heap = hand(props::heap(), false)?;
        Ok(Self {
            selected: None,
            hands,
            heap,
            stroke: None,
            raise: 0.0,
            aim: None,
            kick: Vec2::ZERO,
            kick_speed: Vec2::ZERO,
            rng,
        })
    }

    pub fn marker(&self) -> Marker {
        match (self.selected, self.aim, &self.stroke) {
            (Some(tool), Some(aim), None) => Marker {
                pos: Vec2::new(aim.x, aim.z),
                radius: TOOLS[tool].radius * 0.8,
                strength: 0.3,
            },
            _ => Marker::default(),
        }
    }

    /// The small tools are used kneeling.
    pub fn kneels(&self) -> bool {
        self.selected.is_some_and(|tool| tool > 0)
    }

    /// How the effort moves the view.
    pub fn kick(&self) -> Quat {
        Quat::from_euler(EulerRot::XYZ, self.kick.x, 0.0, self.kick.y)
    }

    fn jolt(&mut self, pitch: f32, roll: f32) {
        self.kick_speed += Vec2::new(pitch, roll);
    }

    pub fn update(
        &mut self,
        renderer: &mut AwsmRenderer,
        dt: f32,
        controls: &Controls,
        look: Look,
        sway: (f32, f32),
        world: &mut World,
    ) -> Result<()> {
        // A damped spring, in small enough steps to stay calm at any frame rate
        for _ in 0..4 {
            let pull = -self.kick * 95.0 - self.kick_speed * 13.0;
            self.kick_speed += pull * dt * 0.25;
            self.kick += self.kick_speed * dt * 0.25;
        }

        let wanted = controls.tool.filter(|&tool| tool < TOOLS.len());
        if wanted != self.selected {
            for (tool, showing) in [(self.selected, false), (wanted, true)] {
                if let Some(tool) = tool {
                    renderer.set_mesh_hidden(self.hands[tool].mesh, !showing).or_js("tool")?;
                }
            }
            self.selected = wanted;
            self.stroke = None;
            self.raise = 0.0;
        }

        self.aim = None;
        let mut heap = None;
        if let Some(index) = self.selected {
            let tool = &TOOLS[index];
            self.raise = (self.raise + dt * 3.5).min(1.0);
            self.aim = find_aim(look, world.sand);
            if self.stroke.is_none() && controls.dig && self.raise == 1.0 {
                self.stroke = self.aim.map(|at| self.begin(tool, look, at));
            }
            let rest = self.rest(index, look, sway);
            let mut pose = rest;
            if let Some(mut stroke) = self.stroke.take() {
                let before = stroke.time;
                stroke.time += dt / tool.period;
                if index == BRUSH {
                    pose = self.sweep(tool, &mut stroke, before, rest, world);
                } else {
                    pose = swing(tool, &stroke, look, rest);
                    self.dig(tool, &mut stroke, before, pose, world);
                    heap = heap_on(tool, &stroke, pose);
                }
                if stroke.time < 1.0 {
                    self.stroke = Some(stroke);
                }
            }
            renderer
                .transforms
                .set_local(
                    self.hands[index].transform,
                    Transform {
                        translation: pose.tip - pose.turn * Vec3::Z * tool.tip,
                        rotation: pose.turn,
                        scale: Vec3::ONE,
                    },
                )
                .or_js("tool")?;
        }
        renderer.set_mesh_hidden(self.heap.mesh, heap.is_none()).or_js("heap")?;
        if let Some(heap) = heap {
            renderer.transforms.set_local(self.heap.transform, heap).or_js("heap")?;
        }
        Ok(())
    }

    fn begin(&mut self, tool: &Tool, look: Look, at: Vec3) -> Stroke {
        let forward = -Vec2::new(look.yaw.sin(), look.yaw.cos());
        // To the right and a little ahead, never quite the same place
        let turn = self.rng.range(0.95, 1.3);
        let target = Vec2::new(at.x, at.z)
            + Vec2::from_angle(turn).rotate(forward) * tool.toss * self.rng.range(0.9, 1.12);
        // Nobody hits the same spot twice
        let miss = self.rng.disc() * tool.radius * 0.35;
        Stroke {
            time: 0.0,
            at: at + Vec3::new(miss.x, 0.0, miss.y),
            forward: Vec2::from_angle(self.rng.range(-0.25, 0.25)).rotate(forward),
            target,
            side: if self.rng.next() < 0.5 { -1.0 } else { 1.0 },
            cut: 0.0,
            thrown: 0.0,
            load: 0.0,
            spilled: 0.0,
        }
    }

    fn dig(&mut self, tool: &Tool, stroke: &mut Stroke, before: f32, pose: Pose, world: &mut World) {
        let passed = |t: f32| before < t && stroke.time >= t;
        let ground = Vec2::new(stroke.at.x, stroke.at.z);
        let size = tool.reach;

        if passed(TOUCH + 0.04) {
            world.sounds.push((Sound::Stab, size));
            self.jolt(-0.42 * size, 0.12 * size);
            world.dust.puff(stroke.at + Vec3::Y * 0.1, 0.36 * size, 0.8, Vec3::Y * 0.2);
            for _ in 0..(46.0 * size) as usize {
                let out = self.rng.disc() * 1.0;
                let start = stroke.at + Vec3::new(out.x, 0.0, out.y) * tool.radius * 0.5;
                let speed = Vec3::new(out.x * 0.9, self.rng.range(0.5, 1.7), out.y * 0.9) * size.sqrt();
                world.grains.throw(start, speed, self.rng.range(0.002, 0.006), 0.0);
            }
        }
        if passed(STAB) {
            world.sounds.push((Sound::Scrape, size));
        }

        // The blade works its way forward, deepest in the middle of the cut
        let cut = ((stroke.time - STAB + 0.04) / (CUT - STAB + 0.04)).clamp(0.0, 1.0);
        let part = cut - stroke.cut;
        if part > 0.0 {
            let along = (stroke.cut + cut) * 0.5;
            world.sand.push(Op {
                kind: OpKind::Scoop,
                pos: ground + stroke.forward * tool.push * (along - 0.35),
                dir: stroke.forward,
                radius: tool.radius * (0.82 + 0.3 * (along * PI).sin()),
                amount: tool.depth * part,
            });
            stroke.load += bowl(tool.radius, tool.depth * part);
            stroke.cut = cut;
        }

        // On the way up it loses a little over the edges
        if stroke.time > CUT && stroke.time < SWUNG {
            let due = ((stroke.time - CUT) / (SWUNG - CUT)).min(1.0);
            let count = (due * 70.0 * size) as usize - (stroke.spilled * 70.0 * size) as usize;
            let volume = bowl(tool.radius, tool.depth) * 0.1 / (70.0 * size);
            for _ in 0..count {
                let edge = Vec3::new(self.rng.range(-1.0, 1.0) * tool.heap.x, 0.01, self.rng.next() * tool.heap.y * 2.0);
                let drift = self.rng.disc() * 0.25;
                world.grains.throw(
                    pose.tip + pose.turn * edge,
                    Vec3::new(drift.x, -0.1, drift.y),
                    self.rng.range(0.002, 0.007),
                    volume,
                );
            }
            stroke.spilled = due;
        }

        if passed(THROW.start) {
            world.sounds.push((Sound::Toss, size));
            self.jolt(0.12 * size, -0.3 * size);
        }
        let thrown = ((stroke.time - THROW.start) / (THROW.end - THROW.start)).clamp(0.0, 1.0);
        let steps = |total: usize| (thrown * total as f32) as usize - (stroke.thrown * total as f32) as usize;
        let away = (stroke.target - ground).normalize_or(Vec2::X);
        let clumps = steps(CLUMPS);
        for i in 0..clumps + steps(tool.grains) {
            // Loosely gathered along the throw: some falls short, some flies on
            let long = (self.rng.next() + self.rng.next() + self.rng.next() - 1.5) * 0.4 * tool.toss;
            let wide = (self.rng.next() + self.rng.next() - 1.0) * 0.24 * tool.toss;
            let to = stroke.target + away * long + away.perp() * wide;
            let from = pose.tip
                + pose.turn
                    * Vec3::new(self.rng.range(-1.0, 1.0) * tool.heap.x, 0.02, self.rng.next() * tool.heap.y * 1.8);
            let fall = world.sand.height(to) - from.y;
            let time = (0.5 + 0.12 * long) * size.sqrt() * self.rng.range(0.92, 1.1);
            let run = (to - Vec2::new(from.x, from.z)) / time;
            let up = (fall + 0.5 * 9.8 * time * time) / time;
            let clump = i < clumps;
            let (grain, volume) = if clump {
                let carried = bowl(tool.radius, tool.depth) * 0.9 / CLUMPS as f32;
                (self.rng.range(0.004, 0.009) * size.sqrt(), carried)
            } else {
                (self.rng.range(0.0018, 0.0055), 0.0)
            };
            world.grains.throw(from, Vec3::new(run.x, up, run.y), grain, volume);
        }
        for _ in 0..steps(4) {
            let drift = Vec3::new(away.x, 0.25, away.y) * self.rng.range(0.5, 2.4) * size;
            world.dust.puff(pose.tip, 0.3 * size, 0.55, drift);
        }
        if passed(THROW.start + 0.4 * size.sqrt() / tool.period) {
            let y = world.sand.height(stroke.target);
            world.dust.puff(Vec3::new(stroke.target.x, y + 0.14, stroke.target.y), 0.6 * size, 0.85, Vec3::Y * 0.15);
        }
        stroke.thrown = thrown;
    }

    /// Side to side over the ground, flicking a little sand ahead of the bristles.
    fn sweep(&mut self, tool: &Tool, stroke: &mut Stroke, before: f32, rest: Pose, world: &mut World) -> Pose {
        let t = stroke.time;
        let forward = Vec3::new(stroke.forward.x, 0.0, stroke.forward.y);
        let right = forward.cross(Vec3::Y) * stroke.side;
        let swing = (t * TAU - PI * 0.5).sin();
        let speed = (t * TAU - PI * 0.5).cos();
        let mut tip = stroke.at + right * swing * 0.17 + forward * 0.05 * (t * 9.0).sin();
        tip.y = world.sand.height(Vec2::new(tip.x, tip.z)) + 0.004 + 0.03 * (1.0 - speed.abs()).powi(3);
        // Bristles trail behind the hand
        let handle = Vec3::Y * 0.8 - forward * 0.62 + right * speed * 0.42;
        let pose = Pose::new(tip, handle, forward + right * 0.2);

        if before < 0.03 || (before < 0.5 && t >= 0.5) {
            world.sounds.push((Sound::Brush, 1.0));
        }
        let part = (t - before) * speed.abs();
        let at = Vec2::new(tip.x, tip.z);
        world.sand.push(Op {
            kind: OpKind::Scoop,
            pos: at,
            dir: stroke.forward,
            radius: tool.radius,
            amount: tool.depth * part * 1.6,
        });
        let away = Vec2::new(right.x, right.z) * speed.signum();
        let count = (t * tool.grains as f32) as usize - (before * tool.grains as f32) as usize;
        let volume = bowl(tool.radius, tool.depth * part * 1.6) / count.max(1) as f32;
        for _ in 0..count {
            let scatter = self.rng.disc();
            let run = (away * self.rng.range(0.5, 1.3) + scatter * 0.35) * speed.abs().max(0.2);
            let start = tip + Vec3::new(scatter.x, 0.1, scatter.y) * 0.05;
            let up = self.rng.range(0.4, 1.1);
            world.grains.throw(start, Vec3::new(run.x, up, run.y), self.rng.range(0.002, 0.005), volume);
        }
        if before < 0.25 && t >= 0.25 || before < 0.75 && t >= 0.75 {
            let drift = Vec3::new(away.x, 0.2, away.y) * tool.toss;
            world.dust.puff(tip + Vec3::Y * 0.03, 0.14, 0.45, drift);
        }
        let settle = (t / 0.12).min((1.0 - t) / 0.12);
        rest.towards(pose, settle)
    }

    /// Held ready, swaying with the player's walk.
    fn rest(&self, index: usize, look: Look, (phase, amount): (f32, f32)) -> Pose {
        let lowered = (1.0 - self.raise).powi(2) * 0.5;
        let sway = Vec3::new(phase.sin() * 0.012, phase.cos().abs() * 0.014, 0.0) * amount;
        // Keep the tool in view on narrow, upright screens
        let side = (look.aspect / 1.2).min(1.0);
        let (position, angles) = match index {
            0 => (Vec3::new(0.3 * side, -0.29, -0.66), Vec3::new(-0.15, 0.28, 0.6)),
            1 => (Vec3::new(0.2 * side, -0.17, -0.42), Vec3::new(0.0, 0.35, 0.7)),
            _ => (Vec3::new(0.17 * side, -0.17, -0.52), Vec3::new(0.2, 0.25, 0.4)),
        };
        let turn = Quat::from_euler(EulerRot::XYZ, angles.x, angles.y, angles.z);
        let tip = position + sway - Vec3::Y * lowered + turn * Vec3::Z * TOOLS[index].tip;
        Pose { tip: look.eye + look.rotation * tip, turn: look.rotation * turn }
    }
}

/// The sand in a bowl-shaped cut (see `apply_ops` in sim.wgsl), in cubic metres.
fn bowl(radius: f32, depth: f32) -> f32 {
    depth * PI * radius * radius * 1.18 / 3.0
}

/// How a digging tool moves through one stroke.
fn swing(tool: &Tool, stroke: &Stroke, look: Look, rest: Pose) -> Pose {
    let up = Vec3::Y;
    let forward = Vec3::new(stroke.forward.x, 0.0, stroke.forward.y);
    let right = forward.cross(up);
    let size = tool.reach;
    let seen = |x: f32, y: f32, z: f32| look.eye + look.rotation * (Vec3::new(x, y, z) * size);
    let at = stroke.at;
    let deep = tool.depth * 0.8;

    let steep = up * 0.58 - forward * 0.8 + right * 0.24;
    let keys = [
        (0.0, rest),
        (TOUCH, Pose::new(at - forward * tool.push * 0.75 + up * 0.09 * size, steep, up)),
        (STAB, Pose::new(at - forward * tool.push * 0.4 - up * deep, steep, up)),
        (
            CUT,
            Pose::new(
                at + forward * tool.push * 0.75 - up * deep * 0.75,
                up * 0.42 - forward * 0.9 + right * 0.16,
                up,
            ),
        ),
        (LIFTED, Pose::new(seen(0.02, -0.3, -1.3), up * 0.16 - forward * 0.92 + right * 0.34, up - right * 0.12)),
        (SWUNG, Pose::new(seen(0.62, -0.2, -1.3), up * 0.05 - forward * 0.98 - right * 0.1, up * 0.6 + right * 0.8)),
        (FOLLOWED, Pose::new(seen(0.72, -0.2, -1.12), up * 0.0 - forward * 0.95 - right * 0.12, up * 0.25 + right)),
        (1.0, rest),
    ];
    let next = keys.iter().position(|(t, _)| *t > stroke.time).unwrap_or(keys.len() - 1);
    let ((t0, from), (t1, to)) = (keys[next - 1], keys[next]);
    from.towards(to, (stroke.time - t0) / (t1 - t0))
}

/// The load lying on the blade, while there is one.
fn heap_on(tool: &Tool, stroke: &Stroke, pose: Pose) -> Option<Transform> {
    let full = ((stroke.time - STAB) / (CUT - STAB)).clamp(0.0, 1.0) * (1.0 - stroke.thrown);
    if full <= 0.02 {
        return None;
    }
    let spread = full.sqrt();
    Some(Transform {
        translation: pose.tip + pose.turn * Vec3::new(0.0, -0.012 * tool.reach, tool.heap.y * 1.05),
        rotation: pose.turn,
        scale: Vec3::new(tool.heap.x * spread, tool.heap.z * full, tool.heap.y * spread),
    })
}

fn find_aim(look: Look, sand: &Sand) -> Option<Vec3> {
    let dir = look.rotation * Vec3::NEG_Z;
    let point = |t: f32| look.eye + dir * t;
    let below = |t: f32| {
        let p = point(t);
        p.y <= sand.height(Vec2::new(p.x, p.z))
    };
    let mut near = 0.0;
    let mut far = 0.2;
    while !below(far) {
        near = far;
        far += 0.08;
        if far > REACH {
            return None;
        }
    }
    for _ in 0..7 {
        let middle = (near + far) * 0.5;
        if below(middle) {
            far = middle;
        } else {
            near = middle;
        }
    }
    Some(point(far))
}
