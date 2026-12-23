//! The sand simulation: a small window around the player is simulated on the
//! GPU, a much larger area is remembered, and the shape near the player is
//! read back for walking, aiming and finds.

use std::cell::{Cell, RefCell};
use std::rc::Rc;

use awsm_renderer::core::buffers::BufferUsage;
use awsm_renderer::core::command::compute_pass::ComputePassEncoder;
use awsm_renderer::core::command::CommandEncoder;
use awsm_renderer::core::renderer::AwsmRendererWebGpu;
use awsm_renderer::profiling::GpuTimestamps;
use glam::{IVec2, Vec2};
use wasm_bindgen_futures::JsFuture;
use web_sys::{GpuBindGroup, GpuBuffer, GpuComputePipeline};

use crate::dunes::dune_height;
use crate::gpu::{begin_pass, buffer, fill, float, whole, OrJs, Program, Result, Slot, Words, DUNES_WGSL};

/// Metres per sand cell.
pub const CELL: f32 = 0.02;
/// Cells per side of the simulated window (9.6 m).
const SIM: i32 = 480;
/// Cells per side of the remembered area (41 m). A power of two.
pub const WORLD: i32 = 2048;
/// The windows move in jumps of this many cells.
const SIM_SNAP: i32 = 16;
const WORLD_SNAP: i32 = 128;

const MAX_OPS: usize = 64;
const OP_BYTES: usize = 32;
/// Sand comes to rest well within this many seconds.
const SETTLE_SECONDS: f32 = 4.0;
const MAX_STEPS: i32 = 16;

#[derive(Clone, Copy, Debug)]
pub enum OpKind {
    Scoop = 0,
    Deposit = 1,
    Dent = 2,
}

/// One change to the sand: a bowl taken away, or a mound added.
#[derive(Clone, Copy, Debug)]
pub struct Op {
    pub kind: OpKind,
    pub pos: Vec2,
    pub dir: Vec2,
    pub radius: f32,
    pub amount: f32,
}

/// How far the sand is above (+) or below (-) the untouched dunes.
#[derive(Default)]
struct Relief {
    order: u32,
    origin: IVec2,
    change: Vec<f32>,
}

struct Staging {
    buffer: GpuBuffer,
    free: Rc<Cell<bool>>,
}

struct Copy {
    slot: usize,
    origin: IVec2,
}

struct Pipelines {
    forget: GpuComputePipeline,
    load_base: GpuComputePipeline,
    load_sand: GpuComputePipeline,
    apply_ops: GpuComputePipeline,
    slide: GpuComputePipeline,
    slide_wide: GpuComputePipeline,
    store_sand: GpuComputePipeline,
}

pub struct Sand {
    gpu: AwsmRendererWebGpu,
    pipelines: Pipelines,
    /// The two directions of the double-buffered sand.
    binds: [GpuBindGroup; 2],
    uniforms: GpuBuffer,
    op_buffer: GpuBuffer,
    result: GpuBuffer,
    /// The remembered sand, which the terrain draws from.
    pub world: GpuBuffer,
    origin: IVec2,
    pub world_origin: IVec2,
    started: bool,
    ops: Vec<Op>,
    settling: f32,
    owed_steps: f32,
    pub steps_per_second: f32,
    staging: Vec<Staging>,
    copy: Option<Copy>,
    /// The latest result has not been read back yet.
    stale: bool,
    copies: u32,
    relief: Rc<RefCell<Relief>>,
}

/// What changed this frame, for the terrain.
pub struct Moved {
    pub sand: bool,
    pub settled: bool,
}

impl Sand {
    pub async fn new(gpu: &AwsmRendererWebGpu) -> Result<Self> {
        let source = format!("{DUNES_WGSL}\n{}", sim_wgsl());
        let slots = vec![
            Slot::Uniform,
            Slot::Write,
            Slot::Write,
            Slot::Write,
            Slot::Write,
            Slot::Read,
            Slot::Write,
        ];
        let entries = [
            "forget", "load_base", "load_sand", "apply_ops", "slide", "slide_wide", "store_sand",
        ];
        let (program, pipelines) = Program::new(gpu, "Sand", &source, slots, entries).await?;
        let [forget, load_base, load_sand, apply_ops, slide, slide_wide, store_sand] = pipelines;

        let cells = (SIM * SIM) as usize;
        let storage = || BufferUsage::new().with_storage();
        let make = |label, size, usage| buffer(gpu, label, size, usage).or_js(label);
        let uniforms = make("Sand uniforms", 32, BufferUsage::new().with_uniform().with_copy_dst())?;
        let world = make("Sand world", (WORLD * WORLD) as usize * 4, storage())?;
        let a = make("Sand A", cells * 8, storage())?;
        let b = make("Sand B", cells * 8, storage())?;
        let base = make("Sand base", cells * 8, storage())?;
        let op_buffer = make("Sand ops", MAX_OPS * OP_BYTES, storage().with_copy_dst())?;
        let result = make("Sand result", cells * 4, storage().with_copy_src())?;
        let bind = |front, back| {
            program.bind(vec![
                whole(&uniforms),
                whole(&world),
                whole(front),
                whole(back),
                whole(&base),
                whole(&op_buffer),
                whole(&result),
            ])
        };
        let binds = [bind(&a, &b), bind(&b, &a)];
        let staging = (0..3)
            .map(|_| {
                Ok(Staging {
                    buffer: make(
                        "Sand readback",
                        cells * 4,
                        BufferUsage::new().with_map_read().with_copy_dst(),
                    )?,
                    free: Rc::new(Cell::new(true)),
                })
            })
            .collect::<Result<Vec<_>>>()?;

        Ok(Self {
            gpu: gpu.clone(),
            pipelines: Pipelines {
                forget,
                load_base,
                load_sand,
                apply_ops,
                slide,
                slide_wide,
                store_sand,
            },
            binds,
            uniforms,
            op_buffer,
            result,
            world,
            origin: IVec2::ZERO,
            world_origin: IVec2::ZERO,
            started: false,
            ops: Vec::new(),
            settling: 0.0,
            owed_steps: 0.0,
            steps_per_second: 480.0,
            staging,
            copy: None,
            stale: false,
            copies: 0,
            relief: Rc::default(),
        })
    }

    /// Queues a change to the sand; it happens in the next [`Self::update`].
    pub fn push(&mut self, op: Op) {
        self.ops.push(op);
    }

    /// Counts up whenever newer sand has been read back.
    pub fn version(&self) -> u32 {
        self.relief.borrow().order
    }

    /// Height above (+) or below (-) the untouched dunes, or `None` too far
    /// from the player to know.
    pub fn change(&self, p: Vec2) -> Option<f32> {
        let relief = self.relief.borrow();
        let q = p / CELL - relief.origin.as_vec2();
        let c = q.floor();
        let f = q - c;
        let (x, y) = (c.x as i32, c.y as i32);
        if relief.change.is_empty() || x < 0 || y < 0 || x >= SIM - 1 || y >= SIM - 1 {
            return None;
        }
        let at = |x: i32, y: i32| relief.change[(y * SIM + x) as usize];
        let top = at(x, y) + (at(x + 1, y) - at(x, y)) * f.x;
        let bottom = at(x, y + 1) + (at(x + 1, y + 1) - at(x, y + 1)) * f.x;
        Some(top + (bottom - top) * f.y)
    }

    pub fn height(&self, p: Vec2) -> f32 {
        dune_height(p) + self.change(p).unwrap_or(0.0)
    }

    /// Records this frame's simulation.
    pub fn update(
        &mut self,
        encoder: &CommandEncoder,
        timing: Option<&GpuTimestamps>,
        center: Vec2,
        dt: f32,
    ) -> Result<Moved> {
        let cell = (center / CELL).floor().as_ivec2();
        let snap = |size: i32, by: i32| {
            IVec2::new(cell.x.div_euclid(by), cell.y.div_euclid(by)) * by - size / 2
        };
        let origin = snap(SIM, SIM_SNAP);
        let world_origin = snap(WORLD, WORLD_SNAP);
        let old_world_origin = self.world_origin;
        let world_moved = self.started && world_origin != old_world_origin;
        let moved = !self.started || origin != self.origin;
        self.started = true;
        self.origin = origin;
        self.world_origin = world_origin;

        let batch: Vec<Op> = self.ops.drain(..self.ops.len().min(MAX_OPS)).collect();
        if !batch.is_empty() {
            self.settling = SETTLE_SECONDS;
        }
        let active = self.settling > 0.0;
        self.settling = (self.settling - dt).max(0.0);
        let settled = active && self.settling == 0.0;

        let mut steps = 0;
        if active {
            self.owed_steps += dt * self.steps_per_second;
            // An even number, so the result ends up in the first buffer
            steps = (self.owed_steps as i32 / 2 * 2).min(MAX_STEPS);
            self.owed_steps = (self.owed_steps - steps as f32).min(2.0);
        }

        if world_moved || moved || active {
            let words = Words::default()
                .ivec2(origin)
                .ivec2(world_origin)
                .ivec2(old_world_origin)
                .u32(batch.len() as u32)
                .u32(0);
            self.gpu
                .write_buffer(&self.uniforms, None, words.bytes(), None, None)
                .or_js("sand uniforms")?;
            if !batch.is_empty() {
                let corner = origin.as_vec2() * CELL;
                let words = batch.iter().fold(Words::default(), |words, op| {
                    words
                        .vec2(op.pos - corner)
                        .vec2(op.dir)
                        .f32(op.radius)
                        .f32(op.amount)
                        .u32(op.kind as u32)
                        .u32(0)
                });
                self.gpu
                    .write_buffer(&self.op_buffer, None, words.bytes(), None, None)
                    .or_js("sand ops")?;
            }

            let pass = begin_pass(encoder, timing, "Sand");
            let run = |pipeline: &GpuComputePipeline, side: usize, groups: i32| -> Result<()> {
                dispatch(&pass, pipeline, &self.binds[side], groups as u32)
            };
            if world_moved {
                run(&self.pipelines.forget, 0, WORLD / 16)?;
            }
            if moved {
                run(&self.pipelines.load_base, 0, SIM / 8)?;
            }
            run(&self.pipelines.load_sand, 0, SIM / 8)?;
            if !batch.is_empty() {
                run(&self.pipelines.apply_ops, 0, SIM / 8)?;
            }
            for step in 0..steps {
                let pipelines = [&self.pipelines.slide, &self.pipelines.slide_wide];
                let side = step as usize % 2;
                run(pipelines[side], side, SIM / 8)?;
            }
            run(&self.pipelines.store_sand, 0, SIM / 8)?;
            pass.end();
            self.stale = true;
        }

        if self.stale {
            if let Some(slot) = self.staging.iter().position(|s| s.free.get()) {
                let staging = &self.staging[slot];
                staging.free.set(false);
                encoder
                    .copy_buffer_to_buffer(
                        &self.result,
                        0,
                        &staging.buffer,
                        0,
                        (SIM * SIM * 4) as u32,
                    )
                    .or_js("sand readback")?;
                self.copy = Some(Copy { slot, origin });
                self.stale = false;
            }
        }
        Ok(Moved { sand: active || world_moved, settled })
    }

    /// Fetches the copy recorded by [`Self::update`], once it was submitted.
    pub fn submitted(&mut self) {
        let Some(copy) = self.copy.take() else {
            return;
        };
        self.copies += 1;
        let order = self.copies;
        let staging = &self.staging[copy.slot];
        let (buffer, free) = (staging.buffer.clone(), staging.free.clone());
        let relief = self.relief.clone();
        const MAP_READ: u32 = 1;
        let mapped = buffer.map_async(MAP_READ);
        wasm_bindgen_futures::spawn_local(async move {
            match JsFuture::from(mapped).await {
                Ok(_) => {
                    if let Ok(range) = buffer.get_mapped_range() {
                        let mut relief = relief.borrow_mut();
                        if order > relief.order {
                            let values = js_sys::Float32Array::new(&range);
                            relief.change.resize(values.length() as usize, 0.0);
                            values.copy_to(&mut relief.change);
                            relief.origin = copy.origin;
                            relief.order = order;
                        }
                    }
                    buffer.unmap();
                }
                Err(err) => tracing::warn!("sand readback: {err:?}"),
            }
            free.set(true);
        });
    }
}

pub fn dispatch(
    pass: &ComputePassEncoder,
    pipeline: &GpuComputePipeline,
    bind: &GpuBindGroup,
    groups: u32,
) -> Result<()> {
    pass.set_pipeline(pipeline);
    pass.set_bind_group(0, bind, None).or_js("bind group")?;
    pass.dispatch_workgroups(groups, Some(groups), None);
    Ok(())
}

fn sim_wgsl() -> String {
    fill(
        include_str!("shaders/sim.wgsl"),
        &[
            ("CELL", float(CELL)),
            ("SIM", SIM.to_string()),
            ("WORLD_MASK", (WORLD - 1).to_string()),
        ],
    )
}

#[cfg(test)]
mod tests {
    #[test]
    fn the_simulation_shader_is_valid() {
        crate::tests::validate(&format!("{}\n{}", super::DUNES_WGSL, super::sim_wgsl()));
    }
}
