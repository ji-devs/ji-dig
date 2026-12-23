//! The game worker: one frame loop that owns the renderer, the sand and the
//! player.

use std::cell::{Cell, RefCell};
use std::collections::VecDeque;
use std::rc::Rc;

use awsm_renderer::camera::CameraParams;
use awsm_renderer::core::renderer::{AwsmRendererWebGpuBuilder, DeviceRequestLimits};
use awsm_renderer::lights::{Light, LightKey};
use awsm_renderer::post_process::PostProcessing;
use awsm_renderer::shadows::light_shadow::{LightShadowParams, MeshShadowFlags};
use awsm_renderer::transforms::{Transform, TransformKey};
use awsm_renderer::web_global::{navigator_gpu, request_animation_frame};
use awsm_renderer::{AwsmRenderer, AwsmRendererBuilder};
use awsm_renderer_settings::{
    apply_anti_aliasing, apply_taa_scale, post_to_page, AaMode, SettingsToPage, SettingsToWorker,
};
use awsm_renderer_stats::{
    post_report, stats_logging, FrameInput, RendererTimings, StatsCollector, StatsConfig,
    StatsToWorker,
};
use glam::{EulerRot, Mat4, Quat, Vec2, Vec3};
use wasm_bindgen::prelude::*;
use web_sys::{DedicatedWorkerGlobalScope, MessageEvent, OffscreenCanvas};

use crate::birds::Birds;
use crate::dust::Dust;
use crate::finds::Finds;
use crate::gpu::{OrJs, Result};
use crate::grains::Grains;
use crate::materials::{sun_direction, Materials};
use crate::player::Player;
use crate::props;
use crate::protocol::{Controls, Sound, ToGame, ToPage};
use crate::rng::Rng;
use crate::sand::Sand;
use crate::terrain::Terrain;
use crate::tools::{Look, Toolbelt, World};

const FIELD_OF_VIEW: f32 = 1.2;
const SKY_RADIUS: f32 = 1500.0;
/// Longer frames than this slow the game down instead of making it jump.
const MAX_FRAME: f32 = 0.05;
const PHASES: [&str; 3] = ["game", "sand + terrain", "render (encode + submit)"];

/// Everything messages can change between frames.
#[derive(Default)]
struct Inbox {
    /// The page's latest controls with their frame times, newest last.
    controls: VecDeque<(f64, Controls)>,
    anti_aliasing: Option<AaMode>,
    taa_scale: Option<f32>,
    lite: Option<bool>,
}

pub fn start(payload: JsValue) -> Result<()> {
    let get = |key: &str| js_sys::Reflect::get(&payload, &JsValue::from_str(key));
    let canvas: OffscreenCanvas = get("canvas")?.unchecked_into();
    let mode = get("aa")?.as_string().and_then(|id| AaMode::from_id(&id)).unwrap_or(AaMode::Off);
    let lite = get("lite")?.is_truthy();
    wasm_bindgen_futures::spawn_local(async move {
        if let Err(err) = run(canvas, mode, lite).await {
            let message = err.as_string().unwrap_or_else(|| format!("{err:?}"));
            tracing::error!("{message}");
            post(&ToPage::Error { message });
        }
    });
    Ok(())
}

struct Game {
    renderer: AwsmRenderer,
    sand: Sand,
    terrain: Terrain,
    player: Player,
    tools: Toolbelt,
    grains: Grains,
    dust: Dust,
    birds: Birds,
    /// Sand landing lately, for its sound.
    patter: f32,
    finds: Finds,
    sun: LightKey,
    sky: TransformKey,
}

async fn run(canvas: OffscreenCanvas, mode: AaMode, lite: bool) -> Result<()> {
    let inbox = Rc::new(RefCell::new(Inbox::default()));
    let stats = Rc::new(RefCell::new(StatsCollector::new(StatsConfig {
        phases: PHASES.map(String::from).to_vec(),
        render_phase: Some(2),
        pacing_row: false,
        ..StatsConfig::default()
    })));
    listen(canvas.clone(), inbox.clone(), stats.clone());
    post_report(stats.borrow().placeholder());

    let gpu = navigator_gpu().ok_or("This browser has no WebGPU, which the game needs.")?;
    let gpu = AwsmRendererWebGpuBuilder::new_with_offscreen_canvas(gpu, canvas.clone())
        .with_device_request_limits(DeviceRequestLimits::max_all());
    progress("Starting the renderer…");
    let renderer = AwsmRendererBuilder::new(gpu)
        .with_anti_aliasing(mode.to_anti_aliasing())
        .with_post_processing(picture(lite))
        .with_logging(stats_logging())
        .build()
        .await
        .or_js("renderer")?;
    let game = Game::new(renderer, lite).await?;
    start_loop(canvas, game, inbox, stats)
}

impl Game {
    async fn new(mut renderer: AwsmRenderer, lite: bool) -> Result<Self> {
        progress("Raking the sand…");
        let mut rng = Rng::new((js_sys::Math::random() * u32::MAX as f64) as u32);
        let materials = Materials::new(&mut renderer)?;
        let mut sand = Sand::new(&renderer.gpu).await?;
        let mut terrain = Terrain::new(&mut renderer, &materials)?;
        let finds = Finds::new(&mut renderer, &materials, &mut rng)?;
        let grains = Grains::new(&mut renderer, &materials)?;
        let dust = Dust::new(&mut renderer, &materials)?;
        let birds = Birds::new(&mut renderer, &materials, &mut rng)?;
        let tools = Toolbelt::new(&mut renderer, &materials, rng)?;

        let sky = renderer.transforms.insert(sky_transform(Vec3::ZERO), None);
        let dome = renderer
            .add_raw_mesh(props::sky().mesh(), sky, materials.sky)
            .or_js("sky")?;
        renderer
            .set_mesh_shadow_flags(dome, MeshShadowFlags { cast: false, receive: false })
            .or_js("sky")?;

        let sun = renderer
            .insert_light(
                Light::Directional {
                    color: [1.0, 1.0, 1.0],
                    intensity: 1.0,
                    direction: (-sun_direction()).to_array(),
                    volumetric_intensity: 0.0,
                },
                Some(sun_shadow(lite)),
            )
            .or_js("sun")?;

        let mut last = String::new();
        renderer
            .commit_load(|stats| {
                if let Some(line) = stats.phase_label().filter(|line| *line != last) {
                    progress(&line);
                    last = line;
                }
            })
            .await
            .or_js("loading")?;
        terrain.prepare(&renderer, &sand).await?;
        sand.steps_per_second = steps_per_second(lite);
        let player = Player::new(&sand);
        Ok(Self { renderer, sand, terrain, player, tools, grains, dust, birds, patter: 0.0, finds, sun, sky })
    }

    /// Everything but the drawing itself.
    fn update(&mut self, dt: f32, controls: &Controls, aspect: f32) -> Result<()> {
        let mut sounds = Vec::new();
        self.player.update(dt, controls, self.tools.kneels(), &mut self.sand, &mut sounds);
        let rotation = Quat::from_euler(EulerRot::YXZ, controls.yaw, controls.pitch, 0.0);
        let look = Look { eye: self.player.eye(), rotation, yaw: controls.yaw, aspect };
        self.tools.update(
            &mut self.renderer,
            dt,
            controls,
            look,
            self.player.sway(),
            &mut World {
                sand: &mut self.sand,
                grains: &mut self.grains,
                dust: &mut self.dust,
                sounds: &mut sounds,
            },
        )?;
        self.grains.update(&mut self.renderer, dt, &mut self.sand)?;
        let rotation = rotation * self.tools.kick();
        self.dust.update(&mut self.renderer, dt, rotation)?;
        // One long patter per throw, not a sound per clump
        let landed = self.grains.take_landed();
        if landed > 0.0 && self.patter <= 0.0 {
            sounds.push((Sound::Land, (landed * 2500.0).sqrt().clamp(0.15, 1.0)));
            self.patter = 0.12;
        }
        self.patter -= dt;
        for (sound, power) in sounds {
            post(&ToPage::Sound { sound, power });
        }
        let ground = self.ground();
        self.birds.update(&mut self.renderer, dt, ground)?;
        for found in self.finds.update(&mut self.renderer, ground, &self.sand)? {
            post(&found);
        }
        self.renderer
            .transforms
            .set_local(self.sky, sky_transform(look.eye))
            .or_js("sky")?;

        // Upright phones would otherwise see a very narrow slice
        let height = if aspect < 1.0 { FIELD_OF_VIEW + (1.0 - aspect) * 0.35 } else { FIELD_OF_VIEW };
        let view = Mat4::from_rotation_translation(rotation, look.eye).inverse();
        self.renderer
            .set_camera(view, CameraParams::perspective(height, 0.05, SKY_RADIUS * 1.2))
            .or_js("camera")
    }

    fn ground(&self) -> Vec2 {
        Vec2::new(self.player.position.x, self.player.position.z)
    }

    /// Moves the sand and refreshes the ground's textures.
    fn compute(&mut self, dt: f32) -> Result<()> {
        let encoder = self.renderer.gpu.create_command_encoder(Some("Sand"));
        let center = self.ground();
        let moved = self.sand.update(&encoder, self.renderer.app_gpu_timing(), center, dt)?;
        let marker = self.tools.marker();
        self.terrain
            .update(&mut self.renderer, &encoder, &self.sand, &moved, center, marker)?;
        self.renderer.gpu.submit_commands(&encoder.finish());
        self.sand.submitted();
        Ok(())
    }

    fn draw(&mut self) -> Result<()> {
        self.renderer.update_transforms();
        self.renderer.render(None).or_js("render")
    }

    async fn set_lite(&mut self, lite: bool) -> Result<()> {
        self.sand.steps_per_second = steps_per_second(lite);
        self.renderer
            .set_light_shadow_params(self.sun, sun_shadow(lite))
            .or_js("sun")?;
        self.renderer.set_post_processing(picture(lite)).await.or_js("graphics")?;
        self.renderer.commit_load(|_| {}).await.or_js("graphics")?;
        Ok(())
    }
}

/// A soft glow around the sun and the brightest sand.
fn picture(lite: bool) -> PostProcessing {
    PostProcessing {
        bloom: !lite,
        bloom_threshold: 1.1,
        bloom_knee: 0.6,
        bloom_intensity: 0.16,
        ..Default::default()
    }
}

fn steps_per_second(lite: bool) -> f32 {
    if lite {
        240.0
    } else {
        480.0
    }
}

fn sun_shadow(lite: bool) -> LightShadowParams {
    LightShadowParams {
        cast: !lite,
        max_distance: 42.0,
        cascade_count: 3,
        cascade_split_lambda: 0.6,
        resolution: 2048,
        ..Default::default()
    }
}

fn sky_transform(eye: Vec3) -> Transform {
    Transform { translation: eye, rotation: Quat::IDENTITY, scale: Vec3::splat(SKY_RADIUS) }
}

type Frame = Rc<RefCell<Option<Closure<dyn FnMut(f64)>>>>;

fn schedule(frame: &Frame) {
    if let Some(callback) = frame.borrow().as_ref() {
        let _ = request_animation_frame(callback.as_ref().unchecked_ref());
    }
}

fn start_loop(
    canvas: OffscreenCanvas,
    game: Game,
    inbox: Rc<RefCell<Inbox>>,
    stats: Rc<RefCell<StatsCollector>>,
) -> Result<()> {
    let performance: web_sys::Performance =
        js_sys::Reflect::get(&js_sys::global(), &JsValue::from_str("performance"))?
            .unchecked_into();
    let origin = performance.time_origin();
    // Taken out while settings recompile shaders, which frames then sit out
    let cell = Rc::new(RefCell::new(Some(game)));
    let failed = Rc::new(Cell::new(false));
    let frame: Frame = Rc::default();
    let next = frame.clone();
    let mut last: Option<f64> = None;
    let mut period = 1000.0 / 60.0;
    let mut controls = Controls::default();
    let mut frames = 0u32;

    *frame.borrow_mut() = Some(Closure::new(move |now: f64| {
        if failed.get() {
            return;
        }
        schedule(&next);
        if reconfigure(&cell, &inbox) {
            last = None;
            return;
        }
        let mut slot = cell.borrow_mut();
        let Some(game) = slot.as_mut() else { return };
        let mut stats = stats.borrow_mut();
        let began = performance.now();
        stats.begin_renderer_frame(&mut game.renderer, began);

        let gap = last.map_or(period, |last| now - last);
        last = Some(now);
        if gap > 0.0 && gap < 100.0 {
            period += (gap - period) * 0.1;
        }
        {
            // The page's previous frame: certainly here by now, so every frame
            // gets exactly one frame's worth of mouse movement
            let mut inbox = inbox.borrow_mut();
            let cutoff = origin + now - 0.5 * period;
            while inbox.controls.front().is_some_and(|(t, _)| *t <= cutoff) {
                controls = inbox.controls.pop_front().map_or(controls, |(_, c)| c);
            }
            if let Some(scale) = inbox.taa_scale.take() {
                if let Err(err) = apply_taa_scale(&mut game.renderer, scale) {
                    tracing::warn!("{err}");
                }
            }
        }

        let dt = ((gap / 1000.0) as f32).clamp(0.0, MAX_FRAME);
        let aspect = canvas.width().max(1) as f32 / canvas.height().max(1) as f32;
        let mut result = game.update(dt, &controls, aspect);
        stats.lap(0, performance.now());
        result = result.and_then(|_| game.compute(dt));
        stats.lap(1, performance.now());
        result = result.and_then(|_| game.draw());
        stats.lap(2, performance.now());

        if let Err(err) = result {
            failed.set(true);
            let message = err.as_string().unwrap_or_else(|| format!("{err:?}"));
            tracing::error!("{message}");
            post(&ToPage::Error { message });
            return;
        }
        let input = FrameInput::new(now, performance.now() - began);
        if let Some(window) = stats.end_frame(input, &RendererTimings) {
            post_report(stats.report(&window, vec![]));
        }
        frames = frames.saturating_add(1);
        if frames == 4 {
            post(&ToPage::Ready);
            post_report(stats.mark_ready());
        }
    }));
    schedule(&frame);
    // The loop runs for as long as the page is open
    std::mem::forget(frame);
    Ok(())
}

/// Applies settings that need shaders to compile. True while that is going on.
fn reconfigure(cell: &Rc<RefCell<Option<Game>>>, inbox: &Rc<RefCell<Inbox>>) -> bool {
    let (mode, lite) = {
        let mut inbox = inbox.borrow_mut();
        if cell.borrow().is_none() {
            return true;
        }
        (inbox.anti_aliasing.take(), inbox.lite.take())
    };
    if mode.is_none() && lite.is_none() {
        return false;
    }
    let Some(mut game) = cell.borrow_mut().take() else {
        return true;
    };
    let cell = cell.clone();
    wasm_bindgen_futures::spawn_local(async move {
        if let Some(mode) = mode {
            let applied = apply_anti_aliasing(&mut game.renderer, mode, |event| {
                post_to_page(&SettingsToPage::from(event));
            });
            if let Err(message) = applied.await {
                tracing::error!("anti-aliasing: {message}");
            }
        }
        if let Some(lite) = lite {
            if let Err(err) = game.set_lite(lite).await {
                tracing::error!("graphics: {err:?}");
            }
        }
        *cell.borrow_mut() = Some(game);
    });
    true
}

fn scope() -> DedicatedWorkerGlobalScope {
    js_sys::global().unchecked_into()
}

fn listen(canvas: OffscreenCanvas, inbox: Rc<RefCell<Inbox>>, stats: Rc<RefCell<StatsCollector>>) {
    let on_message = Closure::<dyn FnMut(MessageEvent)>::new(move |event: MessageEvent| {
        let data = event.data();
        match SettingsToWorker::from_js(&data) {
            Some(Ok(SettingsToWorker::Resize { width, height })) => {
                if width > 0 && height > 0 {
                    canvas.set_width(width);
                    canvas.set_height(height);
                }
                return;
            }
            Some(Ok(SettingsToWorker::AntiAlias { mode })) => {
                let mut inbox = inbox.borrow_mut();
                inbox.anti_aliasing = Some(mode);
                // The new mode brings its own scale
                inbox.taa_scale = None;
                return;
            }
            Some(Ok(SettingsToWorker::TaaScale { scale })) => {
                inbox.borrow_mut().taa_scale = Some(scale);
                return;
            }
            Some(Err(err)) => return tracing::error!("settings message: {err}"),
            None => {}
        }
        match StatsToWorker::from_js(&data) {
            Some(Ok(message)) => return stats.borrow_mut().handle(message),
            Some(Err(err)) => return tracing::error!("stats message: {err}"),
            None => {}
        }
        match serde_wasm_bindgen::from_value(data) {
            Ok(ToGame::Controls { t, controls }) => {
                inbox.borrow_mut().controls.push_back((t, controls));
            }
            Ok(ToGame::Lite { on }) => inbox.borrow_mut().lite = Some(on),
            Err(err) => tracing::error!("message from the page: {err}"),
        }
    });
    scope().set_onmessage(Some(on_message.as_ref().unchecked_ref()));
    on_message.forget();
}

fn progress(message: &str) {
    post(&ToPage::Progress { message: message.to_string() });
}

fn post(message: &ToPage) {
    match serde_wasm_bindgen::to_value(message) {
        Ok(value) => {
            let _ = scope().post_message(&value);
        }
        Err(err) => tracing::error!("message to the page: {err}"),
    }
}
