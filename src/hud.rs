//! Everything drawn over the game with plain HTML.

use std::cell::{Cell, RefCell};
use std::collections::VecDeque;
use std::rc::Rc;

use wasm_bindgen::prelude::*;
use web_sys::{Document, Element, HtmlElement};

use crate::artifacts::ARTIFACTS;

const CARD_MS: i32 = 14_000;
const NOTICE_MS: i32 = 14_000;

const TOOLS: [(&str, &str); 3] = [
    ("Shovel", "M14 3l7 7-2 2-2.5-2.5-6 6L12 17c0 3-4 5-9 4 -1-5 1-9 4-9l1.500 1.500 6-6L12 5z"),
    ("Trowel", "M20 3l1 1-5 6 1 1-3 3L3 21l7-11 3-3 1 1z"),
    ("Brush", "M19 3l2 2-7 8-3-3zM10 11l3 3c0 4-4 7-10 7 3-2 3-4 3-6s2-4 4-4z"),
];

pub fn document() -> Document {
    web_sys::window().and_then(|w| w.document()).expect("a page has a document")
}

pub fn element(tag: &str, class: &str, parent: &Element, text: &str) -> HtmlElement {
    let node: HtmlElement = document().create_element(tag).expect("valid tag").unchecked_into();
    node.set_class_name(class);
    node.set_text_content(Some(text));
    let _ = parent.append_child(&node);
    node
}

/// Calls `f` for every `event` on `target`, for as long as the page is open.
pub fn on<E: JsCast + 'static>(
    target: &web_sys::EventTarget,
    event: &str,
    mut f: impl FnMut(E) + 'static,
) {
    let callback = Closure::<dyn FnMut(web_sys::Event)>::new(move |e: web_sys::Event| {
        f(e.unchecked_into());
    });
    let _ = target.add_event_listener_with_callback(event, callback.as_ref().unchecked_ref());
    callback.forget();
}

pub fn after(ms: i32, f: impl FnOnce() + 'static) {
    let callback = Closure::once_into_js(f);
    if let Some(window) = web_sys::window() {
        let _ = window
            .set_timeout_with_callback_and_timeout_and_arguments_0(callback.unchecked_ref(), ms);
    }
}

pub fn has_touch() -> bool {
    web_sys::window()
        .and_then(|w| w.match_media("(pointer: coarse)").ok().flatten())
        .is_some_and(|query| query.matches())
}

pub struct Hud {
    root: HtmlElement,
    pub touch: bool,
    pub stick: HtmlElement,
    pub dig: HtmlElement,
    pub start: HtmlElement,
    pub tools: Vec<HtmlElement>,
    count: HtmlElement,
    hint: HtmlElement,
    card: HtmlElement,
    waiting: RefCell<VecDeque<(usize, bool)>>,
    /// Which card is up, so an old timer can't close a newer one.
    showing: Cell<Option<u32>>,
    cards: Cell<u32>,
}

impl Hud {
    pub fn new(body: &Element) -> Rc<Self> {
        let touch = has_touch();
        let root = element("div", if touch { "hud touch" } else { "hud" }, body, "");
        element("div", "crosshair", &root, "");
        let count = element("div", "count", &root, "");
        let hint = element("div", "hint", &root, "");
        let stick = element("div", "stick", &root, "");
        element("div", "knob", &stick, "");
        let dig = element("button", "dig", &root, "Dig");

        let bar = element("div", "toolbar", &root, "");
        let tools = TOOLS
            .iter()
            .enumerate()
            .map(|(i, (name, icon))| {
                let button = element("button", "tool", &bar, "");
                button.set_inner_html(&format!(
                    r#"<svg viewBox="0 0 24 24" aria-hidden="true"><path d="{icon}"/></svg>"#
                ));
                element("span", "name", &button, name);
                if !touch {
                    element("kbd", "", &button, &(i + 1).to_string());
                }
                button
            })
            .collect();

        let card = element("div", "card", &root, "");
        let _ = card.set_attribute("role", "status");

        let start = element("button", "start", body, "");
        start.set_hidden(true);
        element("h1", "", &start, "JI Dig");
        element(
            "p",
            "",
            &start,
            "Broken pottery on the sand marks something buried below. Pick a tool and dig.",
        );
        let keys = if touch {
            "Left thumb to walk · right thumb to look · hold Dig"
        } else {
            "WASD to walk · Shift to run · Space to jump · 1–3 for tools · hold the mouse button to dig · Esc to pause"
        };
        element("p", "keys", &start, keys);
        element("strong", "", &start, if touch { "Tap to start" } else { "Click to start" });

        let hud = Rc::new(Self {
            root,
            touch,
            stick,
            dig,
            start,
            tools,
            count,
            hint,
            card,
            waiting: RefCell::default(),
            showing: Cell::new(None),
            cards: Cell::new(0),
        });
        hud.set_count(0);
        hud.set_tool(None);
        let this = hud.clone();
        on(&hud.card, "click", move |_: web_sys::Event| this.next_card());
        hud
    }

    pub fn set_tool(&self, selected: Option<usize>) {
        for (i, button) in self.tools.iter().enumerate() {
            let on = selected == Some(i);
            let _ = button.class_list().toggle_with_force("selected", on);
            let _ = button.set_attribute("aria-pressed", if on { "true" } else { "false" });
        }
        let _ = self.root.class_list().toggle_with_force("holding", selected.is_some());
        self.hint.set_hidden(selected.is_some());
        self.hint.set_text_content(Some(if self.touch {
            "Tap a tool to start digging"
        } else {
            "Press 1, 2 or 3 to take out a tool"
        }));
    }

    fn set_count(&self, found: usize) {
        self.count.set_text_content(Some(&format!("{found} of {} found", ARTIFACTS.len())));
    }

    pub fn found(self: &Rc<Self>, artifact: usize, is_new: bool, total: usize) {
        self.set_count(total);
        self.waiting.borrow_mut().push_back((artifact, is_new));
        if self.showing.get().is_none() {
            self.next_card();
        }
    }

    fn next_card(self: &Rc<Self>) {
        let next = self.waiting.borrow_mut().pop_front();
        let _ = self.card.class_list().toggle_with_force("visible", next.is_some());
        let Some((artifact, is_new)) = next else {
            self.showing.set(None);
            return;
        };
        let artifact = &ARTIFACTS[artifact];
        self.card.set_text_content(None);
        element("div", "label", &self.card, if is_new { "You found" } else { "You found another" });
        element("h2", "", &self.card, artifact.name);
        element("div", "period", &self.card, artifact.period);
        element("p", "", &self.card, artifact.text);

        let id = self.cards.get() + 1;
        self.cards.set(id);
        self.showing.set(Some(id));
        let this = self.clone();
        after(CARD_MS, move || {
            if this.showing.get() == Some(id) {
                this.next_card();
            }
        });
    }

    /// A line at the bottom with one button, gone after a while.
    pub fn notice(&self, text: &str, action: &str, f: impl FnOnce() + 'static) {
        let bar = element("div", "notice", &document().body().expect("body"), text);
        let button = element("button", "", &bar, action);
        let mut f = Some(f);
        let shown = bar.clone();
        on(&button, "click", move |_: web_sys::Event| {
            shown.remove();
            if let Some(f) = f.take() {
                f();
            }
        });
        after(NOTICE_MS, move || bar.remove());
    }
}
