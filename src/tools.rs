//! The held tool: aiming, and digging strokes. A stroke is one movement of the
//! tool through the world: it drives into the sand, loads, lifts, carries the
//! load to the heap and pours it out.
//! What it cuts is what it carries, and what it carries is what lands.

use std::f32::consts::{PI, TAU};

use awsm_renderer::meshes::MeshKey;
use awsm_renderer::shadows::light_shadow::MeshShadowFlags;
use awsm_renderer::transforms::{Transform, TransformKey};
use awsm_renderer::AwsmRenderer;
use glam::{EulerRot, Mat3, Quat, Vec2, Vec3};

use crate::dust::Dust;
use crate::gpu::{OrJs, Result};
use crate::grains::{Grain, Grains};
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
    /// How far from the hole the sand is poured out.
    aside: f32,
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
        tip: -0.77,
        radius: 0.225,
        depth: 0.215,
        period: 1.65,
        push: 0.24,
        aside: 1.2,
        reach: 1.0,
        grains: 1500,
        heap: Vec3::new(0.135, 0.18, 0.13),
    },
    Tool {
        model: props::trowel,
        tip: -0.25,
        radius: 0.115,
        depth: 0.075,
        period: 1.15,
        push: 0.12,
        aside: 0.56,
        reach: 0.55,
        grains: 480,
        heap: Vec3::new(0.047, 0.08, 0.045),
    },
    Tool {
        model: props::brush,
        tip: -0.185,
        radius: 0.12,
        depth: 0.02,
        period: 0.62,
        push: 0.0,
        aside: 0.3,
        reach: 0.55,
        grains: 90,
        heap: Vec3::ZERO,
    },
];
const BRUSH: usize = 2;

const REACH: f32 = 3.0;
/// Clumps that carry the poured sand to where it lands.
const CLUMPS: usize = 90;
/// Lumps that hold together and tumble down the heap.
const CLODS: usize = 46;

// The parts of a stroke, as shares of its period.
const TOUCH: f32 = 0.13;
const STAB: f32 = 0.27;
const CUT: f32 = 0.43;
const LIFTED: f32 = 0.55;
const CARRIED: f32 = 0.65;
const TIPPED: f32 = 0.79;
const EMPTY: f32 = 0.89;
/// While the sand slides off the blade.
const POUR: std::ops::Range<f32> = 0.70..0.87;

struct Stroke {
    time: f32,
    at: Vec3,
    forward: Vec2,
    /// Where the load is poured out.
    dump: Vec2,
    side: f32,
    /// Where the blade goes into the ground.
    entry: Vec3,
    /// How far the blade has gone in, how much is cut, and so on: 0 to 1.
    sunk: f32,
    cut: f32,
    poured: f32,
    gathered: f32,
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
        self.mix(to, t * t * (3.0 - 2.0 * t))
    }

    fn mix(self, to: Self, t: f32) -> Self {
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
    /// The heap being built, so every load goes to the same place.
    dump: Option<Vec2>,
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
            dump: None,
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
                self.stroke = self.aim.map(|at| self.begin(tool, look, at, world.sand));
            }
            let rest = self.rest(index, look, sway);
            let mut pose = rest;
            if let Some(mut stroke) = self.stroke.take() {
                let before = stroke.time;
                stroke.time += dt / tool.period;
                if index == BRUSH {
                    pose = self.sweep(tool, &mut stroke, before, rest, world);
                } else {
                    pose = swing(tool, &stroke, look, rest, world.sand);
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

    fn begin(&mut self, tool: &Tool, look: Look, at: Vec3, sand: &Sand) -> Stroke {
        let forward = -Vec2::new(look.yaw.sin(), look.yaw.cos());
        let here = Vec2::new(at.x, at.z);
        // Keep adding to the same heap while it is handy; otherwise start one,
        // to the right, or more ahead where the screen is narrow
        let handy = |dump: &Vec2| {
            let to = *dump - here;
            let away = to.length() / tool.aside;
            (0.72..1.5).contains(&away) && to.dot(-forward.perp()) > -0.2 * tool.aside
        };
        let dump = self.dump.filter(handy).unwrap_or_else(|| {
            let turn = 0.5 + 1.05 * (look.aspect / 1.3).min(1.0);
            here + Vec2::from_angle(turn).rotate(forward) * tool.aside
        });
        self.dump = Some(dump);
        // Nobody hits the same spot twice
        let miss = self.rng.disc() * tool.radius * 0.35;
        let at = at + Vec3::new(miss.x, 0.0, miss.y);
        let forward = Vec2::from_angle(self.rng.range(-0.25, 0.25)).rotate(forward);
        let entry = Vec2::new(at.x, at.z) - forward * tool.radius * 0.45;
        Stroke {
            time: 0.0,
            at,
            entry: Vec3::new(entry.x, sand.height(entry), entry.y),
            sunk: 0.0,
            forward,
            dump: dump + self.rng.disc() * 0.13 * tool.reach,
            side: if self.rng.next() < 0.5 { -1.0 } else { 1.0 },
            cut: 0.0,
            poured: 0.0,
            gathered: 0.0,
            spilled: 0.0,
        }
    }

    fn dig(&mut self, tool: &Tool, stroke: &mut Stroke, before: f32, pose: Pose, world: &mut World) {
        let time = stroke.time;
        let passed = |t: f32| before < t && time >= t;
        let ground = Vec2::new(stroke.at.x, stroke.at.z);
        let size = tool.reach;

        if passed(TOUCH) {
            world.sounds.push((Sound::Stab, size));
            self.jolt(-0.42 * size, 0.12 * size);
            world.dust.puff(stroke.entry + Vec3::Y * 0.04, 0.26 * size, 0.6, Vec3::Y * 0.12);
        }

        // The sand gives way where the steel goes in: it is dragged down along
        // the blade, and the ground in front swells
        let sunk = sink((time - TOUCH) / (STAB - TOUCH));
        let part = sunk - stroke.sunk;
        if part > 0.0 {
            let entry = Vec2::new(stroke.entry.x, stroke.entry.z);
            // The line where the blade, tilted as it is, crosses the ground
            let face = pose.turn * Vec3::Y;
            let face = Vec2::new(face.x, face.z).normalize_or(stroke.forward);
            let across = face.perp();
            let slant = (pose.turn * Vec3::X).dot(Vec3::new(across.x, 0.0, across.y)).abs();
            // The pointed end goes in first
            let half = tool.heap.x * (0.3 + 0.7 * sunk.sqrt()) / slant.max(0.6);
            for side in [-0.75, 0.0, 0.75] {
                world.sand.push(Op {
                    kind: OpKind::Dent,
                    pos: entry + across * side * half,
                    dir: across,
                    radius: 0.03 + tool.radius * 0.12,
                    amount: tool.depth * 0.22 * part,
                });
            }
            world.sand.push(Op {
                kind: OpKind::Deposit,
                pos: entry + face * tool.radius * 0.55,
                dir: stroke.forward,
                radius: tool.radius * 0.6,
                amount: tool.depth * 0.22 * part,
            });
            for _ in 0..share(170.0 * size, stroke.sunk, sunk) {
                let out = self.rng.range(-1.0, 1.0);
                let start = entry + across * out * half + self.rng.disc() * 0.012;
                let start = Vec3::new(start.x, world.sand.height(start) + 0.006, start.y);
                let away = self.rng.range(-0.35, 0.6);
                let run = (face * away + across * out * 0.4) * size.sqrt();
                let up = self.rng.range(0.2, 1.1) * size.sqrt();
                world.grains.throw(start, Vec3::new(run.x, up, run.y), self.rng.range(0.002, 0.007), 0.0);
            }
            stroke.sunk = sunk;
        }
        if passed(STAB) {
            world.sounds.push((Sound::Scrape, size));
        }

        // The blade works its way forward, deepest in the middle of the cut
        let cut = ((stroke.time - STAB) / (CUT - STAB)).clamp(0.0, 1.0);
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
            stroke.cut = cut;
        }

        let blade = |x: f32, y: f32, z: f32| {
            pose.tip + pose.turn * Vec3::new(x * tool.heap.x, y * tool.heap.z, z * tool.heap.y)
        };

        // The sand ahead of the blade breaks up and runs onto it
        if cut > stroke.gathered {
            let across = stroke.forward.perp();
            for _ in 0..share(420.0 * size.sqrt(), stroke.gathered, cut) {
                let out = self.rng.disc();
                let from = ground
                    + stroke.forward * (tool.push * (cut - 0.2) + tool.radius * (0.35 + 0.5 * out.x.abs()))
                    + across * out.y * tool.radius * 0.85;
                let from = Vec3::new(from.x, world.sand.height(from) + 0.01, from.y);
                let onto = blade(self.rng.range(-0.7, 0.7), 0.7 * cut, self.rng.range(0.6, 1.6));
                let life = self.rng.range(0.13, 0.26) * size.sqrt();
                world.grains.add(Grain {
                    position: from,
                    velocity: (onto - from) / life + Vec3::Y * 4.9 * life,
                    size: self.rng.range(0.0025, 0.008) * size.sqrt(),
                    life,
                    ..Grain::default()
                });
            }
            stroke.gathered = cut;
        }

        // On the way it runs off the edges in little streams
        let total = bowl(tool.radius, tool.depth);
        if stroke.time > CUT && stroke.poured == 0.0 {
            let done = ((stroke.time - CUT) / (POUR.start - CUT)).min(1.0);
            let done = 1.0 - (1.0 - done).powi(2);
            let count = 300.0 * size;
            for _ in 0..share(count, stroke.spilled, done) {
                let side = if self.rng.next() < 0.5 { -1.0 } else { 1.0 };
                let drift = self.rng.disc() * 0.12;
                world.grains.throw(
                    blade(side * self.rng.range(0.8, 1.0), 0.05, self.rng.range(0.1, 1.8)),
                    Vec3::new(drift.x, -0.1, drift.y),
                    self.rng.range(0.002, 0.007),
                    total * 0.12 / count,
                );
            }
            stroke.spilled = done;
        }

        // Tipped over, the load slides off the lower edge and falls
        let poured = ((stroke.time - POUR.start) / (POUR.end - POUR.start)).clamp(0.0, 1.0);
        let poured = poured * poured * (3.0 - 2.0 * poured);
        if poured > stroke.poured {
            if stroke.poured == 0.0 {
                world.sounds.push((Sound::Toss, size));
                self.jolt(0.10 * size, -0.22 * size);
            }
            let edge = pose.turn * Vec3::X;
            let low = if edge.y < 0.0 { 1.0 } else { -1.0 };
            let off = edge * low * 0.5 * size.sqrt();
            let clumps = share(CLUMPS as f32, stroke.poured, poured);
            let clods = share(CLODS as f32 * size.sqrt(), stroke.poured, poured);
            for i in 0..clumps + clods + share(tool.grains as f32, stroke.poured, poured) {
                let start = blade(low * self.rng.range(0.55, 1.05), 0.08 + 0.5 * self.rng.next(), self.rng.range(0.15, 1.7));
                let stray = Vec3::new(self.rng.range(-1.0, 1.0), self.rng.range(-0.8, 0.5), self.rng.range(-1.0, 1.0));
                let velocity = off * self.rng.range(0.4, 1.2) + stray * 0.17 * size.sqrt();
                let (grain, volume, clod) = if i < clumps {
                    (self.rng.range(0.006, 0.014), total * 0.88 / CLUMPS as f32, false)
                } else if i < clumps + clods {
                    (self.rng.range(0.009, 0.026), 0.0, true)
                } else {
                    (self.rng.range(0.003, 0.010), 0.0, false)
                };
                world.grains.add(Grain {
                    position: start,
                    velocity,
                    size: grain * size.sqrt(),
                    life: if clod { self.rng.range(7.0, 16.0) } else { 2.0 },
                    volume,
                    clod,
                    ..Grain::default()
                });
            }
            let y = world.sand.height(stroke.dump);
            for _ in 0..share(3.0, stroke.poured, poured) {
                let out = self.rng.disc() * 0.35;
                let foot = Vec3::new(stroke.dump.x, y + 0.12 * size, stroke.dump.y);
                world.dust.puff(foot, 0.36 * size, 0.5, Vec3::new(out.x, 0.25, out.y));
            }
            stroke.poured = poured;
        }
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
            let drift = Vec3::new(away.x, 0.2, away.y) * tool.aside;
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

/// How many of `total` things are due between two moments, both 0 to 1.
fn share(total: f32, from: f32, to: f32) -> usize {
    (to * total) as usize - (from * total) as usize
}

/// How far the blade has gone in: fast at first, then the sand holds it.
fn sink(t: f32) -> f32 {
    1.0 - (1.0 - t.clamp(0.0, 1.0)).powf(1.7)
}

/// The sand in a bowl-shaped cut (see `apply_ops` in sim.wgsl), in cubic metres.
fn bowl(radius: f32, depth: f32) -> f32 {
    depth * PI * radius * radius * 1.18 / 3.0
}

/// How a digging tool moves through one stroke.
fn swing(tool: &Tool, stroke: &Stroke, look: Look, rest: Pose, sand: &Sand) -> Pose {
    let up = Vec3::Y;
    let forward = Vec3::new(stroke.forward.x, 0.0, stroke.forward.y);
    let right = forward.cross(up);
    let size = tool.reach;
    let at = stroke.at;
    let deep = tool.depth * 0.8;
    let ahead = Vec3::new(-look.yaw.sin(), 0.0, -look.yaw.cos());
    let hands = look.eye + ahead * -0.3 - up * 0.72 + ahead.cross(up) * 0.3;
    // Held at the right hip and going in along its own length, turned enough
    // that the player sees the blade and not just its edge
    let held = (up * 0.62 - forward * 0.68 + right * 0.4).normalize();
    let steep = |tip: Vec3| Pose::new(tip, held, forward * 0.5 + up * 0.6 - right * 0.7);

    // Level over the hole, then level over the heap, then rolled over beside it
    let lifted = at - forward * 0.05 + up * 0.30 * size;
    let top = Vec3::new(stroke.dump.x, sand.height(stroke.dump), stroke.dump.y);
    let away = (top - at).with_y(0.0).normalize_or(right);
    let grip = (hands - top).with_y(0.0).normalize_or(-forward);
    let out = grip.cross(up) * grip.cross(up).dot(away).signum();
    let over = top - grip * tool.heap.y - out * tool.heap.x * 1.9 + up * (0.36 * size);
    let handle = |tip: Vec3| (hands - tip).normalize();
    let tipped = over + out * 0.03 * size - up * 0.03 * size;

    let keys = [
        (0.0, rest),
        (TOUCH, steep(stroke.entry)),
        (STAB, steep(stroke.entry - held * tool.depth * 1.3)),
        (
            CUT,
            Pose::new(
                at + forward * tool.push * 0.75 - up * deep * 0.75,
                up * 0.42 - forward * 0.9 + right * 0.16,
                up,
            ),
        ),
        (LIFTED, Pose::new(lifted, handle(lifted) - up * 0.12, up)),
        (CARRIED, Pose::new(over + up * 0.06 * size, handle(over) - up * 0.12, up)),
        (TIPPED, Pose::new(tipped, handle(tipped), out - up * 0.35)),
        (EMPTY, Pose::new(tipped + up * 0.05 * size, handle(tipped), out - up * 0.6)),
        (1.0, rest),
    ];
    let next = keys.iter().position(|(t, _)| *t > stroke.time).unwrap_or(keys.len() - 1);
    let ((t0, from), (t1, to)) = (keys[next - 1], keys[next]);
    let t = (stroke.time - t0) / (t1 - t0);
    if t1 == TOUCH {
        from.mix(to, t * t)
    } else if t1 == STAB {
        from.mix(to, sink(t))
    } else {
        from.towards(to, t)
    }
}

/// The load lying on the blade, while there is one.
fn heap_on(tool: &Tool, stroke: &Stroke, pose: Pose) -> Option<Transform> {
    let full = ((stroke.time - STAB) / (CUT - STAB)).clamp(0.0, 1.0) * (1.0 - stroke.poured);
    if full <= 0.02 {
        return None;
    }
    let spread = full.sqrt();
    // Sliding towards the lower edge as the blade rolls over
    let slip = (pose.turn * Vec3::X).y * -0.35 * tool.heap.x;
    Some(Transform {
        translation: pose.tip + pose.turn * Vec3::new(slip, -0.012 * tool.reach, tool.heap.y * 1.05),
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
