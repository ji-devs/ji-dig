//! The ground: square rings around the player, each with the same number of
//! cells but twice the size of the one inside it, so detail is where you look.
//! Compute passes fill each ring's textures with heights; a vertex hook lifts
//! the flat grid onto them.

use awsm_renderer::bounds::Aabb;
use awsm_renderer::core::bind_groups::{
    BindGroupLayoutResource, StorageTextureAccess, StorageTextureBindingLayout,
};
use awsm_renderer::core::buffers::BufferUsage;
use awsm_renderer::core::command::compute_pass::ComputePassEncoder;
use awsm_renderer::core::command::CommandEncoder;
use awsm_renderer::core::error::AwsmCoreError;
use awsm_renderer::core::sampler::{AddressMode, FilterMode, MipmapFilterMode};
use awsm_renderer::core::texture::{TextureFormat, TextureViewDescriptor, TextureViewDimension};
use awsm_renderer::meshes::MeshKey;
use awsm_renderer::raw_mesh::RawMeshData;
use awsm_renderer::shadows::light_shadow::MeshShadowFlags;
use awsm_renderer::textures::{SamplerCacheKey, TextureKey};
use awsm_renderer::transforms::{Transform, TransformKey};
use awsm_renderer::AwsmRenderer;
use glam::{IVec2, Quat, Vec2, Vec3};
use web_sys::{GpuBindGroup, GpuBuffer, GpuComputePipeline};

use crate::gpu::{begin_pass, buffer, fill, float, part, view, whole, OrJs, Program, Result, Slot, Words, DUNES_WGSL};
use crate::materials::Materials;
use crate::sand::{dispatch, Moved, Sand, CELL, WORLD};

/// Grid cells per side of a ring. A multiple of 4.
const GRID: i32 = 120;
/// Texels per side of a ring's textures: two per cell, plus a margin.
pub const TEX: i32 = 256;
const MARGIN: i32 = 8;
/// Where a ring has fully slid onto the next one's surface, in cells from the player.
pub const MORPH_END: f32 = (GRID / 2 - 2) as f32;
/// 6 m across for the first ring, about 1.5 km for the last.
const LEVELS: usize = 9;
const FIRST_CELL: f32 = CELL * 2.0;
/// No ground is lower or higher than this, dug or heaped, in metres.
const LOWEST: f32 = -6.0;
const HIGHEST: f32 = 20.0;
/// Rings near enough to show moving sand; the others catch up once it rests.
const LIVE_LEVELS: usize = 3;
const SHADOW_LEVELS: usize = 5;

/// Uniform buffer offsets have to be multiples of this.
const UNIFORM_STRIDE: usize = 256;
const LEVEL_BYTES: usize = 32;
const MARKER_BYTES: usize = 32;

/// A ring on the sand showing where the held tool will bite.
#[derive(Clone, Copy, Default)]
pub struct Marker {
    pub pos: Vec2,
    pub radius: f32,
    pub strength: f32,
}

struct Level {
    cell: f32,
    /// World position of the grid's corner, in cells.
    origin: Option<IVec2>,
    transform: TransformKey,
    /// The ring with its hole in each of the four places it can be (the first
    /// level has no hole).
    meshes: Vec<MeshKey>,
    shown: usize,
    textures: [TextureKey; 2],
    base_dirty: bool,
    sand_dirty: bool,
}

struct Baker {
    base: GpuComputePipeline,
    surface: GpuComputePipeline,
    mark: GpuComputePipeline,
    binds: Vec<GpuBindGroup>,
    uniforms: GpuBuffer,
    markers: GpuBuffer,
    layers: Vec<[u32; 2]>,
}

pub struct Terrain {
    levels: Vec<Level>,
    baker: Option<Baker>,
}

impl Terrain {
    /// Creates the meshes and textures. They are ready after `commit_load`,
    /// then call [`Self::prepare`].
    pub fn new(renderer: &mut AwsmRenderer, materials: &Materials) -> Result<Self> {
        let sampler = renderer
            .textures
            .get_sampler_key(
                &renderer.gpu,
                SamplerCacheKey {
                    address_mode_u: Some(AddressMode::ClampToEdge),
                    address_mode_v: Some(AddressMode::ClampToEdge),
                    mag_filter: Some(FilterMode::Linear),
                    min_filter: Some(FilterMode::Linear),
                    mipmap_filter: Some(MipmapFilterMode::Nearest),
                    ..Default::default()
                },
            )
            .or_js("terrain sampler")?;

        let size = GRID as f32;
        let bounds = Aabb::new(Vec3::new(0.0, LOWEST, 0.0), Vec3::new(size, HIGHEST, size));
        let mut levels: Vec<Level> = Vec::new();
        for index in 0..LEVELS {
            let cell = FIRST_CELL * (1 << index) as f32;
            let mut texture = || {
                renderer
                    .textures
                    .add_gpu_written(&renderer.gpu, TextureFormat::Rgba16float, TEX as u32, TEX as u32, sampler)
                    .or_js("terrain texture")
            };
            let textures = [texture()?, texture()?];
            let material = materials.sand(renderer, cell, textures, sampler);
            let transform = renderer.transforms.insert(Transform::IDENTITY, None);
            let mut meshes = Vec::new();
            for hole in 0..if index == 0 { 1 } else { 4 } {
                // All rings share the geometry of the first ones
                let mesh = if index < 2 {
                    let hole = (index > 0).then(|| IVec2::new(hole & 1, hole >> 1) + GRID / 4);
                    renderer.add_raw_mesh(ring(hole), transform, material)
                } else {
                    let first = levels[1].meshes[hole as usize];
                    renderer
                        .duplicate_mesh_with_transform(first, transform)
                        .and_then(|mesh| {
                            renderer.set_mesh_material(mesh, material)?;
                            Ok(mesh)
                        })
                }
                .or_js("terrain mesh")?;
                // Culling cannot see that the vertex hook lifts the flat grid
                renderer.set_mesh_local_bounds(mesh, Some(bounds.clone())).or_js("terrain bounds")?;
                renderer.set_mesh_hidden(mesh, !meshes.is_empty()).or_js("terrain mesh")?;
                renderer
                    .set_mesh_shadow_flags(
                        mesh,
                        MeshShadowFlags { cast: index < SHADOW_LEVELS, receive: true },
                    )
                    .or_js("terrain shadows")?;
                meshes.push(mesh);
            }
            levels.push(Level {
                cell,
                origin: None,
                transform,
                meshes,
                shown: 0,
                textures,
                base_dirty: true,
                sand_dirty: true,
            });
        }
        Ok(Self { levels, baker: None })
    }

    /// Connects the compute passes to the textures, once those exist.
    pub async fn prepare(&mut self, renderer: &AwsmRenderer, sand: &Sand) -> Result<()> {
        let gpu = &renderer.gpu;
        let source = format!("{DUNES_WGSL}\n{}", bake_wgsl());
        let target = StorageTextureBindingLayout::new(TextureFormat::Rgba16float)
            .with_view_dimension(TextureViewDimension::N2dArray)
            .with_access(StorageTextureAccess::WriteOnly);
        let slots = vec![
            Slot::Uniform,
            Slot::Read,
            Slot::Write,
            Slot::Other(BindGroupLayoutResource::StorageTexture(target)),
            Slot::Uniform,
        ];
        let (program, [base, surface, mark]) =
            Program::new(gpu, "Terrain", &source, slots, ["bake_base", "bake_surface", "mark"])
                .await?;

        let uniform = || BufferUsage::new().with_uniform().with_copy_dst();
        let uniforms = buffer(gpu, "Terrain levels", LEVELS * UNIFORM_STRIDE, uniform())
            .or_js("terrain uniforms")?;
        let markers =
            buffer(gpu, "Terrain markers", LEVELS * MARKER_BYTES, uniform()).or_js("terrain markers")?;
        let texels = (TEX * TEX) as usize;
        let heights = buffer(
            gpu,
            "Terrain base heights",
            LEVELS * texels * 4,
            BufferUsage::new().with_storage(),
        )
        .or_js("terrain heights")?;

        // Same size and format, so all of them are layers of one texture
        let mut layers = Vec::new();
        let mut array = None;
        for level in &self.levels {
            let mut pair = [0; 2];
            for (layer, key) in pair.iter_mut().zip(level.textures) {
                let written = renderer
                    .textures
                    .gpu_written_texture(key)
                    .ok_or("terrain texture is not on the GPU yet")?;
                *layer = written.layer;
                array = Some(written.texture);
            }
            layers.push(pair);
        }
        let array = array
            .ok_or("no terrain textures")?
            .create_view_with_descriptor(
                &TextureViewDescriptor::new(Some("Terrain textures"))
                    .with_dimension(TextureViewDimension::N2dArray)
                    .into(),
            )
            .map_err(AwsmCoreError::create_texture_view)
            .or_js("terrain view")?;

        let binds = (0..LEVELS)
            .map(|i| {
                program.bind(vec![
                    part(&uniforms, i * UNIFORM_STRIDE, LEVEL_BYTES),
                    whole(&sand.world),
                    whole(&heights),
                    view(&array),
                    whole(&markers),
                ])
            })
            .collect();
        self.baker = Some(Baker { base, surface, mark, binds, uniforms, markers, layers });
        Ok(())
    }

    /// Moves the rings with the player and records the passes that fill them.
    pub fn update(
        &mut self,
        renderer: &mut AwsmRenderer,
        encoder: &CommandEncoder,
        sand: &Sand,
        moved: &Moved,
        center: Vec2,
        marker: Marker,
    ) -> Result<()> {
        let mut finer: Option<IVec2> = None;
        for (index, level) in self.levels.iter_mut().enumerate() {
            let origin = (center / (level.cell * 2.0)).floor().as_ivec2() * 2 - GRID / 2;
            if level.origin != Some(origin) {
                level.origin = Some(origin);
                level.base_dirty = true;
                let corner = origin.as_vec2() * level.cell;
                let transform = Transform {
                    translation: Vec3::new(corner.x, 0.0, corner.y),
                    rotation: Quat::IDENTITY,
                    scale: Vec3::new(level.cell, 1.0, level.cell),
                };
                renderer.transforms.set_local(level.transform, transform).or_js("terrain")?;
                // The grid moved, but the ground it shows did not
                renderer.reset_motion_history(level.transform);
            }
            if let Some(finer) = finer {
                let hole = finer / 2 - origin - GRID / 4;
                let shown = (hole.x + hole.y * 2) as usize;
                if shown != level.shown {
                    renderer
                        .swap_visible_mesh(level.meshes[level.shown], level.meshes[shown])
                        .or_js("terrain")?;
                    level.shown = shown;
                }
            }
            finer = Some(origin);
            if moved.settled || (moved.sand && index < LIVE_LEVELS) {
                level.sand_dirty = true;
            }
        }

        let Some(baker) = &self.baker else {
            return Ok(());
        };
        let pass = begin_pass(encoder, renderer.app_gpu_timing(), "Terrain");
        for (index, level) in self.levels.iter_mut().enumerate() {
            if level.base_dirty || level.sand_dirty {
                baker.bake(renderer, &pass, sand, index, level)?;
            }
            level.base_dirty = false;
            level.sand_dirty = false;
        }
        baker.mark(renderer, &pass, &self.levels, center, marker)?;
        pass.end();
        Ok(())
    }
}

impl Baker {
    fn bake(
        &self,
        renderer: &AwsmRenderer,
        pass: &ComputePassEncoder,
        sand: &Sand,
        index: usize,
        level: &Level,
    ) -> Result<()> {
        let origin = level.origin.unwrap_or_default() * 2 - MARGIN;
        let [heights, surface] = self.layers[index];
        let words = Words::default()
            .ivec2(origin)
            .ivec2(sand.world_origin)
            .i32(1 << index)
            .u32(index as u32)
            .u32(heights)
            .u32(surface);
        renderer
            .gpu
            .write_buffer(&self.uniforms, Some(index * UNIFORM_STRIDE), words.bytes(), None, None)
            .or_js("terrain uniforms")?;
        let groups = (TEX / 8) as u32;
        if level.base_dirty {
            dispatch(pass, &self.base, &self.binds[index], groups)?;
        }
        dispatch(pass, &self.surface, &self.binds[index], groups)
    }

    fn mark(
        &self,
        renderer: &AwsmRenderer,
        pass: &ComputePassEncoder,
        levels: &[Level],
        center: Vec2,
        marker: Marker,
    ) -> Result<()> {
        let mut words = Words::default();
        for (level, [heights, _]) in levels.iter().zip(&self.layers) {
            let corner = level.origin.unwrap_or_default().as_vec2();
            words = words
                .vec2(center / level.cell - corner)
                .vec2(marker.pos / level.cell - corner)
                .f32(marker.radius)
                .f32(marker.strength)
                .u32(*heights)
                .u32(0);
        }
        renderer
            .gpu
            .write_buffer(&self.markers, None, words.bytes(), None, None)
            .or_js("terrain markers")?;
        pass.set_pipeline(&self.mark);
        pass.set_bind_group(0, &self.binds[0], None).or_js("terrain markers")?;
        pass.dispatch_workgroups(levels.len() as u32, None, None);
        Ok(())
    }
}

/// A flat grid, with an optional square hole half its size. The vertex hook
/// sets the real heights.
fn ring(hole: Option<IVec2>) -> RawMeshData {
    let side = GRID + 1;
    let points = || (0..side).flat_map(|z| (0..side).map(move |x| (x, z)));
    let positions: Vec<[f32; 3]> = points().map(|(x, z)| [x as f32, 0.0, z as f32]).collect();
    let mut indices = Vec::new();
    for z in 0..GRID {
        for x in 0..GRID {
            if let Some(hole) = hole {
                let inner = IVec2::new(x, z) - hole;
                if inner.min_element() >= 0 && inner.max_element() < GRID / 2 {
                    continue;
                }
            }
            let a = (z * side + x) as u32;
            let below = a + side as u32;
            indices.extend([a, below, a + 1, a + 1, below, below + 1]);
        }
    }
    RawMeshData {
        normals: Some(vec![[0.0, 1.0, 0.0]; positions.len()]),
        tangents: Some(vec![[1.0, 0.0, 0.0, 1.0]; positions.len()]),
        uv_sets: vec![points()
            .map(|(x, z)| [x, z].map(|v| ((v * 2 + MARGIN) as f32 + 0.5) / TEX as f32))
            .collect()],
        colors: None,
        positions,
        indices,
        skin: None,
        morph: None,
    }
}

fn bake_wgsl() -> String {
    fill(
        include_str!("shaders/bake.wgsl"),
        &[
            ("CELL", float(CELL)),
            ("WORLD_MASK", (WORLD - 1).to_string()),
            ("TEX", TEX.to_string()),
            ("LEVELS", LEVELS.to_string()),
        ],
    )
}

#[cfg(test)]
mod tests {
    #[test]
    fn the_baking_shader_is_valid() {
        crate::tests::validate(&format!("{}\n{}", super::DUNES_WGSL, super::bake_wgsl()));
    }
}
