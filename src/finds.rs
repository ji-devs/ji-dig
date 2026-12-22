//! Buried finds, hinted at by broken pottery lying on the sand above them.

use std::collections::{HashMap, HashSet};
use std::f32::consts::TAU;

use awsm_renderer::meshes::MeshKey;
use awsm_renderer::transforms::Transform;
use awsm_renderer::AwsmRenderer;
use glam::{EulerRot, IVec2, Quat, Vec2, Vec3};

use crate::artifacts::ARTIFACTS;
use crate::dunes::{dune_height, hash};
use crate::gpu::{OrJs, Result};
use crate::materials::Materials;
use crate::props;
use crate::protocol::ToPage;
use crate::rng::Rng;
use crate::sand::Sand;

/// At most one site per square of this many metres.
const SITE_GRID: f32 = 18.0;
const CHANCE: f32 = 0.6;
/// Squares around the player that show their clues.
const RANGE: i32 = 2;
const SHERDS: usize = 16;
const SHAPES: usize = 3;
const MAX_PER_SHAPE: usize = ((RANGE * 2 + 1) * (RANGE * 2 + 1)) as usize * SHERDS / SHAPES + 25;

#[derive(Clone, Copy)]
struct Site {
    square: IVec2,
    at: Vec2,
    depth: f32,
}

fn site_in(square: IVec2) -> Option<Site> {
    // One sure find a few steps in front of the starting point
    if square == IVec2::new(0, -1) {
        return Some(Site { square, at: Vec2::new(1.0, -4.5), depth: 0.4 });
    }
    let random = |k| hash(square.x, square.y, k);
    (random(11) < CHANCE).then(|| Site {
        square,
        at: (square.as_vec2() + 0.15 + 0.7 * Vec2::new(random(12), random(13))) * SITE_GRID,
        depth: 0.35 + 0.45 * random(14),
    })
}

pub struct Finds {
    sherds: [MeshKey; SHAPES],
    nearby: Vec<Site>,
    square: Option<IVec2>,
    emptied: HashSet<IVec2>,
    /// How far each sherd has sunk or risen with the sand under it.
    settled: HashMap<IVec2, [f32; SHERDS]>,
    order: Vec<usize>,
    digs: usize,
    seen: u32,
}

impl Finds {
    pub fn new(renderer: &mut AwsmRenderer, materials: &Materials, rng: &mut Rng) -> Result<Self> {
        let mut make = |shape| {
            let transform = renderer.transforms.insert(Transform::IDENTITY, None);
            let mesh = renderer
                .add_raw_mesh(props::sherd(shape).mesh(), transform, materials.prop)
                .or_js("sherds")?;
            renderer
                .enable_mesh_instancing_opaque(mesh, &[Transform::IDENTITY; MAX_PER_SHAPE])
                .or_js("sherds")?;
            Ok::<_, wasm_bindgen::JsValue>(mesh)
        };
        let mut order: Vec<usize> = (0..ARTIFACTS.len()).collect();
        rng.shuffle(&mut order);
        Ok(Self {
            sherds: [make(0)?, make(1)?, make(2)?],
            nearby: Vec::new(),
            square: None,
            emptied: HashSet::new(),
            settled: HashMap::new(),
            order,
            digs: 0,
            seen: 0,
        })
    }

    /// Returns a message for every artifact that came to light.
    pub fn update(
        &mut self,
        renderer: &mut AwsmRenderer,
        player: Vec2,
        sand: &Sand,
    ) -> Result<Vec<ToPage>> {
        let square = (player / SITE_GRID).floor().as_ivec2();
        let entered = self.square != Some(square);
        if entered {
            self.square = Some(square);
            self.nearby = (-RANGE..=RANGE)
                .flat_map(|z| (-RANGE..=RANGE).map(move |x| square + IVec2::new(x, z)))
                .filter_map(site_in)
                .collect();
        }
        if !entered && self.seen == sand.version() {
            return Ok(Vec::new());
        }
        self.seen = sand.version();

        let mut found = Vec::new();
        for site in &self.nearby {
            if !self.emptied.contains(&site.square) && is_uncovered(site, sand) {
                self.emptied.insert(site.square);
                let artifact = self.order[self.digs % self.order.len()];
                let is_new = self.digs < self.order.len();
                self.digs += 1;
                found.push(ToPage::Found {
                    artifact,
                    is_new,
                    total: self.digs.min(self.order.len()),
                });
            }
        }
        self.place_sherds(renderer, sand)?;
        Ok(found)
    }

    fn place_sherds(&mut self, renderer: &mut AwsmRenderer, sand: &Sand) -> Result<()> {
        let mut shapes: [Vec<Transform>; SHAPES] = Default::default();
        for site in &self.nearby {
            let settled = self.settled.entry(site.square).or_insert([0.0; SHERDS]);
            let seed = (site.at * 100.0).as_ivec2();
            for (i, settled) in settled.iter_mut().enumerate() {
                let r = |k: i32| hash(seed.x + i as i32 * 31, seed.y + k * 17, 21);
                let p = site.at + Vec2::from_angle(r(0) * TAU) * (0.15 + 1.1 * r(1));
                if let Some(change) = sand.change(p) {
                    *settled = change;
                }
                let size = 0.6 + 0.8 * r(5);
                shapes[i % SHAPES].push(Transform {
                    translation: Vec3::new(p.x, dune_height(p) + *settled + 0.006, p.y),
                    rotation: Quat::from_euler(
                        EulerRot::YXZ,
                        r(3) * TAU,
                        (r(2) - 0.5) * 0.8,
                        (r(4) - 0.5) * 0.8,
                    ),
                    scale: Vec3::splat(size),
                });
            }
        }
        for (mesh, mut transforms) in self.sherds.into_iter().zip(shapes) {
            transforms.resize(
                MAX_PER_SHAPE,
                Transform { scale: Vec3::ZERO, ..Transform::IDENTITY },
            );
            renderer.set_mesh_instances(mesh, &transforms).or_js("sherds")?;
        }
        Ok(())
    }
}

/// Finds have some size: reaching any part of one is enough.
fn is_uncovered(site: &Site, sand: &Sand) -> bool {
    (0..9).any(|i| {
        let r = if i == 0 { 0.0 } else { 0.28 };
        let p = site.at + Vec2::from_angle(i as f32 / 8.0 * TAU) * r;
        sand.change(p).is_some_and(|change| change <= -site.depth)
    })
}
