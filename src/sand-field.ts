import { noise2, smoothstep } from "./noise";

/** Spacing of the diggable grid, in metres. */
export const CELL = 0.06;
/** Nothing can be dug deeper than this below the original surface. */
const MAX_DEPTH = 2.2;
/** Steepest slope sand holds before it slides (rise over run). */
const REPOSE = 0.95;

const CHUNK_BITS = 6;
const CHUNK = 1 << CHUNK_BITS;
const CHUNK_MASK = CHUNK - 1;

/** Half-size, in cells, of the area simulated around the latest dig. */
const HALF = 58;
const SIZE = HALF * 2 + 1;

/** The untouched desert surface. */
export function duneHeight(x: number, z: number): number {
  const wx = x + 14 * noise2(x / 90, z / 90, 1);
  const wz = z + 14 * noise2(x / 90, z / 90, 2);
  // Long wind-aligned ridges, sharpened towards the crest
  // (slightly rounded, so distant crests stay clean at coarse resolution)
  const ridge = 1 - Math.hypot(noise2(wx / 130, wz / 75, 3), 0.09);
  const dunes = ridge * ridge * ridge * 13;
  const swell = noise2(wx / 38, wz / 30, 4) * 1.6;
  const bumps = noise2(x / 7, z / 6, 5) * 0.14;
  // Keep the starting area gentle
  const open = 0.2 + 0.8 * smoothstep(15, 90, Math.hypot(x, z));
  return (dunes + swell) * open + bumps;
}

export type ChangeListener = (ix0: number, iz0: number, ix1: number, iz1: number) => void;

/**
 * The sand surface: a procedural height plus a sparse grid of edits.
 * Integer coordinates (ix, iz) are grid points, CELL metres apart.
 */
export class SandField {
  private chunks = new Map<number, Float32Array>();
  private listeners: ChangeListener[] = [];

  // Simulation window
  private originX = 0;
  private originZ = 0;
  private active = false;
  private smoothing = 0;
  private base = new Float32Array(SIZE * SIZE);
  private height = new Float32Array(SIZE * SIZE);

  onChange(listener: ChangeListener) {
    this.listeners.push(listener);
  }

  private chunk(ix: number, iz: number, create: boolean): Float32Array | undefined {
    const key = ((ix >> CHUNK_BITS) + 0x100000) * 0x200000 + ((iz >> CHUNK_BITS) + 0x100000);
    let chunk = this.chunks.get(key);
    if (!chunk && create) {
      chunk = new Float32Array(CHUNK * CHUNK);
      this.chunks.set(key, chunk);
    }
    return chunk;
  }

  /** How far the sand at a grid point has moved from its original height. */
  delta(ix: number, iz: number): number {
    const chunk = this.chunk(ix, iz, false);
    return chunk ? chunk[(iz & CHUNK_MASK) * CHUNK + (ix & CHUNK_MASK)] : 0;
  }

  private setDelta(ix: number, iz: number, value: number) {
    const chunk = this.chunk(ix, iz, value !== 0);
    if (chunk) chunk[(iz & CHUNK_MASK) * CHUNK + (ix & CHUNK_MASK)] = value;
  }

  /** Interpolated change in height at a world position. */
  deltaAt(x: number, z: number): number {
    const gx = x / CELL;
    const gz = z / CELL;
    const ix = Math.floor(gx);
    const iz = Math.floor(gz);
    const fx = gx - ix;
    const fz = gz - iz;
    const a = this.delta(ix, iz) * (1 - fx) + this.delta(ix + 1, iz) * fx;
    const b = this.delta(ix, iz + 1) * (1 - fx) + this.delta(ix + 1, iz + 1) * fx;
    return a * (1 - fz) + b * fz;
  }

  heightAt(x: number, z: number): number {
    return duneHeight(x, z) + this.deltaAt(x, z);
  }

  /** Scoop out sand, optionally tossing a share of it onto a pile at (pileX, pileZ). */
  dig(x: number, z: number, radius: number, depth: number, pile?: { x: number; z: number; share: number }) {
    this.focus(x, z);
    const removed = this.addMound(x, z, radius, -depth);
    if (pile) {
      const pileRadius = radius * 1.3;
      // A (1 - r²)² mound holds a third of the volume of its bounding cylinder
      const cells = (Math.PI * (pileRadius / CELL) ** 2) / 3;
      this.addMound(pile.x, pile.z, pileRadius, (removed * pile.share) / cells);
    }
    this.active = true;
    this.smoothing = 14;
  }

  /** Press a shallow dent straight into the surface, such as a footprint. */
  dent(x: number, z: number, radius: number, depth: number) {
    this.flushIfActive();
    const r = Math.ceil(radius / CELL);
    const cx = Math.round(x / CELL);
    const cz = Math.round(z / CELL);
    for (let iz = cz - r; iz <= cz + r; iz++) {
      for (let ix = cx - r; ix <= cx + r; ix++) {
        const d2 = ((ix * CELL - x) ** 2 + (iz * CELL - z) ** 2) / (radius * radius);
        if (d2 >= 1) continue;
        const old = this.delta(ix, iz);
        // Repeated steps don't keep deepening the same print
        const target = Math.min(old, Math.max(old - depth * (1 - d2), -MAX_DEPTH));
        this.setDelta(ix, iz, target);
      }
    }
    this.emit(cx - r, cz - r, cx + r, cz + r);
    if (this.active) this.load(this.originX, this.originZ);
  }

  /** Let steep sand slide. Call once per frame. */
  update() {
    if (!this.active) return;
    let largest = 0;
    for (let i = 0; i < 3; i++) largest = this.relax(i % 2 === 1);
    if (this.smoothing > 0) {
      this.smoothing--;
      this.soften();
    }
    this.flush();
    if (largest < 0.0004 && this.smoothing === 0) this.active = false;
  }

  private focus(x: number, z: number) {
    const ox = Math.round(x / CELL) - HALF;
    const oz = Math.round(z / CELL) - HALF;
    const near = Math.max(Math.abs(ox - this.originX), Math.abs(oz - this.originZ)) < 6;
    if (this.active && near) return;
    this.flushIfActive();
    this.load(ox, oz);
  }

  private load(ox: number, oz: number) {
    const moved = ox !== this.originX || oz !== this.originZ || !this.active;
    this.originX = ox;
    this.originZ = oz;
    for (let j = 0, k = 0; j < SIZE; j++) {
      for (let i = 0; i < SIZE; i++, k++) {
        if (moved) this.base[k] = duneHeight((ox + i) * CELL, (oz + j) * CELL);
        this.height[k] = this.base[k] + this.delta(ox + i, oz + j);
      }
    }
  }

  private flushIfActive() {
    if (this.active) this.flush();
  }

  private flush() {
    for (let j = 0, k = 0; j < SIZE; j++) {
      for (let i = 0; i < SIZE; i++, k++) {
        const d = this.height[k] - this.base[k];
        this.setDelta(this.originX + i, this.originZ + j, Math.abs(d) < 1e-5 ? 0 : d);
      }
    }
    this.emit(this.originX, this.originZ, this.originX + SIZE - 1, this.originZ + SIZE - 1);
  }

  private emit(ix0: number, iz0: number, ix1: number, iz1: number) {
    for (const listener of this.listeners) listener(ix0, iz0, ix1, iz1);
  }

  /** Adds (or removes, if negative) a smooth mound; returns the height removed, summed over cells. */
  private addMound(x: number, z: number, radius: number, amount: number): number {
    let removed = 0;
    const r = Math.ceil(radius / CELL) + 1;
    const ci = Math.round(x / CELL) - this.originX;
    const cj = Math.round(z / CELL) - this.originZ;
    for (let j = Math.max(1, cj - r); j <= Math.min(SIZE - 2, cj + r); j++) {
      for (let i = Math.max(1, ci - r); i <= Math.min(SIZE - 2, ci + r); i++) {
        const dx = (this.originX + i) * CELL - x;
        const dz = (this.originZ + j) * CELL - z;
        const d2 = (dx * dx + dz * dz) / (radius * radius);
        if (d2 >= 1) continue;
        const k = j * SIZE + i;
        const old = this.height[k];
        const next = Math.max(old + amount * (1 - d2) ** 2, this.base[k] - MAX_DEPTH);
        this.height[k] = next;
        removed += old - next;
      }
    }
    return Math.max(0, removed);
  }

  /** Round off hard creases, such as the rim of a pit. Untouched sand has none, so it stays put. */
  private soften() {
    const h = this.height;
    for (let j = 1; j < SIZE - 1; j++) {
      for (let i = 1; i < SIZE - 1; i++) {
        const k = j * SIZE + i;
        const crease = (h[k - 1] + h[k + 1] + h[k - SIZE] + h[k + SIZE]) / 4 - h[k];
        if (Math.abs(crease) > 0.0015) h[k] += crease * 0.3;
      }
    }
  }

  /** One pass of sand sliding downhill wherever it is too steep. */
  private relax(reverse: boolean): number {
    const h = this.height;
    const straight = REPOSE * CELL;
    const diagonal = straight * Math.SQRT2;
    let largest = 0;
    const slide = (a: number, b: number, limit: number) => {
      const diff = h[a] - h[b];
      const excess = Math.abs(diff) - limit;
      if (excess <= 0) return;
      const move = excess * 0.22 * Math.sign(diff);
      h[a] -= move;
      h[b] += move;
      if (excess > largest) largest = excess;
    };
    for (let n = 0; n < (SIZE - 2) * (SIZE - 2); n++) {
      const m = reverse ? (SIZE - 2) * (SIZE - 2) - 1 - n : n;
      const i = 1 + (m % (SIZE - 2));
      const j = 1 + Math.floor(m / (SIZE - 2));
      if (i === SIZE - 2 || j === SIZE - 2) continue;
      const k = j * SIZE + i;
      slide(k, k + 1, straight);
      slide(k, k + SIZE, straight);
      slide(k, k + SIZE + 1, diagonal);
      slide(k + 1, k + SIZE, diagonal);
    }
    return largest;
  }
}
