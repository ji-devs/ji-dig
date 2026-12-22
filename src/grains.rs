//! Sand in the air.

use awsm_renderer::meshes::MeshKey;
use awsm_renderer::shadows::light_shadow::MeshShadowFlags;
use awsm_renderer::transforms::Transform;
use awsm_renderer::AwsmRenderer;
use glam::{Quat, Vec2, Vec3};

use crate::gpu::{OrJs, Result};
use crate::materials::Materials;
use crate::props;
use crate::sand::Sand;

const MAX: usize = 600;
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
}

pub struct Grains {
    mesh: MeshKey,
    grains: Vec<Grain>,
    next: usize,
    transforms: Vec<Transform>,
    flying: bool,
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
        })
    }

    pub fn throw(&mut self, position: Vec3, velocity: Vec3, size: f32) {
        self.grains[self.next] = Grain { position, velocity, size, life: 1.6 };
        self.next = (self.next + 1) % MAX;
    }

    pub fn update(&mut self, renderer: &mut AwsmRenderer, dt: f32, sand: &Sand) -> Result<()> {
        let mut flying = false;
        for (grain, transform) in self.grains.iter_mut().zip(&mut self.transforms) {
            if grain.life <= 0.0 {
                *transform = GONE;
                continue;
            }
            grain.life -= dt;
            grain.velocity.y -= 9.8 * dt;
            grain.position += grain.velocity * dt;
            let ground = sand.height(Vec2::new(grain.position.x, grain.position.z));
            if grain.velocity.y < 0.0 && grain.position.y < ground {
                grain.life = 0.0;
                *transform = GONE;
                continue;
            }
            flying = true;
            *transform = Transform {
                translation: grain.position,
                rotation: Quat::from_rotation_y(grain.life * 9.0 + grain.size * 900.0),
                scale: Vec3::splat(grain.size),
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
