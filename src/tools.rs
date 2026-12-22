//! The held tool: aiming, digging strokes, tossed sand, and the tool in hand.

use std::f32::consts::{FRAC_PI_2, PI, TAU};

use awsm_renderer::meshes::MeshKey;
use awsm_renderer::shadows::light_shadow::MeshShadowFlags;
use awsm_renderer::transforms::{Transform, TransformKey};
use awsm_renderer::AwsmRenderer;
use glam::{EulerRot, Quat, Vec2, Vec3};

use crate::gpu::{OrJs, Result};
use crate::grains::Grains;
use crate::materials::Materials;
use crate::props::{self, Model};
use crate::protocol::Controls;
use crate::rng::Rng;
use crate::sand::{Op, OpKind, Sand};
use crate::terrain::Marker;

struct Tool {
    radius: f32,
    depth: f32,
    /// Seconds per stroke.
    period: f32,
    /// How far away the sand lands. The brush only sweeps it a little ahead.
    toss: f32,
    /// How tight the heap is.
    spread: f32,
    grains: usize,
    model: fn() -> Model,
}

const TOOLS: [Tool; 3] = [
    Tool { radius: 0.34, depth: 0.19, period: 0.8, toss: 1.35, spread: 0.2, grains: 150, model: props::shovel },
    Tool { radius: 0.19, depth: 0.085, period: 0.42, toss: 0.72, spread: 0.12, grains: 60, model: props::trowel },
    Tool { radius: 0.24, depth: 0.018, period: 0.24, toss: 0.36, spread: 0.14, grains: 14, model: props::brush },
];
const BRUSH: usize = 2;

const REACH: f32 = 3.2;
/// Part of each stroke during which the sand is actually moving.
const BITE: std::ops::Range<f32> = 0.26..0.55;
/// Seconds tossed sand is in the air.
const FLIGHT: f32 = 0.42;
const LANDINGS: usize = 9;

struct Bite {
    at: Vec2,
    ground: f32,
    target: Vec2,
    dir: Vec2,
    done: f32,
}

struct Landing {
    delay: f32,
    op: Op,
}

pub struct Toolbelt {
    selected: Option<usize>,
    hands: Vec<(MeshKey, TransformKey)>,
    stroke: Option<f32>,
    bite: Option<Bite>,
    raise: f32,
    aim: Option<Vec3>,
    landings: Vec<Landing>,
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

impl Toolbelt {
    pub fn new(renderer: &mut AwsmRenderer, materials: &Materials, rng: Rng) -> Result<Self> {
        let hands = TOOLS
            .iter()
            .map(|tool| {
                let transform = renderer.transforms.insert(Transform::IDENTITY, None);
                let mesh = renderer
                    .add_raw_mesh((tool.model)().mesh(), transform, materials.prop)
                    .or_js("tool mesh")?;
                renderer.set_mesh_hidden(mesh, true).or_js("tool mesh")?;
                renderer
                    .set_mesh_shadow_flags(mesh, MeshShadowFlags { cast: true, receive: false })
                    .or_js("tool shadow")?;
                Ok((mesh, transform))
            })
            .collect::<Result<_>>()?;
        Ok(Self {
            selected: None,
            hands,
            stroke: None,
            bite: None,
            raise: 0.0,
            aim: None,
            landings: Vec::new(),
            rng,
        })
    }

    pub fn marker(&self) -> Marker {
        match (self.selected, self.aim) {
            (Some(tool), Some(aim)) => Marker {
                pos: Vec2::new(aim.x, aim.z),
                radius: TOOLS[tool].radius * 0.75,
                strength: 0.45,
            },
            _ => Marker::default(),
        }
    }

    pub fn update(
        &mut self,
        renderer: &mut AwsmRenderer,
        dt: f32,
        controls: &Controls,
        look: Look,
        sway: (f32, f32),
        sand: &mut Sand,
        grains: &mut Grains,
    ) -> Result<()> {
        let wanted = controls.tool.filter(|&tool| tool < TOOLS.len());
        if wanted != self.selected {
            for (tool, showing) in [(self.selected, false), (wanted, true)] {
                if let Some(tool) = tool {
                    renderer.set_mesh_hidden(self.hands[tool].0, !showing).or_js("tool")?;
                }
            }
            self.selected = wanted;
            self.stroke = None;
            self.bite = None;
            self.raise = 0.0;
        }

        self.aim = None;
        if let Some(index) = self.selected {
            let tool = &TOOLS[index];
            self.aim = find_aim(look, sand);
            if self.stroke.is_none() && controls.dig && self.aim.is_some() {
                self.stroke = Some(0.0);
                self.bite = None;
            }
            if let Some(stroke) = self.stroke {
                let stroke = stroke + dt / tool.period;
                self.dig(tool, index, stroke, look, sand, grains);
                self.stroke = (stroke < 1.0).then_some(stroke);
            }
            self.pose(renderer, index, dt, look, sway)?;
        }

        for landing in &mut self.landings {
            landing.delay -= dt;
        }
        self.landings.retain(|landing| {
            if landing.delay <= 0.0 {
                sand.push(landing.op);
            }
            landing.delay > 0.0
        });
        Ok(())
    }

    fn dig(
        &mut self,
        tool: &Tool,
        index: usize,
        stroke: f32,
        look: Look,
        sand: &mut Sand,
        grains: &mut Grains,
    ) {
        if stroke < BITE.start {
            return;
        }
        if self.bite.is_none() {
            let Some(aim) = self.aim else { return };
            let at = Vec2::new(aim.x, aim.z);
            let forward = -Vec2::new(look.yaw.sin(), look.yaw.cos());
            // Tossed to the right and a little ahead; the brush sweeps side to side
            let turn = if index == BRUSH {
                self.rng.range(-1.2, 1.2)
            } else {
                self.rng.range(0.95, 1.6)
            };
            let target = at + Vec2::from_angle(turn).rotate(forward) * tool.toss * self.rng.range(0.9, 1.15);
            self.bite = Some(Bite { at, ground: aim.y, target, dir: forward, done: 0.0 });
        }
        let Some(bite) = &mut self.bite else { return };
        let done = ((stroke - BITE.start) / (BITE.end - BITE.start)).min(1.0);
        let part = done - bite.done;
        if part <= 0.0 {
            return;
        }
        // Spread over the stroke, so the sand moves instead of popping
        sand.push(Op {
            kind: OpKind::Scoop,
            pos: bite.at,
            dir: bite.dir,
            radius: tool.radius,
            amount: tool.depth * part,
        });

        let volume = tool.depth * tool.radius * tool.radius * 1.18;
        let lands = (done * LANDINGS as f32) as usize - (bite.done * LANDINGS as f32) as usize;
        for _ in 0..lands {
            let radius = tool.spread * self.rng.range(0.8, 1.2);
            self.landings.push(Landing {
                delay: FLIGHT * self.rng.range(0.85, 1.25),
                op: Op {
                    kind: OpKind::Deposit,
                    pos: bite.target + self.rng.disc() * tool.spread * 1.3,
                    dir: Vec2::X,
                    radius,
                    amount: volume / (LANDINGS as f32 * radius * radius * 1.18),
                },
            });
        }

        let throws = (done * tool.grains as f32) as usize - (bite.done * tool.grains as f32) as usize;
        for _ in 0..throws {
            let from = bite.at + self.rng.disc() * tool.radius * 0.7;
            let to = bite.target + self.rng.disc() * tool.spread * 2.2;
            let time = FLIGHT * self.rng.range(0.7, 1.35);
            let run = (to - from) / time;
            let start = Vec3::new(from.x, bite.ground + self.rng.range(0.0, 0.08), from.y);
            let up = 0.5 * 9.8 * time * self.rng.range(0.9, 1.1);
            grains.throw(start, Vec3::new(run.x, up, run.y), self.rng.range(0.004, 0.015));
        }
        bite.done = done;
    }

    fn pose(
        &mut self,
        renderer: &mut AwsmRenderer,
        index: usize,
        dt: f32,
        look: Look,
        (phase, amount): (f32, f32),
    ) -> Result<()> {
        self.raise = (self.raise + dt * 4.0).min(1.0);
        let t = self.stroke.unwrap_or(0.0);
        // Down into the sand by 0.4, then lift away
        let push = match self.stroke {
            None => 0.0,
            Some(t) if t < 0.4 => (t / 0.4 * FRAC_PI_2).sin(),
            Some(t) => ((t - 0.4) / 0.6 * FRAC_PI_2).cos(),
        };
        let lift = if t > 0.4 { ((t - 0.4) / 0.6 * PI).sin() } else { 0.0 };
        let lowered = (1.0 - self.raise).powi(2) * 0.5;
        let sway = Vec3::new(phase.sin() * 0.012, phase.cos().abs() * 0.014, 0.0) * amount;

        // Keep the tool in view on narrow, upright screens
        let side = (look.aspect / 1.2).min(1.0);
        let (position, angles) = match index {
            0 => (
                Vec3::new((0.3 - 0.08 * push + 0.08 * lift) * side, -0.27 - 0.03 * push + 0.07 * lift, -0.66 - 0.3 * push),
                Vec3::new(-0.15 - 0.2 * push + 0.35 * lift, 0.28 - 0.35 * lift, 0.75 - 0.35 * push - 0.5 * lift),
            ),
            1 => (
                Vec3::new((0.2 - 0.07 * push) * side, -0.17 - 0.06 * push + 0.03 * lift, -0.42 - 0.13 * push),
                Vec3::new(-0.3 * push + 0.3 * lift, 0.35, 0.7 - 0.5 * push - 0.6 * lift),
            ),
            _ => {
                let sweep = if self.stroke.is_some() { (t * TAU).sin() } else { 0.0 };
                let press = if self.stroke.is_some() { 0.03 } else { 0.0 };
                (
                    Vec3::new((0.17 + 0.05 * sweep) * side, -0.17 - press, -0.52),
                    Vec3::new(0.2 - press * 14.0, 0.25 - 0.35 * sweep, 0.4),
                )
            }
        };
        let position = position + sway - Vec3::Y * lowered;
        let turn = Quat::from_euler(EulerRot::XYZ, angles.x, angles.y, angles.z);
        renderer
            .transforms
            .set_local(
                self.hands[index].1,
                Transform {
                    translation: look.eye + look.rotation * position,
                    rotation: look.rotation * turn,
                    scale: Vec3::ONE,
                },
            )
            .or_js("tool")
    }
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
