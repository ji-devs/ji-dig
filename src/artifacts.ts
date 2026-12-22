import * as THREE from "three";
import { addHaze } from "./atmosphere";
import { hash2 } from "./noise";
import { duneHeight, type SandField } from "./sand-field";

export interface Artifact {
  name: string;
  period: string;
  text: string;
}

export const ARTIFACTS: Artifact[] = [
  {
    name: "Herodian oil lamp",
    period: "1st century BCE – 1st century CE",
    text: "A small clay lamp with a knife-trimmed nozzle. Filled with olive oil and fitted with a wick, it lit homes in the last generations of the Second Temple.",
  },
  {
    name: "Stamped royal jar handle",
    period: "Late 8th century BCE",
    text: "Its seal reads “lamelekh”, “belonging to the king”, in ancient Hebrew letters. Jars like this are linked to King Hezekiah of Judah.",
  },
  {
    name: "Yehud coin",
    period: "4th century BCE",
    text: "A tiny silver coin marked “Yehud”, the name of the province of Judah under the Persian Empire.",
  },
  {
    name: "Clay seal impression",
    period: "8th – 6th century BCE",
    text: "A bulla: a lump of clay that sealed a tied-up document. The papyrus has rotted away, but the owner’s seal is still pressed into the clay.",
  },
  {
    name: "Stone cup",
    period: "1st century BCE – 1st century CE",
    text: "Carved from soft chalk. Many Jews of the Second Temple period used stone vessels because, unlike pottery, stone does not become ritually impure.",
  },
  {
    name: "Shekel weight",
    period: "Late 8th – 7th century BCE",
    text: "A polished, dome-shaped limestone weight. Before coins, a shekel was a weight of about 11 grams, and merchants balanced silver against stones like this.",
  },
  {
    name: "Sling stone",
    period: "Iron Age",
    text: "A rounded stone about the size of a tennis ball, hurled from a leather sling. Many were found at Lachish, which the Assyrians besieged in 701 BCE.",
  },
  {
    name: "Tyrian shekel",
    period: "2nd century BCE – 1st century CE",
    text: "A heavy coin of high-quality silver, minted in Tyre. This was the coinage used to pay the yearly half-shekel to the Temple in Jerusalem.",
  },
  {
    name: "Coin of the Great Revolt",
    period: "67 – 68 CE",
    text: "A bronze coin struck by Jewish rebels against Rome. It shows a jar on one side, a vine leaf on the other, and the words “Freedom of Zion”.",
  },
  {
    name: "Ostracon",
    period: "Early 6th century BCE",
    text: "A broken piece of pottery reused as notepaper, with Hebrew writing in ink. Letters like this were found in the fortresses of Arad and Lachish.",
  },
];

interface Site {
  key: string;
  x: number;
  z: number;
  depth: number;
}

const SITE_GRID = 18;
const REACH = 2; // grid cells around the player that show surface clues
const SHERDS = 16;
const MAX_SHERDS = (REACH * 2 + 1) ** 2 * SHERDS;

/** Buried finds, hinted at by broken pottery lying on the sand above them. */
export class Artifacts {
  readonly sherds: THREE.InstancedMesh;
  readonly found: Artifact[] = [];
  onFound?: (artifact: Artifact, isNew: boolean) => void;

  private emptied = new Set<string>();
  private order: Artifact[];
  private digs = 0;
  private nearby: Site[] = [];
  private cell = "";
  private dirty = true;

  constructor(private field: SandField) {
    this.order = ARTIFACTS.map((a) => ({ a, r: Math.random() }))
      .sort((p, q) => p.r - q.r)
      .map((p) => p.a);

    // A flat, irregular chip
    const geometry = new THREE.CylinderGeometry(0.05, 0.055, 0.014, 5);
    const material = new THREE.MeshLambertMaterial({ color: 0xffffff, flatShading: true });
    material.onBeforeCompile = addHaze;
    this.sherds = new THREE.InstancedMesh(geometry, material, MAX_SHERDS);
    this.sherds.frustumCulled = false;
    this.sherds.castShadow = true;
    this.sherds.receiveShadow = true;

    field.onChange(() => (this.dirty = true));
  }

  private siteIn(cx: number, cz: number): Site | undefined {
    const key = `${cx},${cz}`;
    // One guaranteed find a few steps in front of the starting point
    if (cx === 0 && cz === -1) return { key, x: 1, z: -4.5, depth: 0.4 };
    if (hash2(cx, cz, 11) > 0.6) return undefined;
    return {
      key,
      x: (cx + 0.15 + 0.7 * hash2(cx, cz, 12)) * SITE_GRID,
      z: (cz + 0.15 + 0.7 * hash2(cx, cz, 13)) * SITE_GRID,
      depth: 0.35 + 0.45 * hash2(cx, cz, 14),
    };
  }

  update(x: number, z: number) {
    const cx = Math.floor(x / SITE_GRID);
    const cz = Math.floor(z / SITE_GRID);
    const cell = `${cx},${cz}`;
    if (cell !== this.cell) {
      this.cell = cell;
      this.nearby = [];
      for (let j = -REACH; j <= REACH; j++) {
        for (let i = -REACH; i <= REACH; i++) {
          const site = this.siteIn(cx + i, cz + j);
          if (site) this.nearby.push(site);
        }
      }
      this.dirty = true;
    }
    if (!this.dirty) return;
    this.dirty = false;
    this.checkUncovered();
    this.placeSherds();
  }

  /** Finds have some size: reaching any part of one is enough. */
  private isUncovered(site: Site) {
    for (let i = 0; i < 9; i++) {
      const r = i === 0 ? 0 : 0.28;
      const a = (i / 8) * Math.PI * 2;
      if (this.field.deltaAt(site.x + Math.cos(a) * r, site.z + Math.sin(a) * r) <= -site.depth) return true;
    }
    return false;
  }

  private checkUncovered() {
    for (const site of this.nearby) {
      if (this.emptied.has(site.key)) continue;
      if (!this.isUncovered(site)) continue;
      this.emptied.add(site.key);
      const artifact = this.order[this.digs % this.order.length];
      const isNew = this.digs < this.order.length;
      this.digs++;
      if (isNew) this.found.push(artifact);
      this.onFound?.(artifact, isNew);
    }
  }

  private placeSherds() {
    const matrix = new THREE.Matrix4();
    const position = new THREE.Vector3();
    const rotation = new THREE.Quaternion();
    const euler = new THREE.Euler();
    const scale = new THREE.Vector3();
    const color = new THREE.Color();
    let n = 0;
    for (const site of this.nearby) {
      const sx = Math.round(site.x * 100);
      const sz = Math.round(site.z * 100);
      for (let i = 0; i < SHERDS; i++) {
        const r = (k: number) => hash2(sx + i * 31, sz + k * 17, 21);
        const angle = r(0) * Math.PI * 2;
        const distance = 0.15 + 1.1 * r(1);
        const x = site.x + Math.cos(angle) * distance;
        const z = site.z + Math.sin(angle) * distance;
        position.set(x, duneHeight(x, z) + this.field.deltaAt(x, z) + 0.008, z);
        rotation.setFromEuler(euler.set((r(2) - 0.5) * 0.9, r(3) * 6.3, (r(4) - 0.5) * 0.9));
        const size = 0.6 + 1.1 * r(5);
        scale.set(size, 1, size * (0.55 + 0.45 * r(6)));
        this.sherds.setMatrixAt(n, matrix.compose(position, rotation, scale));
        this.sherds.setColorAt(n, color.setHSL(0.035 + 0.03 * r(7), 0.55, 0.24 + 0.12 * r(8)));
        n++;
      }
    }
    this.sherds.count = n;
    this.sherds.instanceMatrix.needsUpdate = true;
    if (this.sherds.instanceColor) this.sherds.instanceColor.needsUpdate = true;
  }
}
