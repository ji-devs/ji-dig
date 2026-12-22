use std::f32::consts::TAU;

use glam::Vec2;

/// A small random number generator (xorshift), good enough for scattering sand.
pub struct Rng(u32);

impl Rng {
    pub fn new(seed: u32) -> Self {
        Self(seed | 1)
    }

    pub fn next(&mut self) -> f32 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 17;
        self.0 ^= self.0 << 5;
        (self.0 >> 8) as f32 / (1 << 24) as f32
    }

    pub fn range(&mut self, from: f32, to: f32) -> f32 {
        from + (to - from) * self.next()
    }

    /// A point in the unit disc, denser towards the middle.
    pub fn disc(&mut self) -> Vec2 {
        Vec2::from_angle(self.next() * TAU) * self.next()
    }

    pub fn shuffle<T>(&mut self, items: &mut [T]) {
        for i in (1..items.len()).rev() {
            items.swap(i, (self.next() * (i + 1) as f32) as usize);
        }
    }
}
