//! Sand in the air.

use awsm_renderer::meshes::MeshKey;
use awsm_renderer::shadows::light_shadow::MeshShadowFlags;
use awsm_renderer::transforms::Transform;
use awsm_renderer::AwsmRenderer;
use glam::{Quat, Vec2, Vec3};

use crate::gpu::{OrJs, Result};
use crate::materials::Materials;
use crate::props;
use crate::sand::{Op, OpKind, Sand};

const MAX: usize = 2600;
const GONE: Transform = Transform {
    translation: Vec3::ZERO,
    rotation: Quat::IDENTITY,
    scale: Vec3::ZERO,
};

#[derive(Clone, Copy, Default)]
struct Grain {
    position: Vec3,
    velocity: Vec3,
    size: f32,
    life: f32,
    /// Cubic metres of sand it stands for, added to the ground where it lands.
    volume: f32,
}

pub struct Grains {
    mesh: MeshKey,
    grains: Vec<Grain>,
    next: usize,
    transforms: Vec<Transform>,
    flying: bool,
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
            landed: 0.0,
        })
    }

    pub fn take_landed(&mut self) -> f32 {
        std::mem::take(&mut self.landed)
    }

    pub fn throw(&mut self, position: Vec3, velocity: Vec3, size: f32, volume: f32) {
        self.grains[self.next] = Grain { position, velocity, size, life: 2.0, volume };
        self.next = (self.next + 1) % MAX;
    }

    pub fn update(&mut self, renderer: &mut AwsmRenderer, dt: f32, sand: &mut Sand) -> Result<()> {
        let mut flying = false;
        for (grain, transform) in self.grains.iter_mut().zip(&mut self.transforms) {
            if grain.life <= 0.0 {
                *transform = GONE;
                continue;
            }
            grain.life -= dt;
            grain.velocity.y -= 9.8 * dt;
            grain.position += grain.velocity * dt;
            let at = Vec2::new(grain.position.x, grain.position.z);
            if grain.velocity.y < 0.0 && grain.position.y < sand.height(at) {
                grain.life = 0.0;
                if grain.volume > 0.0 {
                    // Spread out by the way it was flying
                    let run = Vec2::new(grain.velocity.x, grain.velocity.z);
                    let radius = (grain.volume * 60.0).cbrt().clamp(0.05, 0.2);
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
