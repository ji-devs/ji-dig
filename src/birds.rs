//! Storks circling in the warm air: they pass over the land every spring and
//! autumn.

use std::f32::consts::TAU;

use awsm_renderer::meshes::MeshKey;
use awsm_renderer::shadows::light_shadow::MeshShadowFlags;
use awsm_renderer::transforms::Transform;
use awsm_renderer::AwsmRenderer;
use glam::{EulerRot, Quat, Vec2, Vec3};

use crate::gpu::{OrJs, Result};
use crate::materials::Materials;
use crate::props;
use crate::rng::Rng;

const BIRDS: usize = 15;

struct Bird {
    radius: f32,
    height: f32,
    phase: f32,
    speed: f32,
    beat: f32,
}

pub struct Birds {
    mesh: MeshKey,
    birds: Vec<Bird>,
    time: f32,
}

impl Birds {
    pub fn new(renderer: &mut AwsmRenderer, materials: &Materials, rng: &mut Rng) -> Result<Self> {
        let transform = renderer.transforms.insert(Transform::IDENTITY, None);
        let mesh = renderer
            .add_raw_mesh(props::wing().mesh(), transform, materials.prop)
            .or_js("birds")?;
        renderer
            .enable_mesh_instancing_opaque(mesh, &[Transform::IDENTITY; BIRDS * 2])
            .or_js("birds")?;
        renderer
            .set_mesh_shadow_flags(mesh, MeshShadowFlags { cast: false, receive: false })
            .or_js("birds")?;
        let birds = (0..BIRDS)
            .map(|_| Bird {
                radius: rng.range(9.0, 30.0),
                height: rng.range(-9.0, 14.0),
                phase: rng.next() * TAU,
                speed: rng.range(7.0, 9.5),
                beat: rng.next() * TAU,
            })
            .collect();
        Ok(Self { mesh, birds, time: rng.next() * 100.0 })
    }

    pub fn update(&mut self, renderer: &mut AwsmRenderer, dt: f32, player: Vec2) -> Result<()> {
        self.time += dt;
        let t = self.time;
        // The rising air they circle in wanders too, always ahead of the start
        let middle = Vec3::new(
            player.x + 14.0 + 34.0 * (t * 0.021).sin(),
            33.0 + 5.0 * (t * 0.05).sin(),
            player.y - 62.0 + 18.0 * (t * 0.017).cos(),
        );
        let mut wings = Vec::with_capacity(BIRDS * 2);
        for bird in &self.birds {
            let angle = bird.phase + t * bird.speed / bird.radius;
            let place = Vec3::new(angle.cos(), 0.0, angle.sin()) * bird.radius
                + Vec3::Y * (bird.height + 1.5 * (t * 0.3 + bird.beat).sin());
            // Mostly gliding, with a few beats now and then
            let effort = ((t * 0.37 + bird.beat).sin() * 3.0 - 1.9).clamp(0.0, 1.0);
            let flap = 0.10 + effort * 0.55 * (t * 8.5 + bird.beat).sin();
            // Facing along the circle, leaning into the turn
            let heading = Quat::from_euler(EulerRot::YXZ, -angle + TAU * 0.5, 0.0, -0.32);
            for side in [1.0, -1.0] {
                wings.push(Transform {
                    translation: middle + place,
                    rotation: heading * Quat::from_rotation_z(flap * side),
                    scale: Vec3::new(1.25 * side, 1.25, 1.25),
                });
            }
        }
        renderer.set_mesh_instances(self.mesh, &wings).or_js("birds")
    }
}
