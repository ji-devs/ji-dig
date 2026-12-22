import * as THREE from "three";
import { Artifacts } from "./artifacts";
import { atmosphereUniforms, createSky, SUN } from "./atmosphere";
import { Hud } from "./hud";
import { Input } from "./input";
import { Player } from "./player";
import { SandField } from "./sand-field";
import "./style.css";
import { Terrain } from "./terrain";
import { Toolbelt, TOOLS } from "./tools";

const hud = new Hud();
const renderer = new THREE.WebGLRenderer({ antialias: true, powerPreference: "high-performance" });
renderer.toneMapping = THREE.ACESFilmicToneMapping;
renderer.toneMappingExposure = 0.95;
renderer.shadowMap.enabled = true;
renderer.shadowMap.type = THREE.PCFShadowMap;
renderer.autoClear = false;
document.body.prepend(renderer.domElement);

const scene = new THREE.Scene();
const camera = new THREE.PerspectiveCamera(70, 1, 0.08, 1200);
const handCamera = new THREE.PerspectiveCamera(55, 1, 0.01, 5);

const field = new SandField();
const terrain = new Terrain(field);
const artifacts = new Artifacts(field);
const tools = new Toolbelt(camera, field, SUN);
const player = new Player(camera, field);
const input = new Input(renderer.domElement, hud.stick, hud.digButton);

const sun = new THREE.DirectionalLight(0xffdcae, 4.2);
const shadowReach = 13;
sun.castShadow = true;
sun.shadow.mapSize.setScalar(hud.touch ? 1024 : 2048);
sun.shadow.camera.left = sun.shadow.camera.bottom = -shadowReach;
sun.shadow.camera.right = sun.shadow.camera.top = shadowReach;
sun.shadow.camera.near = 1;
sun.shadow.camera.far = 80;
sun.shadow.bias = -0.0004;
sun.shadow.normalBias = 0.07;

scene.add(
  createSky(),
  terrain,
  artifacts.sherds,
  tools.ring,
  tools.grains,
  sun,
  sun.target,
  new THREE.HemisphereLight(0x9dbbe8, 0xc79a63, 1.35),
);

function selectTool(index: number) {
  tools.select(index);
  hud.setTool(tools.selected);
}
hud.setTool(-1);
hud.onSelectTool = selectTool;
input.onSelectTool = selectTool;
input.onCycleTool = (step) => {
  const next = (tools.selected + step + TOOLS.length) % TOOLS.length;
  if (next !== tools.selected) selectTool(next);
};
artifacts.onFound = (artifact, isNew) => {
  hud.setCount(artifacts.found.length);
  hud.announce(artifact, isNew);
};

hud.onStart = () => {
  if (hud.touch) hud.showStart(false);
  else input.lock();
};
document.addEventListener("pointerlockchange", () => {
  if (!hud.touch) hud.showStart(!input.locked);
});

let pixelRatio = Math.min(window.devicePixelRatio, hud.touch ? 1.5 : 2);

function resize() {
  const { innerWidth: width, innerHeight: height } = window;
  for (const c of [camera, handCamera]) {
    c.aspect = width / height;
    c.updateProjectionMatrix();
  }
  renderer.setPixelRatio(pixelRatio);
  renderer.setSize(width, height);
}
window.addEventListener("resize", resize);
resize();

/** Keep the shadow area on the player, moving in whole shadow pixels so edges don't crawl. */
const toLight = new THREE.Matrix4().lookAt(SUN, new THREE.Vector3(), new THREE.Vector3(0, 1, 0));
const fromLight = toLight.clone().invert();
function placeSun() {
  const texel = (shadowReach * 2) / sun.shadow.mapSize.x;
  const p = player.position.clone().applyMatrix4(fromLight);
  p.x = Math.round(p.x / texel) * texel;
  p.y = Math.round(p.y / texel) * texel;
  p.applyMatrix4(toLight);
  sun.target.position.copy(p);
  sun.position.copy(p).addScaledVector(SUN, 40);
}

/** Lower the resolution on devices that can't keep up. */
let slowTime = 0;
function adaptQuality(frame: number) {
  slowTime = Math.max(0, slowTime + (frame > 1 / 38 ? frame : -frame));
  if (slowTime < 1.5 || pixelRatio <= 0.75) return;
  slowTime = 0;
  pixelRatio = Math.max(0.75, pixelRatio * 0.8);
  resize();
}

const timer = new THREE.Timer();
timer.connect(document);

renderer.setAnimationLoop((now) => {
  timer.update(now);
  const frame = timer.getDelta();
  const dt = Math.min(frame, 0.05);
  atmosphereUniforms.uTime.value += dt;
  if (frame < 0.25) adaptQuality(frame);

  input.update();
  player.update(dt, input);
  tools.update(dt, input.digging, player.sway);
  field.update();
  artifacts.update(player.position.x, player.position.z);
  terrain.update(player.position.x, player.position.z);
  placeSun();

  renderer.clear();
  renderer.render(scene, camera);
  renderer.clearDepth();
  renderer.render(tools.handScene, handCamera);
});

if (import.meta.env.DEV) Object.assign(window, { game: { player, tools, field, artifacts, input, renderer } });
