//! Keyboard, mouse and touch, reduced to one set of intentions.

use std::cell::RefCell;
use std::collections::HashSet;
use std::rc::Rc;

use web_sys::{Event, HtmlCanvasElement, HtmlElement, KeyboardEvent, MouseEvent, PointerEvent, WheelEvent};

use crate::hud::{document, on, Hud};
use crate::protocol::Controls;

const MOUSE_SPEED: f32 = 0.0022;
const TOUCH_SPEED: f32 = 0.005;
const STICK_REACH: f32 = 52.0;
const TOOLS: i32 = 3;

struct Thumb {
    pointer: i32,
    x: f32,
    y: f32,
}

struct State {
    yaw: f32,
    pitch: f32,
    keys: HashSet<String>,
    stick: Option<Thumb>,
    push: (f32, f32),
    look: Option<Thumb>,
    dig: bool,
    tool: Option<usize>,
    wheel_at: f64,
}

pub struct Input {
    canvas: HtmlCanvasElement,
    hud: Rc<Hud>,
    state: RefCell<State>,
}

impl Input {
    pub fn new(canvas: &HtmlCanvasElement, hud: Rc<Hud>) -> Rc<Self> {
        let input = Rc::new(Self {
            canvas: canvas.clone(),
            hud,
            state: RefCell::new(State {
                yaw: 0.0,
                pitch: -0.08,
                keys: HashSet::new(),
                stick: None,
                push: (0.0, 0.0),
                look: None,
                dig: false,
                tool: None,
                wheel_at: 0.0,
            }),
        });
        input.listen();
        input
    }

    pub fn locked(&self) -> bool {
        document().pointer_lock_element().is_some_and(|e| e == *self.canvas.as_ref())
    }

    /// Browsers briefly refuse to lock again after Escape; the next click works.
    pub fn lock(&self) {
        self.canvas.request_pointer_lock();
    }

    /// Selecting the current tool again puts it away.
    pub fn select(&self, tool: usize) {
        let mut state = self.state.borrow_mut();
        state.tool = (state.tool != Some(tool)).then_some(tool);
        self.hud.set_tool(state.tool);
    }

    pub fn controls(&self) -> Controls {
        let state = self.state.borrow();
        let key = |codes: [&str; 2]| codes.iter().any(|c| state.keys.contains(*c)) as i32 as f32;
        let x = state.push.0 + key(["KeyD", "ArrowRight"]) - key(["KeyA", "ArrowLeft"]);
        let y = state.push.1 + key(["KeyW", "ArrowUp"]) - key(["KeyS", "ArrowDown"]);
        let length = x.hypot(y).max(1.0);
        Controls {
            yaw: state.yaw,
            pitch: state.pitch,
            move_x: x / length,
            move_y: y / length,
            run: key(["ShiftLeft", "ShiftRight"]) > 0.0 || state.push.0.hypot(state.push.1) > 0.97,
            jump: state.keys.contains("Space"),
            dig: state.dig,
            tool: state.tool,
        }
    }

    pub fn release(&self) {
        let mut state = self.state.borrow_mut();
        state.keys.clear();
        state.dig = false;
    }

    fn turn(&self, dx: f32, dy: f32) {
        let mut state = self.state.borrow_mut();
        state.yaw -= dx;
        state.pitch = (state.pitch - dy).clamp(-1.5, 1.45);
    }

    fn listen(self: &Rc<Self>) {
        let window = web_sys::window().expect("window");
        let document = document();

        let this = self.clone();
        on(&window, "keydown", move |e: KeyboardEvent| {
            if e.repeat() || e.ctrl_key() || e.meta_key() || e.alt_key() {
                return;
            }
            let code = e.code();
            let digit = code.strip_prefix("Digit").or(code.strip_prefix("Numpad"));
            if let Some(n) = digit.and_then(|d| d.parse::<usize>().ok()) {
                if (1..=TOOLS as usize).contains(&n) {
                    this.select(n - 1);
                }
            }
            if code == "Space" && this.locked() {
                e.prevent_default();
            }
            this.state.borrow_mut().keys.insert(code);
        });
        let this = self.clone();
        on(&window, "keyup", move |e: KeyboardEvent| {
            this.state.borrow_mut().keys.remove(&e.code());
        });
        let this = self.clone();
        on(&window, "blur", move |_: Event| this.release());

        let this = self.clone();
        on(&document, "mousemove", move |e: MouseEvent| {
            if this.locked() {
                let (dx, dy) = (e.movement_x() as f32, e.movement_y() as f32);
                this.turn(dx * MOUSE_SPEED, dy * MOUSE_SPEED);
            }
        });
        let this = self.clone();
        on(&document, "mousedown", move |e: MouseEvent| {
            if this.locked() && e.button() == 0 {
                this.state.borrow_mut().dig = true;
            }
        });
        let this = self.clone();
        on(&document, "mouseup", move |e: MouseEvent| {
            if e.button() == 0 {
                this.state.borrow_mut().dig = false;
            }
        });
        let this = self.clone();
        on(&document, "wheel", move |e: WheelEvent| {
            // Trackpads send a stream of events per swipe; treat it as one step
            let mut state = this.state.borrow_mut();
            if !this.locked() || e.delta_y() == 0.0 || e.time_stamp() - state.wheel_at < 180.0 {
                return;
            }
            state.wheel_at = e.time_stamp();
            let step = e.delta_y().signum() as i32;
            let from = state.tool.map_or(if step > 0 { -1 } else { 0 }, |t| t as i32);
            state.tool = Some((from + step).rem_euclid(TOOLS) as usize);
            this.hud.set_tool(state.tool);
        });

        for (i, button) in self.hud.tools.iter().enumerate() {
            let this = self.clone();
            let target = button.clone();
            on(button, "click", move |_: Event| {
                let _ = target.blur();
                this.select(i);
            });
        }
        self.listen_to_touch();
    }

    fn listen_to_touch(self: &Rc<Self>) {
        let this = self.clone();
        on(&self.canvas, "pointerdown", move |e: PointerEvent| {
            if e.pointer_type() == "mouse" {
                if !this.locked() {
                    this.lock();
                }
                return;
            }
            let _ = this.canvas.set_pointer_capture(e.pointer_id());
            let (x, y) = (e.client_x() as f32, e.client_y() as f32);
            let thumb = Thumb { pointer: e.pointer_id(), x, y };
            let mut state = this.state.borrow_mut();
            if x < this.canvas.client_width() as f32 * 0.45 && state.stick.is_none() {
                state.stick = Some(thumb);
                let style = this.hud.stick.style();
                let _ = style.set_property("left", &format!("{x}px"));
                let _ = style.set_property("top", &format!("{y}px"));
                let _ = this.hud.stick.class_list().add_1("active");
            } else if state.look.is_none() {
                state.look = Some(thumb);
            }
        });

        let this = self.clone();
        on(&self.canvas, "pointermove", move |e: PointerEvent| {
            let (x, y) = (e.client_x() as f32, e.client_y() as f32);
            let mut state = this.state.borrow_mut();
            if let Some(stick) = state.stick.as_ref().filter(|s| s.pointer == e.pointer_id()) {
                let (dx, dy) = ((x - stick.x) / STICK_REACH, (y - stick.y) / STICK_REACH);
                let length = dx.hypot(dy).max(1.0);
                state.push = (dx / length, -dy / length);
                this.move_knob(state.push);
            } else if let Some(look) = state.look.as_mut().filter(|s| s.pointer == e.pointer_id()) {
                let (dx, dy) = (x - look.x, y - look.y);
                (look.x, look.y) = (x, y);
                drop(state);
                this.turn(dx * TOUCH_SPEED, dy * TOUCH_SPEED);
            }
        });

        for kind in ["pointerup", "pointercancel"] {
            let this = self.clone();
            on(&self.canvas, kind, move |e: PointerEvent| {
                let mut state = this.state.borrow_mut();
                let is = |thumb: &Option<Thumb>| {
                    thumb.as_ref().is_some_and(|t| t.pointer == e.pointer_id())
                };
                if is(&state.stick) {
                    state.stick = None;
                    state.push = (0.0, 0.0);
                    this.move_knob(state.push);
                    let _ = this.hud.stick.class_list().remove_1("active");
                } else if is(&state.look) {
                    state.look = None;
                }
            });
            let this = self.clone();
            on(&self.hud.dig, kind, move |_: Event| this.state.borrow_mut().dig = false);
        }

        let this = self.clone();
        on(&self.hud.dig, "pointerdown", move |e: PointerEvent| {
            let dig: &HtmlElement = &this.hud.dig;
            let _ = dig.set_pointer_capture(e.pointer_id());
            this.state.borrow_mut().dig = true;
        });
    }

    fn move_knob(&self, (x, y): (f32, f32)) {
        let style = self.hud.stick.style();
        let _ = style.set_property("--x", &format!("{}px", x * STICK_REACH));
        let _ = style.set_property("--y", &format!("{}px", -y * STICK_REACH));
    }
}
