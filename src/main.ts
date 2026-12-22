import * as THREE from "three";
import "./style.css";

const scene = new THREE.Scene();
scene.background = new THREE.Color(0xffffff);

const camera = new THREE.PerspectiveCamera(50, 1, 0.1, 100);
camera.position.z = 4;

const geometry = new THREE.BufferGeometry().setFromPoints([
  new THREE.Vector3(0, 1, 0),
  new THREE.Vector3(-1, -1, 0),
  new THREE.Vector3(1, -1, 0),
]);
const material = new THREE.MeshBasicMaterial({ color: 0x000000 });
scene.add(new THREE.Mesh(geometry, material));

const renderer = new THREE.WebGLRenderer({ antialias: true });
document.body.appendChild(renderer.domElement);

function resize() {
  camera.aspect = window.innerWidth / window.innerHeight;
  camera.updateProjectionMatrix();
  renderer.setPixelRatio(window.devicePixelRatio);
  renderer.setSize(window.innerWidth, window.innerHeight);
}

window.addEventListener("resize", resize);
resize();

renderer.setAnimationLoop(() => {
  renderer.render(scene, camera);
});
