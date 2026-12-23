//! The untouched desert, on the CPU: for walking, aiming and placing things.
//! `shaders/dunes.wgsl` computes the same heights on the GPU.

use glam::{IVec2, Vec2};

fn mix(x: i32, y: i32, seed: u32) -> u32 {
    let mut h = (x as u32)
        .wrapping_mul(374761393)
        .wrapping_add((y as u32).wrapping_mul(668265263))
        .wrapping_add(seed.wrapping_mul(1274126177));
    h = (h ^ (h >> 13)).wrapping_mul(1274126177);
    h = (h ^ (h >> 16)).wrapping_mul(2246822519);
    h ^ (h >> 13)
}

/// A fixed random number (0..1) for each integer point.
pub fn hash(x: i32, y: i32, seed: u32) -> f32 {
    (mix(x, y, seed) as f64 / 4294967296.0) as f32
}

fn lattice(cell: IVec2, seed: u32, f: Vec2) -> f32 {
    let angle = (mix(cell.x, cell.y, seed) >> 26) as f32 * 0.09817477;
    Vec2::from_angle(angle).dot(f)
}

/// 2D gradient noise, roughly -1..1.
fn noise(p: Vec2, seed: u32) -> f32 {
    let cell = p.floor().as_ivec2();
    let f = p - p.floor();
    let u = f * f * f * (f * (f * 6.0 - 15.0) + 10.0);
    let a = lattice(cell, seed, f);
    let b = lattice(cell + IVec2::X, seed, f - Vec2::X);
    let c = lattice(cell + IVec2::Y, seed, f - Vec2::Y);
    let d = lattice(cell + IVec2::ONE, seed, f - Vec2::ONE);
    let top = a + (b - a) * u.x;
    let bottom = c + (d - c) * u.x;
    1.41 * (top + (bottom - top) * u.y)
}

pub fn smoothstep(a: f32, b: f32, x: f32) -> f32 {
    let t = ((x - a) / (b - a)).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

pub fn dune_height(p: Vec2) -> f32 {
    let w = p + 14.0 * Vec2::new(noise(p / 90.0, 1), noise(p / 90.0, 2));
    let r = noise(w / Vec2::new(130.0, 75.0), 3);
    let ridge = 1.0 - (r * r + 0.0081).sqrt();
    let dunes = ridge * ridge * ridge * 8.0;
    let swell = noise(w / Vec2::new(38.0, 30.0), 4) * 1.6;
    let bumps = noise(p / Vec2::new(7.0, 6.0), 5) * 0.14;
    let hummocks = noise(p / Vec2::new(1.9, 1.4), 6) * 0.017;
    let open = 0.34 + 0.66 * smoothstep(10.0, 60.0, p.length());
    (dunes + swell) * open + bumps + hummocks
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn dunes_are_gentle_enough_not_to_collapse_by_themselves() {
        let mut steepest = 0.0f32;
        for z in -300..300 {
            for x in -300..300 {
                let p = Vec2::new(x as f32, z as f32) * 1.3;
                let h = dune_height(p);
                assert!((-3.0..18.0).contains(&h), "{h} at {p}");
                let slope = Vec2::new(
                    dune_height(p + Vec2::X * 0.05) - h,
                    dune_height(p + Vec2::Y * 0.05) - h,
                ) / 0.05;
                steepest = steepest.max(slope.length());
            }
        }
        assert!(steepest < 0.62, "steepest slope {steepest}");
    }
}
