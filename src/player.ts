import * as THREE from "three";
import type { Input } from "./input";
import type { SandField } from "./sand-field";

const EYE = 1.65;
const WALK = 2.6;
const RUN = 6;
const STRIDE = 0.78;

export class Player {
  readonly position = new THREE.Vector3();
  yaw = 0;
  pitch = -0.08;

  private velocity = new THREE.Vector3();
  private grounded = true;
  private ground = 0;
  private walked = 0;
  private bob = 0;
  private steps = 0;

  constructor(
    private camera: THREE.PerspectiveCamera,
    private field: SandField,
  ) {
    this.ground = field.heightAt(0, 0);
    this.position.y = this.ground;
    camera.rotation.order = "YXZ";
  }

  update(dt: number, input: Input) {
    const look = input.takeLook();
    this.yaw -= look.x;
    this.pitch = THREE.MathUtils.clamp(this.pitch - look.y, -1.5, 1.45);

    const sin = Math.sin(this.yaw);
    const cos = Math.cos(this.yaw);
    const dirX = input.move.x * cos - input.move.y * sin;
    const dirZ = -input.move.x * sin - input.move.y * cos;
    const { x, z } = this.position;

    // Climbing soft sand is slow
    const ahead = 0.4;
    const climb = (this.field.heightAt(x + dirX * ahead, z + dirZ * ahead) - this.field.heightAt(x, z)) / ahead;
    const speed = (input.run ? RUN : WALK) / (1 + 1.1 * Math.max(0, climb));
    const grip = 1 - Math.exp(-dt * (this.grounded ? 10 : 2));
    this.velocity.x += (dirX * speed - this.velocity.x) * grip;
    this.velocity.z += (dirZ * speed - this.velocity.z) * grip;
    this.position.x += this.velocity.x * dt;
    this.position.z += this.velocity.z * dt;

    // Smooth the ground a little so pits and spoil heaps don't jolt the view
    const target = this.field.heightAt(this.position.x, this.position.z);
    this.ground += (target - this.ground) * (1 - Math.exp(-dt * 14));
    if (this.grounded && input.jump) {
      this.velocity.y = 3.6;
      this.grounded = false;
    }
    if (this.grounded) {
      this.position.y = this.ground;
    } else {
      this.velocity.y -= 9.8 * dt;
      this.position.y += this.velocity.y * dt;
      if (this.position.y <= this.ground) {
        this.position.y = this.ground;
        this.velocity.y = 0;
        this.grounded = true;
      }
    }

    const pace = Math.hypot(this.velocity.x, this.velocity.z);
    if (this.grounded) this.walk(pace * dt, pace);

    this.camera.position.set(
      this.position.x,
      this.position.y + EYE - Math.abs(Math.sin(this.walked * (Math.PI / STRIDE))) * 0.045 * this.bob,
      this.position.z,
    );
    this.camera.rotation.set(this.pitch, this.yaw, 0);
  }

  /** 0..1 walking cycle and strength, for swaying the held tool. */
  get sway() {
    return { phase: (this.walked / STRIDE) * Math.PI, amount: this.bob };
  }

  private walk(distance: number, pace: number) {
    this.walked += distance;
    this.bob += (Math.min(1, pace / WALK) - this.bob) * Math.min(1, distance * 4 + 0.05);
    const step = Math.floor(this.walked / STRIDE);
    if (step === this.steps || pace < 0.3) return;
    this.steps = step;
    const side = step % 2 ? 0.13 : -0.13;
    const fx = this.velocity.x / pace;
    const fz = this.velocity.z / pace;
    // Heel and ball of the foot
    for (const [along, radius, depth] of [[-0.07, 0.13, 0.022], [0.09, 0.15, 0.026]]) {
      this.field.dent(
        this.position.x + fx * along - fz * side,
        this.position.z + fz * along + fx * side,
        radius,
        depth,
      );
    }
  }
}
