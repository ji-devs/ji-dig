import { ARTIFACTS, type Artifact } from "./artifacts";
import { TOOLS } from "./tools";

const CARD_SECONDS = 14;

function element(tag: string, className: string, parent: HTMLElement, text = "") {
  const node = document.createElement(tag);
  node.className = className;
  node.textContent = text;
  parent.append(node);
  return node;
}

export class Hud {
  readonly stick: HTMLElement;
  readonly digButton: HTMLElement;
  readonly touch = window.matchMedia("(pointer: coarse)").matches;
  onStart?: () => void;
  onSelectTool?: (index: number) => void;

  private root = element("div", "hud", document.body);
  private buttons: HTMLElement[] = [];
  private count: HTMLElement;
  private hint: HTMLElement;
  private card: HTMLElement;
  private start: HTMLElement;
  private queue: { artifact: Artifact; isNew: boolean }[] = [];
  private cardTimer?: number;

  constructor() {
    this.root.classList.toggle("touch", this.touch);
    element("div", "crosshair", this.root);
    this.count = element("div", "count", this.root);
    this.hint = element("div", "hint", this.root);
    this.setCount(0);

    this.stick = element("div", "stick", this.root);
    element("div", "knob", this.stick);
    this.digButton = element("button", "dig", this.root, "Dig");

    const bar = element("div", "toolbar", this.root);
    TOOLS.forEach((tool, i) => {
      const button = element("button", "tool", bar);
      button.innerHTML = `<svg viewBox="0 0 24 24" aria-hidden="true"><path d="${tool.icon}"/></svg>`;
      element("span", "name", button, tool.name);
      if (!this.touch) element("kbd", "", button, String(i + 1));
      button.addEventListener("click", () => {
        button.blur();
        this.onSelectTool?.(i);
      });
      this.buttons.push(button);
    });

    this.card = element("div", "card", this.root);
    this.card.setAttribute("role", "status");
    this.card.addEventListener("click", () => this.nextCard());

    this.start = element("button", "start", document.body);
    element("h1", "", this.start, "JI Dig");
    element("p", "", this.start, "Broken pottery on the sand marks something buried below. Pick a tool and dig.");
    const keys = this.touch
      ? "Left thumb to walk · right thumb to look · hold Dig"
      : "WASD to walk · Shift to run · Space to jump · 1–3 for tools · hold the mouse button to dig · Esc to pause";
    element("p", "keys", this.start, keys);
    element("strong", "", this.start, this.touch ? "Tap to start" : "Click to start");
    this.start.addEventListener("click", () => this.onStart?.());
  }

  showStart(visible: boolean) {
    this.start.hidden = !visible;
  }

  setTool(index: number) {
    this.buttons.forEach((button, i) => {
      button.classList.toggle("selected", i === index);
      button.setAttribute("aria-pressed", String(i === index));
    });
    this.root.classList.toggle("holding", index >= 0);
    this.hint.hidden = index >= 0;
    this.hint.textContent = this.touch ? "Tap a tool to start digging" : "Press 1, 2 or 3 to take out a tool";
  }

  setCount(found: number) {
    this.count.textContent = `${found} of ${ARTIFACTS.length} found`;
  }

  announce(artifact: Artifact, isNew: boolean) {
    this.queue.push({ artifact, isNew });
    if (this.cardTimer === undefined) this.nextCard();
  }

  private nextCard() {
    window.clearTimeout(this.cardTimer);
    this.cardTimer = undefined;
    const next = this.queue.shift();
    this.card.classList.toggle("visible", next !== undefined);
    if (!next) return;
    this.card.replaceChildren();
    element("div", "label", this.card, next.isNew ? "You found" : "You found another");
    element("h2", "", this.card, next.artifact.name);
    element("div", "period", this.card, next.artifact.period);
    element("p", "", this.card, next.artifact.text);
    this.cardTimer = window.setTimeout(() => this.nextCard(), CARD_SECONDS * 1000);
  }
}
