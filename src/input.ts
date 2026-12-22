/** Keyboard, mouse and touch, reduced to one set of intentions for the game to read. */
export class Input {
  /** Strafe right (+) / left (-) and forward (+) / back (-), length at most 1. */
  move = { x: 0, y: 0 };
  run = false;
  jump = false;
  digging = false;
  onSelectTool?: (index: number) => void;
  onCycleTool?: (step: number) => void;

  private keys = new Set<string>();
  private stick = { x: 0, y: 0 };
  private look = { x: 0, y: 0 };
  private stickPointer?: number;
  private lookPointer?: number;
  private last = { x: 0, y: 0 };
  private wheelAt = 0;

  constructor(
    private canvas: HTMLCanvasElement,
    private stickEl: HTMLElement,
    digButton: HTMLElement,
  ) {
    window.addEventListener("keydown", (e) => {
      if (e.repeat || e.ctrlKey || e.metaKey || e.altKey) return;
      this.keys.add(e.code);
      const digit = /^(?:Digit|Numpad)([1-9])$/.exec(e.code);
      if (digit) this.onSelectTool?.(Number(digit[1]) - 1);
      if (e.code === "Space") e.preventDefault();
    });
    window.addEventListener("keyup", (e) => this.keys.delete(e.code));
    window.addEventListener("blur", () => this.release());
    document.addEventListener("pointerlockchange", () => {
      if (!this.locked) this.release();
    });

    document.addEventListener("mousemove", (e) => {
      if (this.locked) this.addLook(e.movementX, e.movementY, 0.0022);
    });
    document.addEventListener("mousedown", (e) => {
      if (this.locked && e.button === 0) this.digging = true;
    });
    document.addEventListener("mouseup", (e) => {
      if (e.button === 0) this.digging = false;
    });
    document.addEventListener("wheel", (e) => {
      // Trackpads send a stream of events per swipe; treat it as one step
      if (!this.locked || e.timeStamp - this.wheelAt < 180 || e.deltaY === 0) return;
      this.wheelAt = e.timeStamp;
      this.onCycleTool?.(Math.sign(e.deltaY));
    }, { passive: true });

    canvas.addEventListener("pointerdown", (e) => this.pointerDown(e));
    canvas.addEventListener("pointermove", (e) => this.pointerMove(e));
    canvas.addEventListener("pointerup", (e) => this.pointerUp(e));
    canvas.addEventListener("pointercancel", (e) => this.pointerUp(e));

    digButton.addEventListener("pointerdown", (e) => {
      digButton.setPointerCapture(e.pointerId);
      this.digging = true;
    });
    for (const type of ["pointerup", "pointercancel"]) {
      digButton.addEventListener(type, () => (this.digging = false));
    }
    window.addEventListener("contextmenu", (e) => e.preventDefault());
  }

  get locked() {
    return document.pointerLockElement === this.canvas;
  }

  lock() {
    // Browsers briefly refuse to re-lock after Escape; the next click works
    Promise.resolve(this.canvas.requestPointerLock()).catch(() => {});
  }

  takeLook() {
    const look = { ...this.look };
    this.look.x = this.look.y = 0;
    return look;
  }

  update() {
    const key = (...codes: string[]) => (codes.some((c) => this.keys.has(c)) ? 1 : 0);
    let x = this.stick.x + key("KeyD", "ArrowRight") - key("KeyA", "ArrowLeft");
    let y = this.stick.y + key("KeyW", "ArrowUp") - key("KeyS", "ArrowDown");
    const length = Math.max(1, Math.hypot(x, y));
    x /= length;
    y /= length;
    this.move = { x, y };
    this.run = key("ShiftLeft", "ShiftRight") === 1 || Math.hypot(this.stick.x, this.stick.y) > 0.97;
    this.jump = key("Space") === 1;
  }

  private release() {
    this.keys.clear();
    this.digging = false;
  }

  private addLook(dx: number, dy: number, scale: number) {
    this.look.x += dx * scale;
    this.look.y += dy * scale;
  }

  private pointerDown(e: PointerEvent) {
    if (e.pointerType === "mouse") {
      if (!this.locked) this.lock();
      return;
    }
    this.canvas.setPointerCapture(e.pointerId);
    if (e.clientX < window.innerWidth * 0.45 && this.stickPointer === undefined) {
      this.stickPointer = e.pointerId;
      this.stickEl.style.left = `${e.clientX}px`;
      this.stickEl.style.top = `${e.clientY}px`;
      this.stickEl.classList.add("active");
      this.stickStart = { x: e.clientX, y: e.clientY };
    } else if (this.lookPointer === undefined) {
      this.lookPointer = e.pointerId;
      this.last = { x: e.clientX, y: e.clientY };
    }
  }

  private stickStart = { x: 0, y: 0 };

  private pointerMove(e: PointerEvent) {
    if (e.pointerId === this.stickPointer) {
      const reach = 52;
      let dx = (e.clientX - this.stickStart.x) / reach;
      let dy = (e.clientY - this.stickStart.y) / reach;
      const length = Math.max(1, Math.hypot(dx, dy));
      dx /= length;
      dy /= length;
      this.stick = { x: dx, y: -dy };
      this.stickEl.style.setProperty("--x", `${dx * reach}px`);
      this.stickEl.style.setProperty("--y", `${dy * reach}px`);
    } else if (e.pointerId === this.lookPointer) {
      this.addLook(e.clientX - this.last.x, e.clientY - this.last.y, 0.005);
      this.last = { x: e.clientX, y: e.clientY };
    }
  }

  private pointerUp(e: PointerEvent) {
    if (e.pointerId === this.stickPointer) {
      this.stickPointer = undefined;
      this.stick = { x: 0, y: 0 };
      this.stickEl.classList.remove("active");
      this.stickEl.style.setProperty("--x", "0px");
      this.stickEl.style.setProperty("--y", "0px");
    } else if (e.pointerId === this.lookPointer) {
      this.lookPointer = undefined;
    }
  }
}
