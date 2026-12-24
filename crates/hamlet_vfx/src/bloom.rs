//! The light that bright things shed around them. It looks as the
//! engine's natural bloom does, in two passes where that takes one
//! for each step down and up: a pass costs the processor as much
//! however few its pixels are.

use bevy::asset::{embedded_asset, load_embedded_asset};
use bevy::camera::Hdr;
use bevy::core_pipeline::tonemapping::tonemapping;
use bevy::core_pipeline::{Core3d, Core3dSystems, FullscreenShader};
use bevy::prelude::*;
use bevy::render::extract_component::{
    ExtractComponent, ExtractComponentPlugin,
};
use bevy::render::render_resource::binding_types::{
    sampler, texture_2d, texture_storage_2d, uniform_buffer,
};
use bevy::render::render_resource::{
    BindGroup, BindGroupEntries, BindGroupLayoutDescriptor,
    BindGroupLayoutEntries, BlendComponent, BlendFactor,
    BlendOperation, BlendState, CachedComputePipelineId,
    CachedRenderPipelineId, ColorTargetState, ColorWrites,
    ComputePassDescriptor, ComputePipelineDescriptor,
    DynamicUniformBuffer, Extent3d, FilterMode, FragmentState,
    PipelineCache, RenderPassDescriptor, RenderPipelineDescriptor,
    Sampler, SamplerBindingType, SamplerDescriptor, ShaderStages,
    ShaderType, SpecializedRenderPipeline,
    SpecializedRenderPipelines, StorageTextureAccess,
    TextureDescriptor, TextureDimension, TextureFormat,
    TextureSampleType, TextureUsages, TextureView,
    TextureViewDescriptor,
};
use bevy::render::renderer::{
    RenderContext, RenderDevice, RenderQueue, ViewQuery,
};
use bevy::render::view::{ExtractedView, ViewTarget};
use bevy::render::{
    GpuResourceAppExt, Render, RenderApp, RenderStartup,
    RenderSystems,
};

pub fn plugin(app: &mut App) {
    embedded_asset!(app, "bloom.wesl");
    app.add_plugins(ExtractComponentPlugin::<Bloom>::default());
    let Some(render) = app.get_sub_app_mut(RenderApp) else {
        return;
    };
    render
        .init_gpu_resource::<SpecializedRenderPipelines<Pipelines>>()
        .add_systems(RenderStartup, start)
        .add_systems(
            Render,
            prepare.in_set(RenderSystems::PrepareResources),
        )
        .add_systems(
            Core3d,
            draw.before(tonemapping)
                .in_set(Core3dSystems::PostProcess),
        );
}

/// Lets a camera's bright things shed light around them. The camera
/// has to draw to the whole of its target, not to a part of it.
#[derive(Component, ExtractComponent, Clone, Copy, Default)]
#[extract_app(RenderApp)]
#[require(Hdr)]
pub struct Bloom;

/// The steps down, and so the sizes the picture is blurred at.
const STEPS: u32 = 8;
/// The height of the largest of them.
const HEIGHT: u32 = 512;
/// How strong it is, and how much more its widest blurs take part.
const INTENSITY: f32 = 0.15;
const WIDE: f32 = 0.7;
const WIDE_CURVE: f32 = 0.95;

const FORMAT: TextureFormat = TextureFormat::Rgba16Float;

/// The share of the step `step` in the next larger picture.
fn share(step: u32) -> f32 {
    let along = step as f32 / (STEPS - 1) as f32;
    let wide = (1.0 - (1.0 - along).powf(1.0 / (1.0 - WIDE_CURVE)))
        * WIDE
        * (1.0 - INTENSITY);
    INTENSITY + wide
}

/// Mirrors `Step` in `bloom.wesl`.
#[derive(ShaderType, Clone, Copy)]
struct Step {
    share: f32,
}

#[derive(Resource)]
struct Pipelines {
    down: BindGroupLayoutDescriptor,
    up: BindGroupLayoutDescriptor,
    onto: BindGroupLayoutDescriptor,
    first: CachedComputePipelineId,
    halve: CachedComputePipelineId,
    mix: CachedComputePipelineId,
    shader: Handle<Shader>,
    fullscreen: FullscreenShader,
    sampler: Sampler,
    /// Each step's share, and where it lies.
    shares: DynamicUniformBuffer<Step>,
    offsets: Vec<u32>,
}

fn start(
    mut commands: Commands,
    assets: Res<AssetServer>,
    fullscreen: Res<FullscreenShader>,
    cache: Res<PipelineCache>,
    (device, queue): (Res<RenderDevice>, Res<RenderQueue>),
) {
    let picture =
        || texture_2d(TextureSampleType::Float { filterable: true });
    let smooth = || sampler(SamplerBindingType::Filtering);
    let written = || {
        texture_storage_2d(FORMAT, StorageTextureAccess::WriteOnly)
    };
    let down = BindGroupLayoutDescriptor::new(
        "bloom down",
        &BindGroupLayoutEntries::sequential(
            ShaderStages::COMPUTE,
            (
                picture(),
                smooth(),
                uniform_buffer::<Step>(true),
                written(),
            ),
        ),
    );
    let up = BindGroupLayoutDescriptor::new(
        "bloom up",
        &BindGroupLayoutEntries::sequential(
            ShaderStages::COMPUTE,
            (
                picture(),
                smooth(),
                uniform_buffer::<Step>(true),
                written(),
                picture(),
            ),
        ),
    );
    let onto = BindGroupLayoutDescriptor::new(
        "bloom onto the picture",
        &BindGroupLayoutEntries::sequential(
            ShaderStages::FRAGMENT,
            (picture(), smooth(), uniform_buffer::<Step>(true)),
        ),
    );
    let shader = load_embedded_asset!(assets.as_ref(), "bloom.wesl");
    let step = |layout: &BindGroupLayoutDescriptor,
                defs: &[&'static str]| {
        cache.queue_compute_pipeline(ComputePipelineDescriptor {
            label: Some("bloom".into()),
            layout: vec![layout.clone()],
            shader: shader.clone(),
            shader_defs: defs.iter().map(|&def| def.into()).collect(),
            entry_point: Some("step".into()),
            ..default()
        })
    };
    let mut shares = DynamicUniformBuffer::default();
    let offsets = (0..STEPS)
        .map(|step| shares.push(&Step { share: share(step) }))
        .collect();
    shares.write_buffer(&device, &queue);
    commands.insert_resource(Pipelines {
        first: step(&down, &["FIRST"]),
        halve: step(&down, &[]),
        mix: step(&up, &["UP"]),
        down,
        up,
        onto,
        fullscreen: fullscreen.clone(),
        sampler: device.create_sampler(&SamplerDescriptor {
            label: Some("bloom"),
            mag_filter: FilterMode::Linear,
            min_filter: FilterMode::Linear,
            ..default()
        }),
        shader,
        shares,
        offsets,
    });
}

impl SpecializedRenderPipeline for Pipelines {
    /// The format of the camera's picture.
    type Key = TextureFormat;

    fn specialize(
        &self,
        format: Self::Key,
    ) -> RenderPipelineDescriptor {
        RenderPipelineDescriptor {
            label: Some("bloom onto the picture".into()),
            layout: vec![self.onto.clone()],
            vertex: self.fullscreen.to_vertex_state(),
            fragment: Some(FragmentState {
                shader: self.shader.clone(),
                shader_defs: vec!["COMPOSE".into()],
                entry_point: Some("compose".into()),
                targets: vec![Some(ColorTargetState {
                    format,
                    blend: Some(BlendState {
                        color: BlendComponent {
                            src_factor: BlendFactor::SrcAlpha,
                            dst_factor: BlendFactor::OneMinusSrcAlpha,
                            operation: BlendOperation::Add,
                        },
                        alpha: BlendComponent {
                            src_factor: BlendFactor::Zero,
                            dst_factor: BlendFactor::One,
                            operation: BlendOperation::Add,
                        },
                    }),
                    write_mask: ColorWrites::ALL,
                })],
                ..default()
            }),
            ..default()
        }
    }
}

/// A camera's blurs, made anew when its picture's size changes.
#[derive(Component)]
struct Blurs {
    size: UVec2,
    /// The largest of the steps down, drawn from the picture itself,
    /// and its size.
    largest: (TextureView, UVec2),
    /// The steps after that: what each binds and the size it writes.
    halves: Vec<(BindGroup, UVec2)>,
    mixes: Vec<(BindGroup, UVec2)>,
    onto: BindGroup,
    compose: CachedRenderPipelineId,
}

/// The size of the largest step for a picture of `size`, at most
/// `widest` wide.
fn largest_size(size: UVec2, widest: u32) -> UVec2 {
    let width =
        (size.x as f32 * HEIGHT as f32 / size.y as f32).round();
    UVec2::new((width as u32).clamp(1, widest), HEIGHT)
}

fn prepare(
    mut commands: Commands,
    views: Query<
        (Entity, &ExtractedView, Option<&Blurs>),
        With<Bloom>,
    >,
    pipelines: Res<Pipelines>,
    mut composes: ResMut<SpecializedRenderPipelines<Pipelines>>,
    cache: Res<PipelineCache>,
    device: Res<RenderDevice>,
) {
    let Some(shares) = pipelines.shares.binding() else {
        return;
    };
    let widest = device.limits().max_texture_dimension_2d;
    for (entity, view, blurs) in &views {
        let size = view.viewport.zw();
        let compose = composes.specialize(
            &cache,
            &pipelines,
            view.target_format,
        );
        if size.min_element() == 0
            || blurs.is_some_and(|blurs| {
                blurs.size == size && blurs.compose == compose
            })
        {
            continue;
        }
        let largest = largest_size(size, widest);
        let step_size = |step: u32| (largest >> step).max(UVec2::ONE);
        let steps = |label| {
            let texture = device.create_texture(&TextureDescriptor {
                label: Some(label),
                size: Extent3d {
                    width: largest.x,
                    height: largest.y,
                    depth_or_array_layers: 1,
                },
                mip_level_count: STEPS,
                sample_count: 1,
                dimension: TextureDimension::D2,
                format: FORMAT,
                usage: TextureUsages::STORAGE_BINDING
                    | TextureUsages::TEXTURE_BINDING,
                view_formats: &[],
            });
            (0..STEPS)
                .map(|step| {
                    texture.create_view(&TextureViewDescriptor {
                        base_mip_level: step,
                        mip_level_count: Some(1),
                        ..default()
                    })
                })
                .collect::<Vec<_>>()
        };
        let (down, up) = (steps("bloom down"), steps("bloom up"));
        let halves = (1..STEPS)
            .map(|step| {
                let at = step as usize;
                let group = device.create_bind_group(
                    "bloom down",
                    &cache.get_bind_group_layout(&pipelines.down),
                    &BindGroupEntries::sequential((
                        &down[at - 1],
                        &pipelines.sampler,
                        shares.clone(),
                        &down[at],
                    )),
                );
                (group, step_size(step))
            })
            .collect();
        // Up from the smallest, which is only ever halved into.
        let mixes = (1..STEPS)
            .rev()
            .map(|step| {
                let at = step as usize;
                let from = if step == STEPS - 1 {
                    &down[at]
                } else {
                    &up[at]
                };
                let group = device.create_bind_group(
                    "bloom up",
                    &cache.get_bind_group_layout(&pipelines.up),
                    &BindGroupEntries::sequential((
                        from,
                        &pipelines.sampler,
                        shares.clone(),
                        &up[at - 1],
                        &down[at - 1],
                    )),
                );
                (group, step_size(step - 1))
            })
            .collect();
        let onto = device.create_bind_group(
            "bloom onto the picture",
            &cache.get_bind_group_layout(&pipelines.onto),
            &BindGroupEntries::sequential((
                &up[0],
                &pipelines.sampler,
                shares.clone(),
            )),
        );
        commands.entity(entity).insert(Blurs {
            size,
            largest: (down[0].clone(), largest),
            halves,
            mixes,
            onto,
            compose,
        });
    }
}

fn draw(
    view: ViewQuery<(&ViewTarget, &Blurs), With<Bloom>>,
    pipelines: Res<Pipelines>,
    cache: Res<PipelineCache>,
    mut context: RenderContext,
) {
    let (target, blurs) = view.into_inner();
    let (
        Some(first),
        Some(halve),
        Some(mix),
        Some(compose),
        Some(shares),
    ) = (
        cache.get_compute_pipeline(pipelines.first),
        cache.get_compute_pipeline(pipelines.halve),
        cache.get_compute_pipeline(pipelines.mix),
        cache.get_render_pipeline(blurs.compose),
        pipelines.shares.binding(),
    )
    else {
        return;
    };
    // The camera's picture is one of two in turn.
    let from_picture = context.render_device().create_bind_group(
        "bloom from the picture",
        &cache.get_bind_group_layout(&pipelines.down),
        &BindGroupEntries::sequential((
            target.main_texture_view(),
            &pipelines.sampler,
            shares,
            &blurs.largest.0,
        )),
    );
    {
        let mut pass = context.command_encoder().begin_compute_pass(
            &ComputePassDescriptor {
                label: Some("bloom"),
                ..default()
            },
        );
        let sized = |size: UVec2| (size + 7) / 8;
        pass.set_pipeline(first);
        pass.set_bind_group(0, &from_picture, &[0]);
        let size = sized(blurs.largest.1);
        pass.dispatch_workgroups(size.x, size.y, 1);
        pass.set_pipeline(halve);
        for (group, size) in &blurs.halves {
            pass.set_bind_group(0, group, &[0]);
            let size = sized(*size);
            pass.dispatch_workgroups(size.x, size.y, 1);
        }
        pass.set_pipeline(mix);
        for ((group, size), share) in
            blurs.mixes.iter().zip(pipelines.offsets.iter().rev())
        {
            pass.set_bind_group(0, group, &[*share]);
            let size = sized(*size);
            pass.dispatch_workgroups(size.x, size.y, 1);
        }
    }
    let mut pass =
        context.begin_tracked_render_pass(RenderPassDescriptor {
            label: Some("bloom onto the picture"),
            color_attachments: &[Some(
                target.get_unsampled_color_attachment(),
            )],
            ..default()
        });
    pass.set_render_pipeline(compose);
    pass.set_bind_group(0, &blurs.onto, &[pipelines.offsets[0]]);
    pass.draw(0..3, 0..1);
}
