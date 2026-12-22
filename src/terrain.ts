import * as THREE from "three";
import { addHaze } from "./atmosphere";
import { CELL, duneHeight, type SandField } from "./sand-field";

/**
 * Terrain drawn as nested square rings centred on the player (a "geometry clipmap").
 * Each ring has the same number of vertices but twice the spacing of the one inside it:
 * 6 cm underfoot, about 8 m at the horizon. Heights live in wrap-around textures, so
 * moving only computes the newly exposed strips.
 */
const LEVELS = 8;
const N = 120; // cells per side; N / 2 must be even
const TEX = 128; // power of two, larger than N + 5
const MARGIN = 2; // extra samples around the edge, for normals
const SHADOW_LEVELS = 3;

const vertexHead = /* glsl */ `
uniform highp sampler2D uHeights;
uniform ivec2 uOrigin;
uniform float uCell;
uniform vec2 uCenter;

vec2 sandTexel(ivec2 p) {
  p = clamp(p, ivec2(-${MARGIN}), ivec2(${N + MARGIN})) + uOrigin;
  return texelFetch(uHeights, p & ${TEX - 1}, 0).rg;
}

float sandMorph(ivec2 p) {
  vec2 d = abs(vec2(p + uOrigin) * uCell - uCenter) / (uCell * ${(N / 2 - 2).toFixed(1)});
  return smoothstep(0.7, 1.0, max(d.x, d.y));
}

// Towards the outer edge, slide odd vertices onto the coarser ring's surface so no cracks show
vec3 sandPosition(ivec2 p, float morph) {
  ivec2 odd = p & 1;
  ivec2 off = ivec2(odd.x, -odd.y);
  float fine = sandTexel(p).r;
  float coarse = 0.5 * (sandTexel(p + off).r + sandTexel(p - off).r);
  vec2 xz = vec2(p + uOrigin) * uCell;
  return vec3(xz.x, mix(fine, coarse, morph), xz.y);
}
`;

const beginVertex = /* glsl */ `
ivec2 gridP = ivec2(position.xz);
vec3 transformed = sandPosition(gridP, sandMorph(gridP));
`;

function ringGeometry(position: THREE.BufferAttribute, hole?: { x: number; z: number }) {
  const index: number[] = [];
  for (let z = 0; z < N; z++) {
    for (let x = 0; x < N; x++) {
      if (hole && x >= hole.x && x < hole.x + N / 2 && z >= hole.z && z < hole.z + N / 2) continue;
      const a = z * (N + 1) + x;
      index.push(a, a + N + 1, a + 1, a + 1, a + N + 1, a + N + 2);
    }
  }
  const geometry = new THREE.BufferGeometry();
  geometry.setAttribute("position", position);
  geometry.setIndex(index);
  return geometry;
}

/** Tiling noise with mipmaps: cheap grain that doesn't shimmer in the distance. */
function grainTexture() {
  const size = 256;
  const data = new Uint8Array(size * size * 4);
  for (let i = 0; i < data.length; i++) data[i] = Math.random() * 256;
  const texture = new THREE.DataTexture(data, size, size);
  texture.wrapS = texture.wrapT = THREE.RepeatWrapping;
  texture.magFilter = THREE.LinearFilter;
  texture.minFilter = THREE.LinearMipmapLinearFilter;
  texture.generateMipmaps = true;
  texture.anisotropy = 4;
  texture.needsUpdate = true;
  return texture;
}

class Level {
  readonly mesh: THREE.Mesh;
  readonly step: number;
  private originX = Number.NaN;
  private originZ = Number.NaN;
  private data = new Float32Array(TEX * TEX * 2);
  private texture = new THREE.DataTexture(this.data, TEX, TEX, THREE.RGFormat, THREE.FloatType);
  private uniforms;

  constructor(
    readonly index: number,
    private field: SandField,
    private rings: THREE.BufferGeometry[],
    grain: THREE.Texture,
  ) {
    this.step = 1 << index;
    this.uniforms = {
      uHeights: { value: this.texture },
      uOrigin: { value: new THREE.Vector2() },
      uCell: { value: CELL * this.step },
      uCenter: { value: new THREE.Vector2() },
      uGrain: { value: grain },
    };

    const material = new THREE.MeshLambertMaterial({ color: 0xffffff });
    // A height field has no back faces for the light to see
    material.shadowSide = THREE.FrontSide;
    material.onBeforeCompile = (shader) => this.patchSurface(shader);
    material.customProgramCacheKey = () => "sand";

    this.mesh = new THREE.Mesh(rings[0], material);
    this.mesh.frustumCulled = false;
    this.mesh.receiveShadow = true;

    if (index < SHADOW_LEVELS) {
      const depth = new THREE.MeshDepthMaterial();
      depth.onBeforeCompile = (shader) => {
        Object.assign(shader.uniforms, this.uniforms);
        shader.vertexShader = shader.vertexShader
          .replace("#include <common>", `#include <common>\n${vertexHead}`)
          .replace("#include <begin_vertex>", beginVertex);
      };
      depth.customProgramCacheKey = () => "sand-depth";
      this.mesh.castShadow = true;
      this.mesh.customDepthMaterial = depth;
    }
  }

  private patchSurface(shader: Parameters<THREE.Material["onBeforeCompile"]>[0]) {
    Object.assign(shader.uniforms, this.uniforms);
    addHaze(shader);
    shader.vertexShader = shader.vertexShader
      .replace(
        "#include <common>",
        `#include <common>
        ${vertexHead}
        varying float vMoved;
        varying float vHollow;`,
      )
      .replace(
        "#include <beginnormal_vertex>",
        /* glsl */ `
        ivec2 np = ivec2(position.xz);
        float nm = sandMorph(np);
        vec2 fineSlope = vec2(
          sandTexel(np - ivec2(1, 0)).r - sandTexel(np + ivec2(1, 0)).r,
          sandTexel(np - ivec2(0, 1)).r - sandTexel(np + ivec2(0, 1)).r) / (2.0 * uCell);
        vec2 wideSlope = vec2(
          sandTexel(np - ivec2(2, 0)).r - sandTexel(np + ivec2(2, 0)).r,
          sandTexel(np - ivec2(0, 2)).r - sandTexel(np + ivec2(0, 2)).r) / (4.0 * uCell);
        vec2 slope = mix(fineSlope, wideSlope, nm);
        vec3 objectNormal = normalize(vec3(slope.x, 1.0, slope.y));

        vec2 here = sandTexel(np).rg;
        vMoved = here.g;
        // Compare with dug depth nearby: hollows see less sky, so they get less ambient light
        int reach = max(1, int(0.5 / uCell));
        float around = 0.25 * (
          sandTexel(np + ivec2(reach, 0)).g + sandTexel(np - ivec2(reach, 0)).g +
          sandTexel(np + ivec2(0, reach)).g + sandTexel(np - ivec2(0, reach)).g);
        vHollow = max(0.0, around - here.g) + 0.35 * max(0.0, -here.g);`,
      )
      .replace("#include <begin_vertex>", beginVertex);

    shader.fragmentShader = shader.fragmentShader
      .replace(
        "#include <common>",
        `#include <common>
        uniform sampler2D uGrain;
        varying float vMoved;
        varying float vHollow;`,
      )
      .replace(
        "#include <color_fragment>",
        /* glsl */ `
        float viewDist = length(vWorld - cameraPosition);
        vec4 fineGrain = texture2D(uGrain, vWorld.xz * 1.9);
        vec4 patches = texture2D(uGrain, vWorld.xz * 0.0031);
        float disturbed = smoothstep(0.002, 0.03, abs(vMoved) + (fineGrain.b - 0.5) * 0.012);
        float damp = smoothstep(0.08, 0.9, -vMoved);
        vec3 sand = mix(vec3(0.62, 0.43, 0.245), vec3(0.70, 0.51, 0.31), patches.r);
        sand *= mix(1.0, 0.93, disturbed);
        sand = mix(sand, vec3(0.42, 0.275, 0.155), damp * 0.85);
        sand *= 0.80 + 0.40 * mix(fineGrain.r, fineGrain.g, 0.4);
        diffuseColor.rgb = sand;`,
      )
      .replace(
        "#include <normal_fragment_maps>",
        /* glsl */ `
        {
          // Wind ripples, erased wherever the sand has been disturbed
          vec2 windDir = normalize(vec2(0.86, 0.5));
          vec2 warp = vec2(
            sin(vWorld.z * 1.3 + sin(vWorld.x * 0.7)) + 0.5 * sin(vWorld.z * 3.1 + vWorld.x * 1.7),
            sin(vWorld.x * 0.23 + vWorld.z * 0.31));
          float phase = dot(vWorld.xz, windDir) * 38.0 + warp.x * 1.5 + warp.y * 3.0;
          float visible = 1.0 - smoothstep(0.6, 2.2, fwidth(phase));
          float strength = 0.55 + 0.45 * sin(vWorld.x * 0.19 + 1.3 * sin(vWorld.z * 0.13));
          float ripple = (cos(phase) + 0.35 * cos(2.0 * phase)) * 0.20 * strength * visible * (1.0 - disturbed);
          vec2 tilt = windDir * ripple;
          float near = 1.0 - smoothstep(4.0, 22.0, viewDist);
          tilt += (fineGrain.ba - 0.5) * (0.28 + 0.25 * disturbed) * near;
          normal = normalize(normal + mat3(viewMatrix) * vec3(-tilt.x, 0.0, -tilt.y));
        }`,
      )
      .replace(
        "#include <aomap_fragment>",
        /* glsl */ `
        // Hollows see less sky, but sunlit sand around them bounces warm light back in
        float open = 1.0 / (1.0 + 1.3 * vHollow);
        reflectedLight.indirectDiffuse *= mix(vec3(1.0, 0.72, 0.48), vec3(1.0), open) * mix(0.45, 1.0, open);`,
      );
  }

  update(x: number, z: number) {
    const cell = CELL * this.step;
    const ox = 2 * Math.floor(x / (2 * cell)) - N / 2;
    const oz = 2 * Math.floor(z / (2 * cell)) - N / 2;
    this.uniforms.uCenter.value.set(x, z);
    if (this.index > 0) {
      const holeX = Math.floor(x / cell) - 2 * Math.floor(x / (2 * cell));
      const holeZ = Math.floor(z / cell) - 2 * Math.floor(z / (2 * cell));
      this.mesh.geometry = this.rings[1 + holeX + 2 * holeZ];
    }
    if (ox === this.originX && oz === this.originZ) return;

    const covered = (i: number, origin: number) => i >= origin - MARGIN && i <= origin + N + MARGIN;
    for (let j = oz - MARGIN; j <= oz + N + MARGIN; j++) {
      const rowKept = covered(j, this.originZ);
      for (let i = ox - MARGIN; i <= ox + N + MARGIN; i++) {
        if (rowKept && covered(i, this.originX)) continue;
        const k = ((j & (TEX - 1)) * TEX + (i & (TEX - 1))) * 2;
        const delta = this.field.delta(i * this.step, j * this.step);
        this.data[k] = duneHeight(i * cell, j * cell) + delta;
        this.data[k + 1] = delta;
      }
    }
    this.originX = ox;
    this.originZ = oz;
    this.uniforms.uOrigin.value.set(ox, oz);
    this.texture.needsUpdate = true;
  }

  /** Refresh the edited area; the original height is recovered from what's already stored. */
  refresh(ix0: number, iz0: number, ix1: number, iz1: number) {
    const i0 = Math.max(Math.ceil(ix0 / this.step), this.originX - MARGIN);
    const i1 = Math.min(Math.floor(ix1 / this.step), this.originX + N + MARGIN);
    const j0 = Math.max(Math.ceil(iz0 / this.step), this.originZ - MARGIN);
    const j1 = Math.min(Math.floor(iz1 / this.step), this.originZ + N + MARGIN);
    if (!(i0 <= i1 && j0 <= j1)) return;
    for (let j = j0; j <= j1; j++) {
      for (let i = i0; i <= i1; i++) {
        const k = ((j & (TEX - 1)) * TEX + (i & (TEX - 1))) * 2;
        const delta = this.field.delta(i * this.step, j * this.step);
        this.data[k] += delta - this.data[k + 1];
        this.data[k + 1] = delta;
      }
    }
    this.texture.needsUpdate = true;
  }
}

export class Terrain extends THREE.Group {
  private levels: Level[] = [];

  constructor(field: SandField) {
    super();
    const points = new Float32Array((N + 1) * (N + 1) * 3);
    for (let z = 0, k = 0; z <= N; z++) {
      for (let x = 0; x <= N; x++, k += 3) {
        points[k] = x;
        points[k + 2] = z;
      }
    }
    const position = new THREE.BufferAttribute(points, 3);
    const q = N / 4;
    const rings = [
      ringGeometry(position),
      ringGeometry(position, { x: q, z: q }),
      ringGeometry(position, { x: q + 1, z: q }),
      ringGeometry(position, { x: q, z: q + 1 }),
      ringGeometry(position, { x: q + 1, z: q + 1 }),
    ];
    const grain = grainTexture();
    for (let i = 0; i < LEVELS; i++) {
      const level = new Level(i, field, rings, grain);
      this.levels.push(level);
      this.add(level.mesh);
    }
    field.onChange((...area) => {
      for (const level of this.levels) level.refresh(...area);
    });
  }

  update(x: number, z: number) {
    for (const level of this.levels) level.update(x, z);
  }
}
