//! Small helpers for the game's own compute passes.

use std::borrow::Cow;

use awsm_renderer::core::bind_groups::{
    BindGroupDescriptor, BindGroupEntry, BindGroupLayoutDescriptor, BindGroupLayoutEntry,
    BindGroupLayoutResource, BindGroupResource, BufferBindingLayout, BufferBindingType,
};
use awsm_renderer::core::buffers::{BufferBinding, BufferDescriptor, BufferUsage};
use awsm_renderer::core::command::compute_pass::{ComputePassDescriptor, ComputePassEncoder};
use awsm_renderer::core::command::CommandEncoder;
use awsm_renderer::core::error::AwsmCoreError;
use awsm_renderer::core::pipeline::layout::{PipelineLayoutDescriptor, PipelineLayoutKind};
use awsm_renderer::core::pipeline::{ComputePipelineDescriptor, ProgrammableStage};
use awsm_renderer::core::renderer::AwsmRendererWebGpu;
use awsm_renderer::core::shaders::{ShaderModuleDescriptor, ShaderModuleExt};
use awsm_renderer::profiling::GpuTimestamps;
use wasm_bindgen::JsValue;
use web_sys::{GpuBindGroup, GpuBindGroupLayout, GpuBuffer, GpuComputePipeline};

pub type Result<T> = std::result::Result<T, JsValue>;

/// Turns any error into something the page can show.
pub trait OrJs<T> {
    fn or_js(self, what: &str) -> Result<T>;
}

impl<T, E: std::fmt::Display> OrJs<T> for std::result::Result<T, E> {
    fn or_js(self, what: &str) -> Result<T> {
        self.map_err(|e| JsValue::from_str(&format!("{what}: {e}")))
    }
}

pub const DUNES_WGSL: &str = include_str!("shaders/dunes.wgsl");

/// Fills in `{NAME}` constants, so Rust stays the one place they are defined.
pub fn fill(source: &str, constants: &[(&str, String)]) -> String {
    constants.iter().fold(source.to_string(), |text, (name, value)| {
        text.replace(&format!("{{{name}}}"), value)
    })
}

/// A number as WGSL sees it: always with a decimal point.
pub fn float(value: f32) -> String {
    format!("{value:?}")
}

pub enum Slot {
    Uniform,
    Read,
    Write,
    Other(BindGroupLayoutResource),
}

pub struct Program {
    gpu: AwsmRendererWebGpu,
    layout: GpuBindGroupLayout,
}

impl Program {
    /// Compiles one shader's entry points, all sharing one set of bindings.
    pub async fn new<const N: usize>(
        gpu: &AwsmRendererWebGpu,
        label: &str,
        source: &str,
        slots: Vec<Slot>,
        entries: [&str; N],
    ) -> Result<(Self, [GpuComputePipeline; N])> {
        let module =
            gpu.compile_shader(&ShaderModuleDescriptor::new(source, Some(label)).into());
        module.validate_shader().await.or_js(label)?;
        let buffer = |kind| {
            BindGroupLayoutResource::Buffer(BufferBindingLayout::new().with_binding_type(kind))
        };
        let slots = slots
            .into_iter()
            .enumerate()
            .map(|(i, slot)| {
                let resource = match slot {
                    Slot::Uniform => buffer(BufferBindingType::Uniform),
                    Slot::Read => buffer(BufferBindingType::ReadOnlyStorage),
                    Slot::Write => buffer(BufferBindingType::Storage),
                    Slot::Other(resource) => resource,
                };
                BindGroupLayoutEntry::new(i as u32, resource).with_visibility_compute()
            })
            .collect();
        let layout = gpu
            .create_bind_group_layout(
                &BindGroupLayoutDescriptor::new(Some(label)).with_entries(slots).into(),
            )
            .or_js(label)?;
        let pipeline_layout = gpu.create_pipeline_layout(
            &PipelineLayoutDescriptor::new(Some(label), vec![layout.clone()]).into(),
        );
        let mut pipelines = Vec::with_capacity(N);
        for entry in entries {
            let descriptor = ComputePipelineDescriptor::new(
                ProgrammableStage::new(&module, Some(entry)),
                PipelineLayoutKind::Custom(&pipeline_layout),
                Some(entry),
            );
            pipelines.push(gpu.create_compute_pipeline(&descriptor.into()).await.or_js(entry)?);
        }
        let pipelines = pipelines
            .try_into()
            .map_err(|_| JsValue::from_str("one pipeline per entry point"))?;
        Ok((Self { gpu: gpu.clone(), layout }, pipelines))
    }

    pub fn bind(&self, resources: Vec<BindGroupResource>) -> GpuBindGroup {
        let entries = resources
            .into_iter()
            .enumerate()
            .map(|(i, resource)| BindGroupEntry::new(i as u32, resource))
            .collect();
        self.gpu
            .create_bind_group(&BindGroupDescriptor::new(&self.layout, None, entries).into())
    }
}

/// Starts a compute pass that shows up under its own name in the GPU timings.
/// Only for passes submitted before this frame's `render()`.
pub fn begin_pass(
    encoder: &CommandEncoder,
    timing: Option<&GpuTimestamps>,
    name: &'static str,
) -> ComputePassEncoder {
    encoder.begin_compute_pass(Some(
        &ComputePassDescriptor::new(Some(name))
            .with_timestamp_writes_opt(timing.and_then(|timing| timing.writes_for_compute(name)))
            .into(),
    ))
}

pub fn whole(buffer: &GpuBuffer) -> BindGroupResource<'_> {
    BindGroupResource::Buffer(BufferBinding::new(buffer))
}

pub fn part(buffer: &GpuBuffer, offset: usize, size: usize) -> BindGroupResource<'_> {
    BindGroupResource::Buffer(BufferBinding::new(buffer).with_offset(offset).with_size(size))
}

pub fn view(view: &web_sys::GpuTextureView) -> BindGroupResource<'_> {
    BindGroupResource::TextureView(Cow::Borrowed(view))
}

pub fn buffer(
    gpu: &AwsmRendererWebGpu,
    label: &str,
    size: usize,
    usage: BufferUsage,
) -> std::result::Result<GpuBuffer, AwsmCoreError> {
    gpu.create_buffer(&BufferDescriptor::new(Some(label), size, usage).into())
}

/// Packs 32-bit values the way WGSL lays them out.
#[derive(Default)]
pub struct Words(Vec<u8>);

impl Words {
    pub fn f32(mut self, value: f32) -> Self {
        self.0.extend(value.to_le_bytes());
        self
    }

    pub fn u32(mut self, value: u32) -> Self {
        self.0.extend(value.to_le_bytes());
        self
    }

    pub fn i32(self, value: i32) -> Self {
        self.u32(value as u32)
    }

    pub fn vec2(self, value: glam::Vec2) -> Self {
        self.f32(value.x).f32(value.y)
    }

    pub fn ivec2(self, value: glam::IVec2) -> Self {
        self.i32(value.x).i32(value.y)
    }

    pub fn bytes(&self) -> &[u8] {
        &self.0
    }
}
