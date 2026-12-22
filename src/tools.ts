import * as THREE from "three";
import { addHaze } from "./atmosphere";
import type { SandField } from "./sand-field";

export interface Tool {
  name: string;
  icon: string;
  radius: number;
  depth: number;
  /** Seconds per stroke. */
  period: number;
  /** Share of the sand that lands in a pile nearby, and how far away. */
  pile?: { share: number; distance: number };
  grains: number;
  model: () => THREE.Group;
}

const wood = new THREE.MeshLambertMaterial({ color: 0x8a5a30 });
const steel = new THREE.MeshPhongMaterial({ color: 0x8d9499, specular: 0x999999, shininess: 40, side: THREE.DoubleSide });
const bristle = new THREE.MeshLambertMaterial({ color: 0xd9bd84 });

/** Parts are built along -Z, business end furthest away. */
function rod(radius: number, length: number, z: number, material: THREE.Material) {
  const mesh = new THREE.Mesh(new THREE.CylinderGeometry(radius, radius, length, 12), material);
  mesh.rotation.x = Math.PI / 2;
  mesh.position.z = z;
  return mesh;
}

function blade(width: number, length: number, z: number, tip: number) {
  const w = width / 2;
  const shape = new THREE.Shape();
  shape.moveTo(-w, 0);
  shape.lineTo(-w, length * (1 - tip));
  shape.quadraticCurveTo(-w * 0.8, length * 0.95, 0, length);
  shape.quadraticCurveTo(w * 0.8, length * 0.95, w, length * (1 - tip));
  shape.lineTo(w, 0);
  const geometry = new THREE.ExtrudeGeometry(shape, { depth: 0.006, bevelEnabled: false, curveSegments: 10 });
  const mesh = new THREE.Mesh(geometry, steel);
  mesh.rotation.x = -Math.PI / 2;
  mesh.position.z = z;
  return mesh;
}

export const TOOLS: Tool[] = [
  {
    name: "Shovel",
    icon: "M14 3l7 7-2 2-2.5-2.5-6 6L12 17c0 3-4 5-9 4 -1-5 1-9 4-9l1.500 1.500 6-6L12 5z",
    radius: 0.46,
    depth: 0.2,
    period: 0.75,
    pile: { share: 0.6, distance: 1.35 },
    grains: 60,
    model: () => new THREE.Group().add(rod(0.017, 0.8, 0, wood), rod(0.022, 0.14, -0.42, steel), blade(0.2, 0.28, -0.46, 0.45)),
  },
  {
    name: "Trowel",
    icon: "M20 3l1 1-5 6 1 1-3 3L3 21l7-11 3-3 1 1z",
    radius: 0.24,
    depth: 0.09,
    period: 0.42,
    pile: { share: 0.4, distance: 0.7 },
    grains: 24,
    model: () => new THREE.Group().add(rod(0.016, 0.13, 0.05, wood), rod(0.007, 0.08, -0.05, steel), blade(0.085, 0.17, -0.08, 0.95)),
  },
  {
    name: "Brush",
    icon: "M19 3l2 2-7 8-3-3zM10 11l3 3c0 4-4 7-10 7 3-2 3-4 3-6s2-4 4-4z",
    radius: 0.3,
    depth: 0.022,
    period: 0.2,
    grains: 8,
    model: () => {
      const hair = new THREE.Mesh(new THREE.BoxGeometry(0.085, 0.022, 0.08), bristle);
      hair.position.z = -0.14;
      const band = new THREE.Mesh(new THREE.BoxGeometry(0.08, 0.026, 0.035), steel);
      band.position.z = -0.085;
      return new THREE.Group().add(rod(0.012, 0.4, 0.13, wood), band, hair);
    },
  },
];

const REACH = 3.2;
const MAX_GRAINS = 400;
const RING_POINTS = 40;

/** The held tool: aiming, digging strokes, flying sand, and the model in your hand. */
export class Toolbelt {
  selected = -1;
  /** Drawn over the world so the tool never pokes into the ground. */
  readonly handScene = new THREE.Scene();
  readonly ring: THREE.LineLoop;
  readonly grains: THREE.Points;

  private models: THREE.Group[];
  private stroke = 0;
  private striking = false;
  private struck = false;
  private raise = 0;
  private aim = new THREE.Vector3();
  private aiming = false;
  private velocities = new Float32Array(MAX_GRAINS * 3);
  private life = new Float32Array(MAX_GRAINS);
  private nextGrain = 0;

  constructor(
    private camera: THREE.PerspectiveCamera,
    private field: SandField,
    sun: THREE.Vector3,
  ) {
    this.models = TOOLS.map((tool) => tool.model());
    const light = new THREE.DirectionalLight(0xffe2b8, 2.6);
    // The sun, roughly, but always lighting the side facing the player
    light.position.set(sun.x, 1, 0.6);
    this.handScene.add(new THREE.HemisphereLight(0xbfd4ff, 0xb08a5a, 1.6), light, ...this.models);

    const ringGeometry = new THREE.BufferGeometry();
    ringGeometry.setAttribute("position", new THREE.BufferAttribute(new Float32Array(RING_POINTS * 3), 3));
    this.ring = new THREE.LineLoop(
      ringGeometry,
      new THREE.LineBasicMaterial({ color: 0xffffff, transparent: true, opacity: 0.55, depthTest: false }),
    );
    this.ring.frustumCulled = false;

    const grainGeometry = new THREE.BufferGeometry();
    const hidden = new Float32Array(MAX_GRAINS * 3).fill(-1000);
    grainGeometry.setAttribute("position", new THREE.BufferAttribute(hidden, 3));
    const grainMaterial = new THREE.PointsMaterial({ color: 0xc08f55, size: 0.022 });
    grainMaterial.onBeforeCompile = addHaze;
    this.grains = new THREE.Points(grainGeometry, grainMaterial);
    this.grains.frustumCulled = false;
  }

  /** Selecting the current tool again puts it away. */
  select(index: number) {
    if (index >= TOOLS.length) return;
    this.selected = index === this.selected ? -1 : index;
    this.stroke = 0;
    this.striking = false;
    this.raise = 0;
  }

  update(dt: number, digging: boolean, sway: { phase: number; amount: number }) {
    const tool = TOOLS[this.selected] as Tool | undefined;
    this.aiming = tool !== undefined && this.findAim();
    this.ring.visible = this.aiming;
    if (tool && this.aiming) this.drawRing(tool.radius);

    if (tool) {
      if (!this.striking && digging && this.aiming) {
        this.striking = true;
        this.struck = false;
        this.stroke = 0;
      }
      if (this.striking) {
        this.stroke += dt / tool.period;
        if (!this.struck && this.stroke > 0.4) {
          this.struck = true;
          if (this.aiming) this.strike(tool);
        }
        if (this.stroke >= 1) this.striking = false;
      }
    }
    this.poseModel(dt, sway);
    this.moveGrains(dt);
  }

  private findAim(): boolean {
    const direction = this.camera.getWorldDirection(new THREE.Vector3());
    const from = this.camera.position;
    let previous = 0;
    for (let t = 0.2; t <= REACH; t += 0.1) {
      this.aim.copy(from).addScaledVector(direction, t);
      if (this.aim.y <= this.field.heightAt(this.aim.x, this.aim.z)) {
        let lo = previous;
        let hi = t;
        for (let i = 0; i < 6; i++) {
          const mid = (lo + hi) / 2;
          this.aim.copy(from).addScaledVector(direction, mid);
          if (this.aim.y <= this.field.heightAt(this.aim.x, this.aim.z)) hi = mid;
          else lo = mid;
        }
        return true;
      }
      previous = t;
    }
    return false;
  }

  private strike(tool: Tool) {
    const { x, y, z } = this.aim;
    let pile;
    let throwX = 0;
    let throwZ = 0;
    if (tool.pile) {
      // Toss to the right, and a little forward, with some scatter
      const angle = this.camera.rotation.y - 0.25 + (Math.random() - 0.5) * 0.7;
      throwX = Math.cos(angle);
      throwZ = -Math.sin(angle);
      const distance = tool.pile.distance * (0.9 + Math.random() * 0.25);
      pile = { x: x + throwX * distance, z: z + throwZ * distance, share: tool.pile.share };
    }
    this.field.dig(x, z, tool.radius, tool.depth, pile);

    const position = this.grains.geometry.getAttribute("position") as THREE.BufferAttribute;
    const reach = tool.pile?.distance ?? 0.3;
    for (let i = 0; i < tool.grains; i++) {
      const g = this.nextGrain;
      this.nextGrain = (g + 1) % MAX_GRAINS;
      const spread = () => (Math.random() - 0.5) * tool.radius;
      position.setXYZ(g, x + spread(), y + 0.03, z + spread());
      this.velocities[g * 3] = throwX * reach * (1 + Math.random()) + spread() * 1.5;
      this.velocities[g * 3 + 1] = Math.sqrt(reach) * (1 + Math.random() * 1.6);
      this.velocities[g * 3 + 2] = throwZ * reach * (1 + Math.random()) + spread() * 1.5;
      this.life[g] = 1.6;
    }
  }

  private moveGrains(dt: number) {
    const position = this.grains.geometry.getAttribute("position") as THREE.BufferAttribute;
    for (let g = 0; g < MAX_GRAINS; g++) {
      if (this.life[g] <= 0) continue;
      this.life[g] -= dt;
      const v = g * 3;
      this.velocities[v + 1] -= 9.8 * dt;
      const x = position.getX(g) + this.velocities[v] * dt;
      const y = position.getY(g) + this.velocities[v + 1] * dt;
      const z = position.getZ(g) + this.velocities[v + 2] * dt;
      const landed = this.velocities[v + 1] < 0 && y < this.field.heightAt(x, z);
      if (landed || this.life[g] <= 0) {
        this.life[g] = 0;
        position.setXYZ(g, 0, -1000, 0);
      } else {
        position.setXYZ(g, x, y, z);
      }
      position.needsUpdate = true;
    }
  }

  private drawRing(radius: number) {
    const position = this.ring.geometry.getAttribute("position") as THREE.BufferAttribute;
    for (let i = 0; i < RING_POINTS; i++) {
      const a = (i / RING_POINTS) * Math.PI * 2;
      const x = this.aim.x + Math.cos(a) * radius * 0.8;
      const z = this.aim.z + Math.sin(a) * radius * 0.8;
      position.setXYZ(i, x, this.field.heightAt(x, z) + 0.015, z);
    }
    position.needsUpdate = true;
  }

  private poseModel(dt: number, sway: { phase: number; amount: number }) {
    this.raise = Math.min(1, this.raise + dt * 4);
    this.models.forEach((model, i) => (model.visible = i === this.selected));
    const model = this.models[this.selected];
    if (!model) return;

    const t = this.striking ? this.stroke : 0;
    // Down into the sand by 0.4, then lift away
    const thrust = t < 0.4 ? Math.sin((t / 0.4) * (Math.PI / 2)) : Math.cos(((t - 0.4) / 0.6) * (Math.PI / 2));
    const push = this.striking ? thrust : 0;
    const lift = t > 0.4 ? Math.sin(((t - 0.4) / 0.6) * Math.PI) : 0;
    const lowered = (1 - this.raise) ** 2 * 0.5;
    const swayX = Math.sin(sway.phase) * 0.012 * sway.amount;
    const swayY = Math.abs(Math.cos(sway.phase)) * 0.014 * sway.amount;

    // Keep the tool in view on narrow, upright screens
    const side = Math.min(1, this.camera.aspect / 1.2);
    if (this.selected === 0) {
      model.position.set((0.3 - 0.12 * push + 0.1 * lift) * side + swayX, -0.3 - 0.1 * push + 0.06 * lift - lowered + swayY, -0.62 - 0.22 * push);
      model.rotation.set(-0.12 - 0.5 * push + 0.35 * lift, 0.28 - 0.1 * push - 0.35 * lift, -0.3 * lift);
    } else if (this.selected === 1) {
      model.position.set((0.2 - 0.07 * push) * side + swayX, -0.17 - 0.06 * push + 0.03 * lift - lowered + swayY, -0.42 - 0.13 * push);
      model.rotation.set(0.1 - 0.55 * push + 0.3 * lift, 0.35, -0.35 * lift);
    } else {
      const sweep = this.striking ? Math.sin(t * Math.PI * 2) : 0;
      model.position.set((0.16 + 0.05 * sweep) * side + swayX, -0.16 - lowered + swayY - (this.striking ? 0.03 : 0), -0.46);
      model.rotation.set(-0.35, 0.45 - 0.35 * sweep, 0);
    }
  }
}
