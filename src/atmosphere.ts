import * as THREE from "three";

/** Direction towards the sun. */
export const SUN = new THREE.Vector3(-0.62, 0.44, -0.65).normalize();

export const atmosphereUniforms = {
  uSun: { value: SUN },
  uTime: { value: 0 },
};

/** Sky colour and distance haze. Both use the same function, so dunes melt into the horizon. */
export const atmosphereGlsl = /* glsl */ `
uniform vec3 uSun;
uniform float uTime;

vec3 skyColor(vec3 dir) {
  float up = max(dir.y, 0.0);
  vec3 c = mix(vec3(0.90, 0.69, 0.46), vec3(0.16, 0.36, 0.68), 1.0 - exp(-up * 3.6));
  float s = max(dot(dir, uSun), 0.0);
  return c + vec3(1.0, 0.62, 0.30) * (pow(s, 5.0) * 0.22 + pow(s, 48.0) * 0.4);
}

vec3 applyHaze(vec3 color, vec3 worldPos) {
  vec3 ray = worldPos - cameraPosition;
  float dist = length(ray);
  // Slow drifting banks of mist, thicker in the hollows
  float drift = sin(worldPos.x * 0.021 + uTime * 0.11) * sin(worldPos.z * 0.027 - uTime * 0.07);
  float low = exp(-max(worldPos.y, 0.0) * 0.12);
  float d = dist * 0.0052 * (0.95 + 0.12 * drift + 0.35 * low);
  return mix(skyColor(ray / dist), color, exp(-d * d));
}
`;

/** Adds the distance haze to a built-in material. */
export function addHaze(shader: { uniforms: Record<string, unknown>; vertexShader: string; fragmentShader: string }) {
  Object.assign(shader.uniforms, atmosphereUniforms);
  shader.vertexShader = shader.vertexShader
    .replace("#include <common>", "#include <common>\nvarying vec3 vWorld;")
    .replace(
      "#include <project_vertex>",
      `#include <project_vertex>
      vec4 hazeWorld = vec4(transformed, 1.0);
      #ifdef USE_INSTANCING
        hazeWorld = instanceMatrix * hazeWorld;
      #endif
      vWorld = (modelMatrix * hazeWorld).xyz;`,
    );
  shader.fragmentShader = shader.fragmentShader
    .replace("#include <common>", `#include <common>\nvarying vec3 vWorld;\n${atmosphereGlsl}`)
    .replace(
      "#include <opaque_fragment>",
      "#include <opaque_fragment>\ngl_FragColor.rgb = applyHaze(gl_FragColor.rgb, vWorld);",
    );
}

export function createSky(): THREE.Mesh {
  const material = new THREE.ShaderMaterial({
    side: THREE.BackSide,
    depthWrite: false,
    depthTest: false,
    uniforms: atmosphereUniforms,
    vertexShader: /* glsl */ `
      varying vec3 vDir;
      void main() {
        vDir = position;
        gl_Position = projectionMatrix * vec4(mat3(viewMatrix) * position, 1.0);
      }`,
    fragmentShader: /* glsl */ `
      ${atmosphereGlsl}
      varying vec3 vDir;
      void main() {
        vec3 dir = normalize(vDir);
        float s = max(dot(dir, uSun), 0.0);
        vec3 c = skyColor(dir) + vec3(6.0, 4.6, 3.0) * smoothstep(0.9994, 0.9998, s);
        gl_FragColor = vec4(c, 1.0);
        #include <tonemapping_fragment>
        #include <colorspace_fragment>
      }`,
  });
  const sky = new THREE.Mesh(new THREE.SphereGeometry(10, 32, 24), material);
  sky.frustumCulled = false;
  sky.renderOrder = -1;
  return sky;
}
