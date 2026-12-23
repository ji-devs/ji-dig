//! The page: DOM, input, settings, and the worker that runs the game.

use std::cell::{Cell, RefCell};
use std::rc::Rc;

use awsm_renderer_settings::fullscreen::{self, FullscreenHooks};
use awsm_renderer_settings::{
    probe_gpu, AutoTuneHooks, GpuInfo, SettingsConfig, SettingsHooks, SettingsOptions,
    SettingsPanel, SettingsStore, SettingsToWorker, SettingsUi, TuneSummary,
};
use awsm_renderer_stats::{StatsHooks, StatsPanel, StatsToWorker};
use wasm_bindgen::prelude::*;
use web_sys::{Element, Event, HtmlCanvasElement, HtmlElement, HtmlSelectElement, MessageEvent, Worker};

use crate::audio::Audio;
use crate::bootstrap::spawn_worker;
use crate::hud::{after, document, element, on, Hud};
use crate::input::Input;
use crate::protocol::{Controls, ToGame, ToPage};

/// Other JI projects share this origin's storage, so every key gets a prefix.
const PREFIX: &str = "ji_dig_";
/// `full` or `lite`, when the player chose one.
const GRAPHICS: &str = "ji_dig_graphics";
/// `off` when the player turned the sound off.
const SOUND: &str = "ji_dig_sound";
/// Set once this device turned out too slow for full graphics.
const AUTO_LITE: &str = "ji_dig_graphics_auto_lite";

type WorkerRef = Rc<RefCell<Option<Worker>>>;

pub fn start() -> Result<(), JsValue> {
    let store = SettingsStore::new(PREFIX);
    if store.reset_if_asked() {
        remember(GRAPHICS, None);
        remember(SOUND, None);
        remember(AUTO_LITE, None);
    }
    let body: Element = document().body().ok_or("no body")?.into();
    let canvas: HtmlCanvasElement = document().create_element("canvas")?.unchecked_into();
    body.insert_before(&canvas, body.first_child().as_ref())?;
    let hud = Hud::new(&body);

    if !js_sys::Reflect::has(&web_sys::window().ok_or("no window")?.navigator(), &"gpu".into())? {
        fail("This game needs WebGPU, which this browser doesn't have. A current version of Chrome, Edge or Safari should work.");
        return Ok(());
    }
    wasm_bindgen_futures::spawn_local(async move {
        let gpu = probe_gpu().await;
        if let Err(err) = setup(&body, canvas, hud, store, gpu) {
            tracing::error!("{err:?}");
            fail(&err.as_string().unwrap_or_else(|| format!("{err:?}")));
        }
    });
    Ok(())
}

fn setup(
    body: &Element,
    canvas: HtmlCanvasElement,
    hud: Rc<Hud>,
    store: SettingsStore,
    gpu: GpuInfo,
) -> Result<(), JsValue> {
    let worker: WorkerRef = Rc::default();
    let send = {
        let worker = worker.clone();
        move |message: Result<JsValue, String>| match (message, worker.borrow().as_ref()) {
            (Ok(message), Some(worker)) => {
                let _ = worker.post_message(&message);
            }
            (Err(err), _) => tracing::error!("message to the game: {err}"),
            _ => {}
        }
    };
    let tell = {
        let send = send.clone();
        move |message: ToGame| {
            send(serde_wasm_bindgen::to_value(&message).map_err(|e| e.to_string()));
        }
    };

    let corner = element("div", "corner", body, "");
    let stats_button = element("button", "", &corner, "Stats");
    let settings_button = element("button", "", &corner, "Settings");
    let fullscreen_button = element("button", "", &corner, "Fullscreen");
    fullscreen::install(Some(&fullscreen_button), FullscreenHooks::default());

    let stats_box = element("div", "stats", body, "");
    let stats = StatsPanel::mount(
        PREFIX,
        &stats_box,
        Some(&stats_button),
        StatsHooks {
            post: Box::new({
                let send = send.clone();
                move |message: &StatsToWorker| send(message.to_js())
            }),
            on_help: None,
            page_part: "controls".to_string(),
            app_sections: None,
            section_rows: None,
            shown: None,
        },
    );
    let settings = SettingsPanel::new(
        body,
        &canvas,
        store,
        &SettingsOptions::new(&SettingsConfig::default(), Some(gpu)),
        SettingsUi {
            close_class: "close".into(),
            notice_text: "The picture is a little softer on touch devices, to keep the game \
                          smooth. You can change this in Settings."
                .into(),
            ..SettingsUi::default()
        },
        |line| tracing::info!("{line}"),
    );
    let (width, height) = settings.backing();
    canvas.set_width(width);
    canvas.set_height(height);

    let graphics = Graphics::load();
    let lite = Rc::new(Cell::new(graphics.lite));
    let (row, select) = graphics_row(lite.get());
    {
        let (tell, lite, select) = (tell.clone(), lite.clone(), select.clone());
        on(&select.clone(), "change", move |_: Event| {
            lite.set(select.value() == "lite");
            remember(GRAPHICS, Some(&select.value()));
            tell(ToGame::Lite { on: lite.get() });
        });
    }

    let audio = Rc::new(Audio::new(recall(SOUND).as_deref() != Some("off")));
    let options = [("on", "On"), ("off", "Off")];
    let (sound_row, sound) =
        choice_row("sound", "Sound", &options, recall(SOUND).as_deref().unwrap_or("on"));
    {
        let (audio, select) = (audio.clone(), sound.clone());
        on(&sound, "change", move |_: Event| {
            remember(SOUND, Some(&select.value()));
            audio.start();
            audio.set_on(select.value() == "on");
        });
    }

    let input = Input::new(&canvas, hud.clone());
    let ready = Rc::new(Cell::new(false));
    let playing = Rc::new(Cell::new(false));

    let payload = js_sys::Object::new();
    let offscreen = canvas.transfer_control_to_offscreen()?;
    for (key, value) in [
        ("canvas", offscreen.clone().into()),
        ("aa", settings.aa().id().into()),
        ("lite", lite.get().into()),
    ] {
        js_sys::Reflect::set(&payload, &key.into(), &value)?;
    }
    let on_message = {
        let (settings, stats, hud) = (settings.clone(), stats.clone(), hud.clone());
        let (ready, playing, audio) = (ready.clone(), playing.clone(), audio.clone());
        Closure::<dyn FnMut(MessageEvent)>::new(move |event: MessageEvent| {
            let data = event.data();
            if settings.handle_js(&data) {
                return;
            }
            if stats.handle_js(&data) {
                tune(&settings, &stats, playing.get());
                return;
            }
            match serde_wasm_bindgen::from_value(data.clone()) {
                Ok(ToPage::Progress { message }) => loading(&message),
                Ok(ToPage::Ready) => {
                    ready.set(true);
                    loaded();
                    hud.start.set_hidden(false);
                    settings.ready();
                    settings.tune_ready();
                }
                Ok(ToPage::Found { artifact, is_new, total }) => {
                    audio.chime();
                    hud.found(artifact, is_new, total);
                }
                Ok(ToPage::Sound { sound, power }) => audio.play(sound, power),
                Ok(ToPage::Error { message }) => fail(&message),
                // The worker's bootstrap script reports its own failures
                Err(_) => {
                    let message = js_sys::Reflect::get(&data, &"message".into()).ok();
                    if let Some(message) = message.and_then(|m| m.as_string()) {
                        fail(&message);
                    }
                }
            }
        })
    };
    let transfer = js_sys::Array::of1(&offscreen);
    let game = spawn_worker(&payload, &transfer, on_message.as_ref().unchecked_ref())?;
    on_message.forget();
    *worker.borrow_mut() = Some(game);

    settings.start(
        &canvas,
        SettingsHooks {
            on_resize: Box::new({
                let send = send.clone();
                move |width, height| send(SettingsToWorker::Resize { width, height }.to_js())
            }),
            on_anti_alias: Box::new({
                let send = send.clone();
                move |mode| send(SettingsToWorker::AntiAlias { mode }.to_js())
            }),
            open_button: Some(settings_button.into()),
            extra_rows: vec![row, sound_row],
        },
    );
    settings.auto_tune(AutoTuneHooks {
        post_taa_scale: Box::new({
            let send = send.clone();
            move |scale| send(SettingsToWorker::TaaScale { scale }.to_js())
        }),
        log: Some(Box::new(|line: &str| tracing::info!("{line}"))),
        on_advice: None,
        // Every resolution lever is at its lowest: lighter graphics are next
        on_struggling: (!lite.get() && !graphics.chosen).then(|| {
            let (tell, hud, lite) = (tell.clone(), hud.clone(), lite.clone());
            Box::new(move |_| {
                if lite.replace(true) {
                    return;
                }
                remember(AUTO_LITE, Some("1"));
                select.set_value("lite");
                tell(ToGame::Lite { on: true });
                let (tell, lite, select) = (tell.clone(), lite.clone(), select.clone());
                hud.notice(
                    "Graphics lowered to Lite to keep the game smooth on this device.",
                    "Use Full",
                    move || {
                        lite.set(false);
                        remember(GRAPHICS, Some("full"));
                        select.set_value("full");
                        tell(ToGame::Lite { on: false });
                    },
                );
            }) as Box<dyn FnMut(_)>
        }),
    });

    install_start(&hud, &input, &ready, &playing, &audio);
    post_controls(input, playing, tell);
    Ok(())
}

/// The start screen, which is also the pause screen.
fn install_start(
    hud: &Rc<Hud>,
    input: &Rc<Input>,
    ready: &Rc<Cell<bool>>,
    playing: &Rc<Cell<bool>>,
    audio: &Rc<Audio>,
) {
    {
        let (this, input, playing) = (hud.clone(), input.clone(), playing.clone());
        let audio = audio.clone();
        on(&hud.start, "click", move |_: Event| {
            audio.start();
            if this.touch {
                playing.set(true);
                this.start.set_hidden(true);
            } else {
                input.lock();
            }
        });
    }
    {
        let audio = audio.clone();
        on(&document(), "visibilitychange", move |_: Event| {
            if document().hidden() {
                audio.pause();
            } else {
                audio.resume();
            }
        });
    }
    if hud.touch {
        return;
    }
    let (hud, input, ready, playing) = (hud.clone(), input.clone(), ready.clone(), playing.clone());
    on(&document(), "pointerlockchange", move |_: Event| {
        let locked = input.locked();
        playing.set(locked);
        hud.start.set_hidden(locked || !ready.get());
        if !locked {
            input.release();
        }
    });
}

/// Posts the controls once per page frame, stamped with that frame's time, so
/// the game can use exactly one frame of them per drawn frame.
fn post_controls(input: Rc<Input>, playing: Rc<Cell<bool>>, tell: impl Fn(ToGame) + 'static) {
    let window = web_sys::window().expect("window");
    let origin = window.performance().map_or(0.0, |p| p.time_origin());
    let frame: Rc<RefCell<Option<Closure<dyn FnMut(f64)>>>> = Rc::default();
    let next = frame.clone();
    let mut sent = None;
    let request = move |frame: &Option<Closure<dyn FnMut(f64)>>| {
        if let Some(callback) = frame {
            let _ = window.request_animation_frame(callback.as_ref().unchecked_ref());
        }
    };
    let again = request.clone();
    *frame.borrow_mut() = Some(Closure::new(move |t: f64| {
        again(&next.borrow());
        let mut controls = input.controls();
        if !playing.get() {
            controls = Controls { yaw: controls.yaw, pitch: controls.pitch, tool: controls.tool, ..Default::default() };
        }
        if sent != Some(controls) {
            sent = Some(controls);
            tell(ToGame::Controls { t: origin + t, controls });
        }
    }));
    request(&frame.borrow());
    std::mem::forget(frame);
}

/// Feeds the resolution tuner. Raising it shows for a moment, so while playing
/// it waits for a quiet spell; the start and pause screens are always fine.
fn tune(settings: &SettingsPanel, stats: &StatsPanel, playing: bool) {
    if let Some(report) = stats.last_report().filter(|r| r.status.is_none()) {
        let summary = TuneSummary {
            gpu_ms: report.summary.gpu_ms,
            fps: report.summary.fps,
            refresh_ms: report.summary.refresh_ms,
        };
        settings.tune_in(summary, (!playing).then_some(true), Some(awsm_renderer_settings::TuneContext::Play));
    }
}

struct Graphics {
    lite: bool,
    /// The player's own choice, or one in the URL: never overridden.
    chosen: bool,
}

impl Graphics {
    /// `?lite` or `?full` for this visit, else the stored choice, else what
    /// this device needed last time.
    fn load() -> Self {
        let query = web_sys::window().and_then(|w| w.location().search().ok()).unwrap_or_default();
        let asked = web_sys::UrlSearchParams::new_with_str(&query).ok();
        let has = |name: &str| asked.as_ref().is_some_and(|q| q.has(name));
        let choice = if has("lite") {
            Some("lite".to_string())
        } else if has("full") {
            Some("full".to_string())
        } else {
            recall(GRAPHICS)
        };
        match choice {
            Some(choice) => Self { lite: choice == "lite", chosen: true },
            None => Self { lite: recall(AUTO_LITE).is_some(), chosen: false },
        }
    }
}

fn graphics_row(lite: bool) -> (Element, HtmlSelectElement) {
    let options = [("full", "Full"), ("lite", "Lite (no shadows)")];
    choice_row("graphics", "Graphics", &options, if lite { "lite" } else { "full" })
}

fn choice_row(
    id: &str,
    label: &str,
    options: &[(&str, &str)],
    chosen: &str,
) -> (Element, HtmlSelectElement) {
    let row: Element = document().create_element("div").expect("div");
    row.set_class_name("settings-row");
    element("label", "settings-label", &row, label).set_attribute("for", id).ok();
    let select: HtmlSelectElement = element("select", "settings-select", &row, "").unchecked_into();
    select.set_id(id);
    for (value, text) in options {
        let _ = element("option", "", &select, text).set_attribute("value", value);
    }
    select.set_value(chosen);
    (row, select)
}

fn storage() -> Option<web_sys::Storage> {
    web_sys::window()?.local_storage().ok().flatten()
}

fn recall(key: &str) -> Option<String> {
    storage()?.get_item(key).ok().flatten()
}

fn remember(key: &str, value: Option<&str>) {
    if let Some(storage) = storage() {
        let _ = match value {
            Some(value) => storage.set_item(key, value),
            None => storage.remove_item(key),
        };
    }
}

fn loading(message: &str) {
    if let Some(line) = document().get_element_by_id("loading-line") {
        line.set_text_content(Some(message));
    }
}

fn loaded() {
    if let Some(screen) = document().get_element_by_id("loading") {
        let _ = screen.class_list().add_1("done");
        after(600, move || screen.remove());
    }
}

/// The game can't go on: say why, over everything else.
fn fail(message: &str) {
    if let Some(screen) = document().get_element_by_id("loading") {
        screen.remove();
    }
    if let Some(body) = document().body() {
        let screen: HtmlElement = element("div", "failed", &body, "");
        element("h1", "", &screen, "JI Dig can't run here");
        element("p", "", &screen, message);
    }
}
