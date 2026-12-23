//! Sand in the air.

use awsm_renderer::meshes::MeshKey;
use awsm_renderer::shadows::light_shadow::MeshShadowFlags;
use awsm_renderer::transforms::Transform;
use awsm_renderer::AwsmRenderer;
use glam::{EulerRot, Quat, Vec2, Vec3};

use crate::gpu::{OrJs, Result};
use crate::materials::Materials;
use crate::props;
use crate::sand::{Op, OpKind, Sand};

const MAX: usize = 5200;
/// Seconds until a clod on the ground has crumbled.
const CRUMBLE: f32 = 1.5;
const GONE: Transform = Transform {
    translation: Vec3::ZERO,
    rotation: Quat::IDENTITY,
    scale: Vec3::ZERO,
};

#[derive(Clone, Copy, Default)]
pub struct Grain {
    pub position: Vec3,
    pub velocity: Vec3,
    pub size: f32,
    /// Seconds until it is gone.
    pub life: f32,
    /// Cubic metres of sand it stands for, added to the ground where it lands.
    pub volume: f32,
    /// A clod: tumbles down the slope it lands on, and stays for a while.
    pub clod: bool,
    pub state: State,
}

#[derive(Clone, Copy, Default, PartialEq)]
pub enum State {
    #[default]
    Flying,
    Rolling,
    Still,
}

pub struct Grains {
    mesh: MeshKey,
    grains: Vec<Grain>,
    next: usize,
    transforms: Vec<Transform>,
    flying: bool,
    frame: usize,
    /// Sand that has landed since it was last asked for.
    landed: f32,
}

impl Grains {
    pub fn new(renderer: &mut AwsmRenderer, materials: &Materials) -> Result<Self> {
        let transform = renderer.transforms.insert(Transform::IDENTITY, None);
        let mesh = renderer
            .add_raw_mesh(props::grain().mesh(), transform, materials.prop)
            .or_js("grains")?;
        let transforms = vec![GONE; MAX];
        renderer.enable_mesh_instancing_opaque(mesh, &transforms).or_js("grains")?;
        renderer.set_mesh_taa_particles(mesh, true).or_js("grains")?;
        renderer
            .set_mesh_shadow_flags(mesh, MeshShadowFlags { cast: false, receive: true })
            .or_js("grains")?;
        renderer.set_mesh_hidden(mesh, true).or_js("grains")?;
        Ok(Self {
            mesh,
            grains: vec![Grain::default(); MAX],
            next: 0,
            transforms,
            flying: false,
            frame: 0,
            landed: 0.0,
        })
    }

    pub fn take_landed(&mut self) -> f32 {
        std::mem::take(&mut self.landed)
    }

    pub fn throw(&mut self, position: Vec3, velocity: Vec3, size: f32, volume: f32) {
        self.add(Grain { position, velocity, size, life: 2.0, volume, ..Grain::default() });
    }

    pub fn add(&mut self, grain: Grain) {
        // Never drop sand that is still on its way to the ground
        for _ in 0..MAX {
            let old = &self.grains[self.next];
            if old.life <= 0.0 || old.volume == 0.0 {
                break;
            }
            self.next = (self.next + 1) % MAX;
        }
        self.grains[self.next] = grain;
        self.next = (self.next + 1) % MAX;
    }

    pub fn update(&mut self, renderer: &mut AwsmRenderer, dt: f32, sand: &mut Sand) -> Result<()> {
        let mut flying = false;
        self.frame += 1;
        for (i, (grain, transform)) in self.grains.iter_mut().zip(&mut self.transforms).enumerate() {
            if grain.life <= 0.0 {
                *transform = GONE;
                continue;
            }
            grain.life -= dt;
            if grain.state != State::Flying && grain.life > 0.0 {
                flying = true;
                // The ground under it may still move, but not fast
                if grain.state == State::Rolling || (self.frame + i) % 8 == 0 {
                    roll(grain, dt, sand);
                }
                *transform = Transform {
                    translation: grain.position,
                    rotation: Quat::from_euler(
                        EulerRot::YXZ,
                        i as f32,
                        grain.position.z / grain.size,
                        grain.position.x / grain.size,
                    ),
                    scale: Vec3::new(1.0, 0.85, 1.2) * grain.size * (grain.life / CRUMBLE).min(1.0),
                };
                continue;
            }
            grain.velocity.y -= 9.8 * dt;
            grain.position += grain.velocity * dt;
            let at = Vec2::new(grain.position.x, grain.position.z);
            if grain.velocity.y < 0.0 && grain.position.y < sand.height(at) {
                if grain.clod {
                    grain.state = State::Rolling;
                    grain.velocity *= 0.45;
                    flying = true;
                    continue;
                }
                grain.life = 0.0;
                if grain.volume > 0.0 {
                    // Spread out by the way it was flying
                    let run = Vec2::new(grain.velocity.x, grain.velocity.z);
                    let radius = (grain.volume * 4.5).cbrt().clamp(0.035, 0.12);
                    sand.push(Op {
                        kind: OpKind::Deposit,
                        pos: at,
                        dir: run.normalize_or(Vec2::X),
                        radius,
                        amount: grain.volume * 3.0 / (std::f32::consts::PI * radius * radius * 1.18),
                    });
                    self.landed += grain.volume;
                }
                *transform = GONE;
                continue;
            }
            flying = true;
            *transform = Transform {
                translation: grain.position,
                // Drawn out along its path, the way a camera would see it
                rotation: Quat::from_rotation_arc(Vec3::Z, grain.velocity.normalize_or(Vec3::Z)),
                scale: Vec3::new(1.0, 1.0, 1.0 + 0.8 * grain.velocity.length()) * grain.size,
            };
        }
        if flying != self.flying {
            renderer.set_mesh_hidden(self.mesh, !flying).or_js("grains")?;
        }
        if flying {
            renderer.set_mesh_instances(self.mesh, &self.transforms).or_js("grains")?;
        }
        self.flying = flying;
        Ok(())
    }
}

/// Moves a clod along the ground: downhill, slowed by the sand.
fn roll(grain: &mut Grain, dt: f32, sand: &Sand) {
    const REACH: f32 = 0.035;
    let at = Vec2::new(grain.position.x, grain.position.z);
    let here = sand.height(at);
    if grain.state == State::Rolling {
        let slope = Vec2::new(sand.height(at + Vec2::X * REACH), sand.height(at + Vec2::Y * REACH));
        let slope = (slope - here) / REACH;
        let run = Vec2::new(grain.velocity.x, grain.velocity.z) - slope * 7.5 * dt;
        let speed = run.length();
        let run = run * ((speed - 4.1 * dt).max(0.0) / speed.max(0.0001)).min(1.0);
        grain.velocity = Vec3::new(run.x, 0.0, run.y);
        grain.position += grain.velocity * dt;
        if run.length() < 0.01 {
            grain.state = State::Still;
        }
    }
    let at = Vec2::new(grain.position.x, grain.position.z);
    grain.position.y = sand.height(at) + grain.size * 0.18;
}
