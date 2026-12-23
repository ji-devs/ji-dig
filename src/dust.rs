//! Fine dust hanging in the air: a few soft, slowly growing billboards.

use awsm_renderer::meshes::MeshKey;
use awsm_renderer::shadows::light_shadow::MeshShadowFlags;
use awsm_renderer::materials::{Material, MaterialKey};
use awsm_renderer::transforms::{Transform, TransformKey};
use awsm_renderer::AwsmRenderer;
use awsm_renderer_materials::dynamic_layout::UniformValue;
use glam::{Quat, Vec3};

use crate::gpu::{OrJs, Result};
use crate::materials::Materials;
use crate::props;

const MAX: usize = 18;
const LIFE: f32 = 1.7;

struct Puff {
    mesh: MeshKey,
    transform: TransformKey,
    material: MaterialKey,
    position: Vec3,
    velocity: Vec3,
    size: f32,
    strength: f32,
    age: f32,
}

pub struct Dust {
    puffs: Vec<Puff>,
    next: usize,
}

impl Dust {
    pub fn new(renderer: &mut AwsmRenderer, materials: &Materials) -> Result<Self> {
        let puffs = (0..MAX)
            .map(|i| {
                let transform = renderer.transforms.insert(Transform::IDENTITY, None);
                let material = materials.dust(renderer, i as f32);
                let mesh = renderer
                    .add_raw_mesh(props::billboard().mesh(), transform, material)
                    .or_js("dust")?;
                renderer.set_mesh_hidden(mesh, true).or_js("dust")?;
                renderer
                    .set_mesh_shadow_flags(mesh, MeshShadowFlags { cast: false, receive: false })
                    .or_js("dust")?;
                Ok(Puff {
                    mesh,
                    transform,
                    material,
                    position: Vec3::ZERO,
                    velocity: Vec3::ZERO,
                    size: 0.0,
                    strength: 0.0,
                    age: LIFE,
                })
            })
            .collect::<Result<_>>()?;
        Ok(Self { puffs, next: 0 })
    }

    pub fn puff(&mut self, position: Vec3, size: f32, strength: f32, velocity: Vec3) {
        let puff = &mut self.puffs[self.next];
        (puff.position, puff.velocity, puff.size, puff.strength) = (position, velocity, size, strength);
        puff.age = 0.0;
        self.next = (self.next + 1) % MAX;
    }

    pub fn update(&mut self, renderer: &mut AwsmRenderer, dt: f32, facing: Quat) -> Result<()> {
        // The breeze that also drives the ripples
        let wind = Vec3::new(0.42, 0.03, 0.23);
        for puff in self.puffs.iter_mut().filter(|puff| puff.age < LIFE) {
            let fresh = puff.age == 0.0;
            puff.age += dt.max(0.001);
            let t = (puff.age / LIFE).min(1.0);
            puff.velocity += (wind - puff.velocity) * (1.0 - (-dt * 3.0).exp());
            puff.position += puff.velocity * dt;
            let fade = puff.strength * (t / 0.08).min(1.0) * (1.0 - t).powi(2);
            renderer.update_material(puff.material, |material| {
                if let Material::Custom(material) = material {
                    material.values[0] = UniformValue::F32(fade);
                }
            });
            renderer
                .transforms
                .set_local(
                    puff.transform,
                    Transform {
                        translation: puff.position,
                        rotation: facing,
                        scale: Vec3::splat(puff.size * (0.7 + 2.0 * t.sqrt())),
                    },
                )
                .or_js("dust")?;
            if fresh || t >= 1.0 {
                renderer.set_mesh_hidden(puff.mesh, t >= 1.0).or_js("dust")?;
            }
        }
        Ok(())
    }
}
