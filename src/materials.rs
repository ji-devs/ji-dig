//! The game's shaders as awsm-renderer custom materials.

use std::hash::{DefaultHasher, Hash, Hasher};

use awsm_renderer::core::texture::mipmap::MipmapTextureKind;
use awsm_renderer::dynamic_materials::MaterialRegistration;
use awsm_renderer::materials::{Material, MaterialKey};
use awsm_renderer::textures::{SamplerKey, TextureKey};
use awsm_renderer::AwsmRenderer;
use awsm_renderer_materials::dynamic::{DynamicMaterial, DynamicTextureBinding};
use awsm_renderer_materials::dynamic_layout::{
    FieldType, MaterialLayout, TextureSlotRuntime, UniformFieldRuntime, UniformValue,
};
use awsm_renderer_materials::{
    FragmentInputs, MaterialAlphaMode, MaterialShaderId, ShaderIncludes,
};
use glam::Vec3;

use crate::gpu::{fill, float, OrJs, Result};
use crate::terrain::{MORPH_END, TEX};

pub fn sun_direction() -> Vec3 {
    Vec3::new(-0.62, 0.44, -0.65).normalize()
}

/// The renderer pastes a material's code into a function, which can't hold
/// other functions. So close that function early and leave the last helper open
/// for the renderer to close.
fn with_helpers(body: &str, helpers: &str) -> String {
    format!("{body}\n}}\n{helpers}\nfn end_of_material() {{")
}

fn fragment(body: &str) -> String {
    let sun = sun_direction();
    let constants = [
        ("SUN", format!("{}, {}, {}", float(sun.x), float(sun.y), float(sun.z))),
        ("TEX", float(TEX as f32)),
    ];
    fill(&with_helpers(body, include_str!("shaders/atmosphere.wgsl")), &constants)
}

pub struct Materials {
    sand: MaterialShaderId,
    pub prop: MaterialKey,
    pub sky: MaterialKey,
}

impl Materials {
    pub fn new(renderer: &mut AwsmRenderer) -> Result<Self> {
        let texture = |name: &str| TextureSlotRuntime {
            name: name.into(),
            srgb: false,
            mipmap_kind: MipmapTextureKind::Albedo,
        };
        let sand = register(
            renderer,
            "sand",
            MaterialLayout {
                uniforms: vec![UniformFieldRuntime { name: "cell".into(), ty: FieldType::F32 }],
                textures: vec![texture("heights"), texture("surface")],
                buffers: vec![],
            },
            include_str!("shaders/sand_material.wgsl"),
            Some(fill(
                include_str!("shaders/terrain_vertex.wgsl"),
                &[("TEX", float(TEX as f32)), ("MORPH_END", float(MORPH_END))],
            )),
            false,
        )?;
        let prop = register(
            renderer,
            "prop",
            MaterialLayout::default(),
            include_str!("shaders/prop_material.wgsl"),
            None,
            true,
        )?;
        let sky = register(
            renderer,
            "sky",
            MaterialLayout::default(),
            include_str!("shaders/sky_material.wgsl"),
            None,
            true,
        )?;
        Ok(Self {
            sand,
            prop: instance(renderer, prop, true, vec![], vec![]),
            sky: instance(renderer, sky, true, vec![], vec![]),
        })
    }

    pub fn sand(
        &self,
        renderer: &mut AwsmRenderer,
        cell: f32,
        textures: [TextureKey; 2],
        sampler: SamplerKey,
    ) -> MaterialKey {
        let textures = textures
            .map(|texture| Some(DynamicTextureBinding::Pooled { texture, sampler }))
            .to_vec();
        instance(renderer, self.sand, false, vec![UniformValue::F32(cell)], textures)
    }
}

fn instance(
    renderer: &mut AwsmRenderer,
    shader_id: MaterialShaderId,
    double_sided: bool,
    values: Vec<UniformValue>,
    textures: Vec<Option<DynamicTextureBinding>>,
) -> MaterialKey {
    let material = Material::Custom(Box::new(DynamicMaterial {
        shader_id,
        alpha_mode: MaterialAlphaMode::Opaque,
        double_sided,
        uniform_overridden: vec![true; values.len()],
        values,
        textures,
        buffers: vec![],
    }));
    renderer.materials.insert(
        material,
        &renderer.textures,
        &renderer.dynamic_materials,
        &renderer.extras_pool,
    )
}

fn register(
    renderer: &mut AwsmRenderer,
    name: &str,
    layout: MaterialLayout,
    body: &str,
    wgsl_vertex: Option<String>,
    double_sided: bool,
) -> Result<MaterialShaderId> {
    let wgsl_fragment = fragment(body);
    let hash = |text: &str| {
        let mut hasher = DefaultHasher::new();
        text.hash(&mut hasher);
        hasher.finish()
    };
    let uniform_defaults = layout.uniforms.iter().map(|_| UniformValue::F32(0.0)).collect();
    renderer
        .register_material(MaterialRegistration {
            name: name.into(),
            alpha_mode: MaterialAlphaMode::Opaque,
            double_sided,
            layout_hash: hash(&format!("{layout:?}")),
            wgsl_hash: hash(&format!("{wgsl_fragment}{wgsl_vertex:?}")),
            layout,
            wgsl_fragment,
            buffer_defaults: vec![],
            uniform_defaults,
            shader_includes: ShaderIncludes::MATH
                | ShaderIncludes::CAMERA
                | ShaderIncludes::TEXTURES
                | ShaderIncludes::VERTEX_COLOR
                | ShaderIncludes::LIGHT_ACCESS,
            fragment_inputs: FragmentInputs::NORMALS
                .union(FragmentInputs::UV)
                .union(FragmentInputs::LIGHTS)
                .union(FragmentInputs::VIEW_DIR)
                .union(FragmentInputs::VERTEX_COLOR),
            alpha_wgsl: None,
            wgsl_vertex,
        })
        .or_js(name)
}
