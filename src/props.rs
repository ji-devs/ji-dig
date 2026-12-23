//! Small built-in-code models: the tools, pottery sherds and flying grains.

use std::f32::consts::TAU;

use awsm_renderer::raw_mesh::RawMeshData;
use glam::{Vec2, Vec3};

/// RGB plus what it is made of (see prop_material.wgsl): 0 dull, 1 steel,
/// 2 loose sand, 3 varnished wood. Steel uses the colour differently: how
/// polished by use it is, how sandy, and how rusty.
type Paint = [f32; 4];

const WOOD: Paint = [0.40, 0.225, 0.10, 3.0];
const STEEL: Paint = [0.35, 0.1, 0.45, 1.0];
/// Freshly dug sand is a little damp, so darker than the sunbaked surface.
const SAND: Paint = [0.57, 0.385, 0.225, 2.0];
const BRISTLE: Paint = [0.55, 0.40, 0.20, 0.0];

#[derive(Default)]
pub struct Model {
    positions: Vec<[f32; 3]>,
    normals: Vec<[f32; 3]>,
    colors: Vec<[f32; 4]>,
    /// In metres: around or across, and along.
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

    /// Sets the texture position of the newest quad.
    fn map(&mut self, uvs: [[f32; 2]; 4]) {
        let first = self.uvs.len() - 4;
        self.uvs[first..].copy_from_slice(&uvs);
    }

    /// A round bar along Z, thinner or thicker along the way.
    fn rod(&mut self, profile: &[(f32, f32)], paint: Paint) {
        const SIDES: usize = 24;
        let ring = |i: usize| Vec2::from_angle(i as f32 / SIDES as f32 * TAU);
        // Slopes run smoothly from one part into the next, except at sharp edges
        let slope = |i: usize| {
            let (z0, r0) = profile[i];
            let (z1, r1) = profile[i + 1];
            ((r1 - r0) / (z0 - z1).max(0.0005)).clamp(-3.0, 3.0)
        };
        let joint = |part: usize, other: Option<usize>| match other {
            Some(other) if other + 1 < profile.len() && (slope(other) - slope(part)).abs() < 0.8 => {
                (slope(other) + slope(part)) * 0.5
            }
            _ => slope(part),
        };
        for (part, pair) in profile.windows(2).enumerate() {
            let [(z0, r0), (z1, r1)] = [pair[0], pair[1]];
            let (s0, s1) = (joint(part, part.checked_sub(1)), joint(part, Some(part + 1)));
            for i in 0..SIDES {
                let (a, b) = (ring(i), ring(i + 1));
                let corners = [
                    (a * r0).extend(z0),
                    (b * r0).extend(z0),
                    (b * r1).extend(z1),
                    (a * r1).extend(z1),
                ];
                let normals = [a.extend(s0), b.extend(s0), b.extend(s1), a.extend(s1)];
                self.quad(corners, normals, paint);
                let turn = |i: usize| i as f32 / SIDES as f32 * TAU * 0.016;
                let (u0, u1) = (turn(i), turn(i + 1));
                self.map([[u0, z0], [u1, z0], [u1, z1], [u0, z1]]);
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

    /// A dished, pointed steel blade running along -Z from `z`, with real
    /// thickness so its edge catches the light.
    fn blade(&mut self, width: f32, length: f32, z: f32, tip: f32, dish: f32) {
        const ALONG: usize = 20;
        const ACROSS: usize = 16;
        const THICK: f32 = 0.0035;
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
                // Digging polishes the end and the rim; sand clings further up
                let paint = |(i, j): (usize, usize)| {
                    let v = i as f32 / ALONG as f32;
                    let u = (j as f32 / ACROSS as f32 * 2.0 - 1.0).abs();
                    let worn = (v * v * 0.85 + u.powi(6) * 0.5).min(1.0);
                    [worn, 0.75 * (1.0 - u * u) * (1.0 - (v - 0.45).abs()), 0.75 * (1.0 - v).powi(3), 1.0]
                };
                let corners = at.map(|(i, j)| point(i, j));
                let normals = at.map(|(i, j)| normal(i, j));
                for side in [1.0, -1.0] {
                    let moved = [0, 1, 2, 3].map(|k| corners[k] + normals[k] * THICK * 0.5 * side);
                    self.quad(moved, normals.map(|n| n * side), STEEL);
                    self.map(corners.map(|c| [c.x, c.z]));
                    let first = self.colors.len() - 4;
                    self.colors[first..].copy_from_slice(&at.map(paint));
                }
            }
        }
        // The rim: down one side, around the end and back up
        let mut rim: Vec<(usize, usize)> = (0..=ALONG).map(|i| (i, 0)).collect();
        rim.extend((1..=ACROSS).map(|j| (ALONG, j)));
        rim.extend((0..ALONG).rev().map(|i| (i, ACROSS)));
        rim.push((0, 0));
        for pair in rim.windows(2) {
            let [a, b] = [pair[0], pair[1]].map(|(i, j)| (point(i, j), normal(i, j) * THICK * 0.5));
            self.flat([a.0 + a.1, b.0 + b.1, b.0 - b.1, a.0 - a.1], [0.95, 0.0, 0.0, 1.0]);
            self.map([a.0, b.0, b.0, a.0].map(|c| [c.x, c.z]));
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
            // Along the tool: the direction of wood grain and scratches
            tangents: Some(
                self.normals
                    .iter()
                    .map(|n| if n[2].abs() > 0.9 { [1.0, 0.0, 0.0, 1.0] } else { [0.0, 0.0, 1.0, 1.0] })
                    .collect(),
            ),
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
    m.rod(
        &[(1.22, 0.008), (1.216, 0.015), (1.205, 0.0185), (0.4, 0.0175), (0.0, 0.0165), (-0.36, 0.0175)],
        WOOD,
    );
    // The socket, with a rolled collar and a rivet, running out onto the blade
    m.rod(
        &[
            (-0.262, 0.0195),
            (-0.266, 0.0225),
            (-0.278, 0.0225),
            (-0.282, 0.0205),
            (-0.4, 0.019),
            (-0.5, 0.012),
            (-0.58, 0.003),
        ],
        STEEL,
    );
    m.block(Vec3::new(0.0, 0.0205, -0.32), Vec3::new(0.008, 0.004, 0.008), [0.7, 0.0, 0.2, 1.0]);
    m.blade(0.27, 0.35, -0.42, 0.55, 0.045);
    m
}

pub fn trowel() -> Model {
    let mut m = Model::default();
    m.rod(
        &[
            (0.125, 0.004),
            (0.122, 0.010),
            (0.112, 0.0145),
            (0.09, 0.017),
            (0.06, 0.0165),
            (0.03, 0.0135),
            (0.005, 0.0135),
            (-0.012, 0.0155),
        ],
        WOOD,
    );
    m.rod(&[(-0.008, 0.0165), (-0.022, 0.0165), (-0.026, 0.007), (-0.07, 0.0055), (-0.12, 0.002)], STEEL);
    m.blade(0.092, 0.175, -0.075, 0.95, 0.009);
    m
}

pub fn brush() -> Model {
    let mut m = Model::default();
    m.rod(
        &[(0.2, 0.004), (0.197, 0.0075), (0.16, 0.0105), (0.1, 0.0125), (0.03, 0.0095), (-0.03, 0.0105), (-0.07, 0.014)],
        WOOD,
    );
    m.block(Vec3::new(0.0, 0.0, -0.085), Vec3::new(0.085, 0.026, 0.035), STEEL);
    // Two rows of tufts, no two quite alike
    for i in 0..34 {
        let x = (i as f32 / 2.0 - 8.25) * 0.0049;
        let y = if i % 2 == 0 { -0.0048 } else { 0.0048 };
        let tint = 0.85 + 0.3 * ((i * 7 % 5) as f32 / 4.0);
        let paint = [BRISTLE[0] * tint, BRISTLE[1] * tint, BRISTLE[2] * tint, 0.0];
        let reach = 0.078 + 0.006 * ((i * 3 % 4) as f32 / 3.0);
        m.block(
            Vec3::new(x, y, -0.1 - reach * 0.5),
            Vec3::new(0.0044, 0.0088, reach),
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

/// Half a stork: one wing and half the body, wing along +X, head towards -Z.
pub fn wing() -> Model {
    let mut m = Model::default();
    let (white, black) = ([0.85, 0.82, 0.78, 0.0], [0.03, 0.03, 0.035, 0.0]);
    let at = |x: f32, y: f32, z: f32| Vec3::new(x, y, z);
    m.flat([at(0.0, 0.0, -0.2), at(0.0, 0.0, 0.2), at(0.45, 0.07, 0.16), at(0.45, 0.07, -0.24)], white);
    m.flat([at(0.45, 0.07, -0.24), at(0.45, 0.07, 0.16), at(1.0, 0.1, 0.12), at(0.92, 0.1, -0.14)], black);
    m.flat([at(0.0, 0.0, 0.2), at(0.0, 0.0, 0.32), at(0.45, 0.07, 0.26), at(0.45, 0.07, 0.16)], black);
    m.flat([at(0.0, 0.0, -0.75), at(0.0, 0.0, -0.2), at(0.1, 0.0, -0.1), at(0.035, 0.0, -0.45)], white);
    m.flat([at(0.0, 0.0, -0.2), at(0.0, 0.0, 0.5), at(0.08, 0.0, 0.42), at(0.1, 0.0, -0.1)], white);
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
