use std::f32::consts::{PI, TAU};

use glam::{Vec2, Vec3};

use crate::dunes::smoothstep;
use crate::protocol::{Controls, Sound};
use crate::sand::{Op, OpKind, Sand};

const EYE: f32 = 1.65;
/// How much lower the eyes are when kneeling.
const KNEEL: f32 = 0.6;
const WALK: f32 = 2.6;
const RUN: f32 = 6.0;
const STRIDE: f32 = 0.78;
const RUN_STRIDE: f32 = 1.5;

pub struct Player {
    pub position: Vec3,
    velocity: Vec3,
    grounded: bool,
    /// The ground underfoot, smoothed so pits and heaps don't jolt the view.
    ground: f32,
    /// Distance walked, counted in steps.
    walked: f32,
    bob: f32,
    steps: i32,
    kneel: f32,
}

impl Player {
    pub fn new(sand: &Sand) -> Self {
        let ground = sand.height(Vec2::ZERO);
        Self {
            position: Vec3::new(0.0, ground, 0.0),
            velocity: Vec3::ZERO,
            grounded: true,
            ground,
            walked: 0.0,
            bob: 0.0,
            steps: 0,
            kneel: 0.0,
        }
    }

    pub fn eye(&self) -> Vec3 {
        let dip = (0.5 - 0.5 * (self.walked * TAU).cos()) * 0.022 * self.bob;
        self.position + Vec3::Y * (EYE - dip - KNEEL * self.kneel)
    }

    /// Walking cycle and strength (0..1), for swaying the held tool.
    pub fn sway(&self) -> (f32, f32) {
        (self.walked * PI, self.bob)
    }

    pub fn update(&mut self, dt: f32, controls: &Controls, kneel: bool, sand: &mut Sand, sounds: &mut Vec<(Sound, f32)>) {
        let pace = Vec2::new(self.velocity.x, self.velocity.z).length();
        let down = if kneel { 1.0 - smoothstep(0.5, 1.8, pace) } else { 0.0 };
        self.kneel += (down - self.kneel) * (1.0 - (-dt * 6.0).exp());

        let (sin, cos) = controls.yaw.sin_cos();
        let dir = Vec2::new(
            controls.move_x * cos - controls.move_y * sin,
            -controls.move_x * sin - controls.move_y * cos,
        );
        let at = Vec2::new(self.position.x, self.position.z);

        // Climbing soft sand is slow
        let climb = (sand.height(at + dir * 0.4) - sand.height(at)) / 0.4;
        let speed = if controls.run { RUN } else { WALK } / (1.0 + 1.1 * climb.max(0.0));
        let grip = 1.0 - (-dt * if self.grounded { 10.0 } else { 2.0 }).exp();
        self.velocity.x += (dir.x * speed - self.velocity.x) * grip;
        self.velocity.z += (dir.y * speed - self.velocity.z) * grip;
        self.position.x += self.velocity.x * dt;
        self.position.z += self.velocity.z * dt;

        let target = sand.height(Vec2::new(self.position.x, self.position.z));
        self.ground += (target - self.ground) * (1.0 - (-dt * 14.0).exp());
        if self.grounded && controls.jump {
            self.velocity.y = 3.6;
            self.grounded = false;
        }
        if !self.grounded {
            self.velocity.y -= 9.8 * dt;
            self.position.y += self.velocity.y * dt;
            if self.position.y <= self.ground {
                self.velocity.y = 0.0;
                self.grounded = true;
            }
        }
        if self.grounded {
            self.position.y = self.ground;
            self.walk(dt, sand, sounds);
        }
    }

    fn walk(&mut self, dt: f32, sand: &mut Sand, sounds: &mut Vec<(Sound, f32)>) {
        let velocity = Vec2::new(self.velocity.x, self.velocity.z);
        let pace = velocity.length();
        // Running takes longer steps, not just faster ones
        let stride = STRIDE + (RUN_STRIDE - STRIDE) * smoothstep(WALK, RUN, pace);
        self.walked += pace * dt / stride;
        self.bob += ((pace / WALK).min(1.0) - self.bob) * (1.0 - (-dt * 6.0).exp());
        let step = self.walked.floor() as i32;
        if step == self.steps || pace < 0.3 {
            return;
        }
        self.steps = step;
        sounds.push((Sound::Step, 0.6 + 0.4 * smoothstep(WALK, RUN, pace)));
        let forward = velocity / pace;
        let side = forward.perp() * if step % 2 == 0 { 0.12 } else { -0.12 };
        let foot = Vec2::new(self.position.x, self.position.z) + side;
        // Heel and ball of the foot
        for (along, radius, depth) in [(-0.075, 0.062, 0.024), (0.055, 0.078, 0.030)] {
            sand.push(Op {
                kind: OpKind::Dent,
                pos: foot + forward * along,
                dir: forward,
                radius,
                amount: depth,
            });
        }
    }
}
