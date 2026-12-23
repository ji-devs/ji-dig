//! Small built-in-code models: the tools, pottery sherds and flying grains.

use std::f32::consts::TAU;

use awsm_renderer::raw_mesh::RawMeshData;
use glam::{Vec2, Vec3};

/// RGB plus how metallic it is.
type Paint = [f32; 4];

const WOOD: Paint = [0.17, 0.095, 0.05, 0.0];
const STEEL: Paint = [0.30, 0.32, 0.34, 1.0];
/// Loose sand: shaded with grains (see prop_material.wgsl).
const SAND: Paint = [0.72, 0.52, 0.32, 2.0];
const BRISTLE: Paint = [0.55, 0.40, 0.20, 0.0];

#[derive(Default)]
pub struct Model {
    positions: Vec<[f32; 3]>,
    normals: Vec<[f32; 3]>,
    colors: Vec<[f32; 4]>,
    uvs: Vec<[f32; 2]>,
    indices: Vec<u32>,
}

impl Model {
    fn quad(&mut self, corners: [Vec3; 4], normals: [Vec3; 4], paint: Paint) {
        let first = self.positions.len() as u32;
        self.positions.extend(corners.map(|c| c.to_array()));
        self.normals.extend(normals.map(|n| n.normalize_or(Vec3::Y).to_array()));
        self.colors.extend([paint; 4]);
        self.uvs.extend([[0.0; 2]; 4]);
        self.indices.extend([0, 1, 2, 0, 2, 3].map(|i| first + i));
    }

    fn flat(&mut self, corners: [Vec3; 4], paint: Paint) {
        let normal = (corners[1] - corners[0]).cross(corners[2] - corners[0]);
        self.quad(corners, [normal; 4], paint);
    }

    /// A round bar along Z, thinner or thicker along the way.
    fn rod(&mut self, profile: &[(f32, f32)], paint: Paint) {
        const SIDES: usize = 14;
        let ring = |i: usize| Vec2::from_angle(i as f32 / SIDES as f32 * TAU);
        for pair in profile.windows(2) {
            let [(z0, r0), (z1, r1)] = [pair[0], pair[1]];
            for i in 0..SIDES {
                let (a, b) = (ring(i), ring(i + 1));
                let corners = [
                    (a * r0).extend(z0),
                    (b * r0).extend(z0),
                    (b * r1).extend(z1),
                    (a * r1).extend(z1),
                ];
                let normals = [a, b, b, a].map(|d| d.extend(0.0));
                self.quad(corners, normals, paint);
            }
        }
        for (z, r) in [profile[0], profile[profile.len() - 1]] {
            for i in 0..SIDES {
                let center = Vec3::new(0.0, 0.0, z);
                let normal = Vec3::Z * if z == profile[0].0 { 1.0 } else { -1.0 };
                let corners = [center, (ring(i) * r).extend(z), (ring(i + 1) * r).extend(z), center];
                self.quad(corners, [normal; 4], paint);
            }
        }
    }

    /// A dished, pointed steel blade running along -Z from `z`.
    fn blade(&mut self, width: f32, length: f32, z: f32, tip: f32, dish: f32) {
        const ALONG: usize = 14;
        const ACROSS: usize = 10;
        let point = |i: usize, j: usize| {
            let v = i as f32 / ALONG as f32;
            let u = j as f32 / ACROSS as f32 * 2.0 - 1.0;
            let taper = ((v - (1.0 - tip)) / tip).max(0.0);
            let half = width * 0.5 * (1.0 - taper.powf(2.2)).max(0.0).sqrt().max(0.03);
            let y = dish * (u * u - 0.35) * (1.0 - 0.6 * v) - dish * 0.8 * v * v;
            Vec3::new(u * half, y, z - v * length)
        };
        let normal = |i: usize, j: usize| {
            let along = point((i + 1).min(ALONG), j) - point(i.saturating_sub(1), j);
            let across = point(i, (j + 1).min(ACROSS)) - point(i, j.saturating_sub(1));
            across.cross(-along).normalize_or(Vec3::Y)
        };
        for i in 0..ALONG {
            for j in 0..ACROSS {
                let at = [(i, j), (i, j + 1), (i + 1, j + 1), (i + 1, j)];
                self.quad(at.map(|(i, j)| point(i, j)), at.map(|(i, j)| normal(i, j)), STEEL);
            }
        }
    }

    fn block(&mut self, center: Vec3, size: Vec3, paint: Paint) {
        for axis in 0..3 {
            for sign in [-1.0, 1.0] {
                let n = Vec3::AXES[axis] * sign;
                let u = Vec3::AXES[(axis + 1) % 3];
                let v = n.cross(u);
                let at = |a: f32, b: f32| center + (n + u * a + v * b) * size * 0.5;
                self.flat([at(-1.0, -1.0), at(1.0, -1.0), at(1.0, 1.0), at(-1.0, 1.0)], paint);
            }
        }
    }

    pub fn mesh(self) -> RawMeshData {
        RawMeshData {
            tangents: Some(vec![[1.0, 0.0, 0.0, 1.0]; self.positions.len()]),
            uv_sets: vec![self.uvs],
            normals: Some(self.normals),
            colors: (!self.colors.is_empty()).then_some(self.colors),
            positions: self.positions,
            indices: self.indices,
            skin: None,
            morph: None,
        }
    }
}

// The tools lie along Z, business end towards -Z.

pub fn shovel() -> Model {
    let mut m = Model::default();
    m.rod(&[(0.72, 0.018), (-0.36, 0.016)], WOOD);
    m.rod(&[(-0.32, 0.021), (-0.44, 0.019), (-0.52, 0.009)], STEEL);
    m.blade(0.2, 0.29, -0.45, 0.5, 0.028);
    m
}

pub fn trowel() -> Model {
    let mut m = Model::default();
    m.rod(&[(0.12, 0.012), (0.09, 0.018), (0.03, 0.014), (-0.015, 0.016)], WOOD);
    m.rod(&[(-0.01, 0.007), (-0.09, 0.006)], STEEL);
    m.blade(0.085, 0.17, -0.08, 0.95, 0.006);
    m
}

pub fn brush() -> Model {
    let mut m = Model::default();
    m.rod(&[(0.2, 0.008), (0.1, 0.013), (-0.02, 0.011), (-0.07, 0.014)], WOOD);
    m.block(Vec3::new(0.0, 0.0, -0.085), Vec3::new(0.085, 0.026, 0.035), STEEL);
    for i in 0..9 {
        let x = (i as f32 - 4.0) * 0.0098;
        let tint = 0.85 + 0.3 * ((i * 7 % 5) as f32 / 4.0);
        let paint = [BRISTLE[0] * tint, BRISTLE[1] * tint, BRISTLE[2] * tint, 0.0];
        let reach = 0.078 + 0.006 * ((i * 3 % 4) as f32 / 3.0);
        m.block(
            Vec3::new(x, 0.0, -0.1 - reach * 0.5),
            Vec3::new(0.0088, 0.02, reach),
            paint,
        );
    }
    m
}

/// A flat, slightly curved chip of fired clay.
pub fn sherd(variant: usize) -> Model {
    let outline: [&[(f32, f32)]; 3] = [
        &[(-0.05, -0.03), (0.02, -0.045), (0.055, -0.005), (0.03, 0.04), (-0.035, 0.035)],
        &[(-0.04, -0.04), (0.045, -0.03), (0.035, 0.03), (-0.02, 0.05)],
        &[(-0.06, -0.01), (-0.01, -0.04), (0.05, -0.02), (0.06, 0.02), (0.0, 0.035)],
    ];
    let clay: [Paint; 3] =
        [[0.42, 0.17, 0.08, 0.0], [0.34, 0.15, 0.08, 0.0], [0.47, 0.24, 0.12, 0.0]];
    let paint = clay[variant];
    let edge = [paint[0] * 0.75, paint[1] * 0.75, paint[2] * 0.75, 0.0];
    let mut m = Model::default();
    let lift = |(x, z): (f32, f32), y: f32| Vec3::new(x, y - 1.8 * x * x, z);
    let points = outline[variant];
    for i in 0..points.len() {
        let (a, b) = (points[i], points[(i + 1) % points.len()]);
        for y in [0.006, -0.006] {
            m.flat([lift((0.0, 0.0), y), lift(b, y), lift(a, y), lift((0.0, 0.0), y)], paint);
        }
        m.flat([lift(a, 0.006), lift(b, 0.006), lift(b, -0.006), lift(a, -0.006)], edge);
    }
    m
}

/// A lumpy heap of sand, 1 unit in radius and height, lying on y = 0.
pub fn heap() -> Model {
    const RINGS: usize = 12;
    const SIDES: usize = 28;
    let point = |ring: usize, side: usize| {
        let angle = (side % SIDES) as f32 / SIDES as f32 * TAU;
        let r = ring as f32 / RINGS as f32;
        let wave = |k: f32, shift: f32| (angle * k + shift).sin();
        let edge = 1.0 + 0.07 * wave(3.0, 0.4) + 0.05 * wave(5.0, 2.0);
        let lump = 1.0 + 0.10 * wave(2.0, 1.0 + r * 3.0) + 0.06 * wave(5.0, r * 7.0);
        let y = (1.0 - r * r).powf(1.35) * (1.0 + (lump - 1.0) * r.min(0.6) * 1.6);
        Vec3::new(angle.cos() * r * edge, y, angle.sin() * r * edge)
    };
    let normal = |ring: usize, side: usize| {
        let out = point((ring + 1).min(RINGS), side) - point(ring.saturating_sub(1), side);
        let around = point(ring.max(1), side + 1) - point(ring.max(1), side + SIDES - 1);
        if ring == 0 { Vec3::Y } else { around.cross(out).normalize_or(Vec3::Y) }
    };
    let mut m = Model::default();
    for ring in 0..RINGS {
        for side in 0..SIDES {
            let at = [(ring, side), (ring, side + 1), (ring + 1, side + 1), (ring + 1, side)];
            let corners = at.map(|(r, s)| point(r, s));
            m.quad(corners, at.map(|(r, s)| normal(r, s)), SAND);
            let first = m.uvs.len() - 4;
            for (uv, corner) in m.uvs[first..].iter_mut().zip(corners) {
                *uv = [corner.x, corner.z];
            }
        }
    }
    m
}

/// A unit square facing +Z. Without vertex colours: in the transparent pass,
/// awsm-renderer 0.48 mixes up colours and UVs on meshes that have both.
pub fn billboard() -> Model {
    let mut m = Model::default();
    let corners = [(-1.0, -1.0), (1.0, -1.0), (1.0, 1.0), (-1.0, 1.0f32)];
    m.flat(corners.map(|(x, y)| Vec3::new(x, y, 0.0) * 0.5), [1.0; 4]);
    m.uvs = corners.map(|(x, y)| [x * 0.5 + 0.5, y * 0.5 + 0.5]).to_vec();
    m.colors.clear();
    m
}

/// One flying clump of sand, about 1 unit wide.
pub fn grain() -> Model {
    let mut m = Model::default();
    let paint = SAND;
    for (sx, sz) in [(1.0, 1.0), (1.0, -1.0), (-1.0, -1.0), (-1.0, 1.0f32)] {
        for sy in [1.0, -1.0f32] {
            let (x, y, z) = (Vec3::X * sx * 0.5, Vec3::Y * sy * 0.4, Vec3::Z * sz * 0.5);
            // Mostly up: sand in the air is lit from all around
            let normal = Vec3::new(sx * 0.4, 1.0, sz * 0.4);
            m.quad([x, y, z, x], [normal; 4], paint);
        }
    }
    m
}

/// The inside of a large ball: the sky's colours are worked out per pixel.
pub fn sky() -> Model {
    let mut m = Model::default();
    let at = |i: usize, j: usize| {
        let (lon, lat) = (i as f32 / 32.0 * TAU, (j as f32 / 16.0 - 0.5) * TAU * 0.5);
        Vec3::new(lon.cos() * lat.cos(), lat.sin(), lon.sin() * lat.cos())
    };
    for j in 0..16 {
        for i in 0..32 {
            let corners = [at(i, j), at(i + 1, j), at(i + 1, j + 1), at(i, j + 1)];
            m.quad(corners, corners, [1.0, 1.0, 1.0, 0.0]);
        }
    }
    m
}
