/** Deterministic 0..1 hash of an integer lattice point. */
export function hash2(x: number, y: number, seed = 0): number {
  let h = Math.imul(x, 374761393) + Math.imul(y, 668265263) + Math.imul(seed, 1274126177);
  h = Math.imul(h ^ (h >>> 13), 1274126177);
  h = Math.imul(h ^ (h >>> 16), 2246822519);
  return ((h ^ (h >>> 13)) >>> 0) / 4294967296;
}

const GRAD_COUNT = 64;
const gradX = new Float64Array(GRAD_COUNT);
const gradY = new Float64Array(GRAD_COUNT);
for (let i = 0; i < GRAD_COUNT; i++) {
  gradX[i] = Math.cos((i / GRAD_COUNT) * Math.PI * 2);
  gradY[i] = Math.sin((i / GRAD_COUNT) * Math.PI * 2);
}

/** 2D gradient noise, roughly -1..1. */
export function noise2(x: number, y: number, seed = 0): number {
  const xi = Math.floor(x);
  const yi = Math.floor(y);
  const fx = x - xi;
  const fy = y - yi;
  const corner = (dx: number, dy: number) => {
    const g = Math.floor(hash2(xi + dx, yi + dy, seed) * GRAD_COUNT);
    return gradX[g] * (fx - dx) + gradY[g] * (fy - dy);
  };
  const u = fx * fx * fx * (fx * (fx * 6 - 15) + 10);
  const v = fy * fy * fy * (fy * (fy * 6 - 15) + 10);
  const a = corner(0, 0);
  const b = corner(1, 0);
  const c = corner(0, 1);
  const d = corner(1, 1);
  return 1.41 * (a + (b - a) * u + (c - a) * v + (a - b - c + d) * u * v);
}

export function smoothstep(a: number, b: number, x: number): number {
  const t = Math.min(1, Math.max(0, (x - a) / (b - a)));
  return t * t * (3 - 2 * t);
}
