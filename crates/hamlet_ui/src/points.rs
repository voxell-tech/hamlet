//! The corners of the panels' rectangles and glyphs on the GPU.
//!
//! Bevy's [`prepare_uinodes`] computes and uploads the corners of
//! every part of every panel whenever it runs. [`PointsPlugin`]
//! replaces it: a part keeps its corners from the frame it is
//! extracted in until it is despawned, so a change to one panel
//! computes and uploads only the parts of that panel that changed.

use std::ops::Range;

use bevy::app::{App, Plugin};
use bevy::asset::{AssetEvent, AssetId};
use bevy::color::ColorToComponents;
use bevy::ecs::entity::{Entity, EntityHashMap};
use bevy::ecs::query::ROQueryItem;
use bevy::ecs::resource::Resource;
use bevy::ecs::schedule::IntoScheduleConfigs;
use bevy::ecs::system::lifetimeless::{Read, SRes};
use bevy::ecs::system::{
    Commands, Res, ResMut, SystemParam, SystemParamItem,
};
use bevy::image::Image;
use bevy::math::{Rect, Vec2};
use bevy::render::render_asset::RenderAssets;
use bevy::render::render_phase::{
    DrawFunctions, PhaseItem, RenderCommand, RenderCommandResult,
    RenderCommandState, SetItemPipeline, TrackedRenderPass,
    ViewSortedRenderPhases,
};
use bevy::render::render_resource::{
    BindGroup, BindGroupEntries, Buffer, BufferId, BufferUsages,
    IndexFormat, PipelineCache, RawBufferVec,
};
use bevy::render::renderer::{RenderDevice, RenderQueue};
use bevy::render::texture::GpuImage;
use bevy::render::view::{ViewUniformOffset, ViewUniforms};
use bevy::render::{
    GpuResourceAppExt, Render, RenderApp, RenderSystems,
};
use bevy::sprite_render::SpriteAssetEvents;
use bevy::ui::CalculatedClip;
use bevy::ui_render::clipping::clip_polygon;
use bevy::ui_render::{
    DrawUi, ExtractedUiItem, ExtractedUiNode, ExtractedUiNodes,
    ImageNodeBindGroups, NodeType, SetUiTextureBindGroup,
    TransparentUi, UiBatch, UiPipeline, prepare_uinodes,
    shader_flags,
};
use bytemuck::{Pod, Zeroable};

use crate::still;

/// Replaces [`prepare_uinodes`] and the draw function of its batches.
pub struct PointsPlugin;

impl Plugin for PointsPlugin {
    fn build(&self, _: &mut App) {}

    // The systems and the draw function to replace are added while
    // Bevy's plugins build.
    fn finish(&self, app: &mut App) {
        let Some(render) = app.get_sub_app_mut(RenderApp) else {
            return;
        };
        if !still::take(render.world_mut(), Render, prepare_uinodes) {
            return;
        }
        render.init_gpu_resource::<Points>().add_systems(
            Render,
            prepare_points.in_set(RenderSystems::PrepareBindGroups),
        );
        let world = render.world_mut();
        let draw =
            RenderCommandState::<TransparentUi, DrawPanels>::new(
                world,
            );
        // `queue_uinodes` looks its draw function up under `DrawUi`.
        world
            .resource::<DrawFunctions<TransparentUi>>()
            .write()
            .add_with::<DrawUi, _>(draw);
    }
}

/// One corner, in the vertex layout of [`UiPipeline`].
#[repr(C)]
#[derive(Clone, Copy, Debug, PartialEq, Pod, Zeroable)]
struct Corner {
    position: [f32; 3],
    uv: [f32; 2],
    color: [f32; 4],
    flags: u32,
    radius: [[f32; 4]; 2],
    border: [f32; 4],
    size: [f32; 2],
    /// Relative to the center of the node.
    point: [f32; 2],
}

/// The shapes a part's corners form, in order.
#[derive(Debug, PartialEq)]
enum Shapes {
    /// Four corners each.
    Quads,
    /// The number of corners of each, where a clip cut one.
    Polygons(Vec<u8>),
}

/// An [`ExtractedUiNode`] whose corners are in [`Points::corners`].
struct Part {
    room: Range<usize>,
    shapes: Shapes,
    image: AssetId<Image>,
    /// The size of `image`, which the texture coordinates depend on.
    image_size: Vec2,
    /// The [`Points::round`] that last drew it.
    round: u32,
}

/// The corners of every part, and the batches of the last frame.
#[derive(Resource)]
struct Points {
    corners: RawBufferVec<Corner>,
    indices: RawBufferVec<u32>,
    view: Option<(BufferId, BindGroup)>,
    /// By the render entity, which Bevy spawns anew each time it
    /// extracts a part.
    parts: EntityHashMap<Part>,
    rooms: Rooms,
    round: u32,
    /// Every phase item in the order drawn.
    order: Vec<Entity>,
    /// The index in `order` of each item that draws a batch, and how
    /// many items the batch covers.
    draws: Vec<(usize, Range<u32>)>,
    batches: Vec<(Entity, Range<u32>, AssetId<Image>)>,
    /// Whether an image has changed since the batches were built.
    is_stale: bool,
    /// The images not on the GPU yet, whose parts are skipped until
    /// they are.
    awaited: Vec<AssetId<Image>>,
}

impl Default for Points {
    fn default() -> Self {
        Self {
            corners: RawBufferVec::new(BufferUsages::VERTEX),
            indices: RawBufferVec::new(BufferUsages::INDEX),
            view: None,
            parts: EntityHashMap::default(),
            rooms: Rooms::default(),
            round: 0,
            order: Vec::new(),
            draws: Vec::new(),
            batches: Vec::new(),
            is_stale: false,
            awaited: Vec::new(),
        }
    }
}

/// The free ranges of a buffer.
#[derive(Default)]
struct Rooms {
    /// Sorted, and no two adjacent.
    free: Vec<Range<usize>>,
    /// The length of the buffer.
    end: usize,
}

impl Rooms {
    fn take(&mut self, len: usize) -> Range<usize> {
        let fit = self.free.iter().position(|room| room.len() >= len);
        if let Some(at) = fit
            && let Some(room) = self.free.get_mut(at)
        {
            let taken = room.start..room.start + len;
            room.start = taken.end;
            if room.start == room.end {
                self.free.remove(at);
            }
            return taken;
        }
        let taken = self.end..self.end + len;
        self.end = taken.end;
        taken
    }

    fn free(
        &mut self,
        rooms: impl IntoIterator<Item = Range<usize>>,
    ) {
        let known = self.free.len();
        self.free.extend(
            rooms.into_iter().filter(|room| !room.is_empty()),
        );
        if self.free.len() > known {
            self.free.sort_unstable_by_key(|room| room.start);
            merge(&mut self.free, 0);
        }
    }

    fn unused(&self) -> usize {
        self.free.iter().map(Range::len).sum()
    }
}

/// Joins sorted ranges at most `gap` apart.
fn merge(ranges: &mut Vec<Range<usize>>, gap: usize) {
    ranges.dedup_by(|next, last| {
        let is_near = next.start <= last.end + gap;
        if is_near {
            last.end = last.end.max(next.end);
        }
        is_near
    });
}

/// The corners between two changed ranges that are uploaded with
/// them, as each upload takes a staging buffer.
const UPLOAD_GAP: usize = 512;

#[derive(SystemParam)]
struct Gpu<'w> {
    device: Res<'w, RenderDevice>,
    queue: Res<'w, RenderQueue>,
    pipelines: Res<'w, PipelineCache>,
    views: Res<'w, ViewUniforms>,
    pipeline: Res<'w, UiPipeline>,
    images: Res<'w, RenderAssets<GpuImage>>,
}

/// Prepares the batches of [`TransparentUi`] as [`prepare_uinodes`]
/// does.
fn prepare_points(
    mut commands: Commands,
    mut points: ResMut<Points>,
    mut bindings: ResMut<ImageNodeBindGroups>,
    mut phases: ResMut<ViewSortedRenderPhases<TransparentUi>>,
    nodes: Res<ExtractedUiNodes>,
    events: Res<SpriteAssetEvents>,
    gpu: Gpu,
) {
    let points = &mut *points;
    for event in &events.images {
        if let AssetEvent::Modified { id }
        | AssetEvent::Removed { id } = event
        {
            bindings.values.remove(id);
        }
        points.is_stale = true;
    }
    let uniforms = &gpu.views.uniforms;
    let Some((buffer, binding)) =
        uniforms.buffer().zip(uniforms.binding())
    else {
        return;
    };
    if points
        .view
        .as_ref()
        .is_none_or(|(id, _)| *id != buffer.id())
    {
        let layout = gpu
            .pipelines
            .get_bind_group_layout(&gpu.pipeline.view_layout);
        let view = gpu.device.create_bind_group(
            "panels_view_bind_group",
            &layout,
            &BindGroupEntries::single(binding),
        );
        points.view = Some((buffer.id(), view));
    }

    let items = phases
        .values()
        .flat_map(|phase| phase.items.values())
        .map(|item| item.entity.0);
    if points.is_stale
        || points
            .awaited
            .iter()
            .any(|image| gpu.images.get(*image).is_some())
        || !items.eq(points.order.iter().copied())
    {
        points.is_stale = false;
        points.build(&phases, &nodes, &mut bindings, &gpu);
    }

    let mut items = phases
        .values_mut()
        .flat_map(|phase| phase.items.values_mut())
        .enumerate();
    for (at, covered) in &points.draws {
        if let Some((_, item)) = items.find(|(i, _)| i == at) {
            item.batch_range = covered.clone();
        }
    }
    commands.try_insert_batch(
        points
            .batches
            .iter()
            .map(|(part, range, image)| {
                (
                    *part,
                    UiBatch {
                        range: range.clone(),
                        image: *image,
                    },
                )
            })
            .collect::<Vec<_>>(),
    );
}

impl Points {
    fn build(
        &mut self,
        phases: &ViewSortedRenderPhases<TransparentUi>,
        nodes: &ExtractedUiNodes,
        bindings: &mut ImageNodeBindGroups,
        gpu: &Gpu,
    ) {
        self.free_undrawn(phases);
        self.order.clear();
        self.draws.clear();
        self.batches.clear();
        self.awaited.clear();
        self.indices.clear();
        let mut traced = Traced::default();
        let mut written = Vec::new();
        let mut before = 0;
        for phase in phases.values() {
            // The image of the batch being built, which untextured
            // parts leave open.
            let mut batch_image = None;
            for (at, item) in phase.items.values().enumerate() {
                let at_all = before + at;
                let entity = item.entity.0;
                self.order.push(entity);
                let known = self.parts.get(&entity);
                let node = || {
                    let (_, parts) =
                        nodes.uinodes.get(&item.entity.1)?;
                    parts.get(&entity)
                };
                let Some(image) = known
                    .map(|part| part.image)
                    .or_else(|| node().map(|node| node.image))
                else {
                    // Shadows, gradients and slices have draw
                    // functions of their own.
                    batch_image = None;
                    continue;
                };
                let is_textured = image != AssetId::default();
                let is_new = batch_image.is_none_or(|open| {
                    open != AssetId::default()
                        && is_textured
                        && open != image
                });
                let gpu_image = gpu.images.get(image);
                if gpu_image.is_none() && (is_new || is_textured) {
                    if !self.awaited.contains(&image) {
                        self.awaited.push(image);
                    }
                    continue;
                }
                let image_size = gpu_image
                    .filter(|_| is_textured)
                    .map_or(Vec2::ONE, |image| {
                        image.size_2d().as_vec2()
                    });
                let start = to_index(self.indices.len());
                if is_new {
                    self.batches.push((entity, start..start, image));
                    let covered = to_index(at)..to_index(at);
                    self.draws.push((at_all, covered));
                    batch_image = Some(image);
                } else if batch_image == Some(AssetId::default())
                    && is_textured
                {
                    batch_image = Some(image);
                    if let Some(batch) = self.batches.last_mut() {
                        batch.2 = image;
                    }
                }
                if let Some(gpu_image) = gpu_image {
                    bindings.values.entry(image).or_insert_with(
                        || {
                            let layout =
                                gpu.pipelines.get_bind_group_layout(
                                    &gpu.pipeline.image_layout,
                                );
                            gpu.device.create_bind_group(
                                "panels_image_bind_group",
                                &layout,
                                &BindGroupEntries::sequential((
                                    &gpu_image.texture_view,
                                    &gpu_image.sampler,
                                )),
                            )
                        },
                    );
                }

                let is_known = known.is_some_and(|part| {
                    part.image_size == image_size
                });
                if !is_known {
                    let Some(node) = node() else { continue };
                    traced.trace(node, image_size);
                    let room = self.place(&traced.corners);
                    written.push(room.clone());
                    let part = Part {
                        room,
                        shapes: traced.shapes(),
                        image,
                        image_size,
                        round: self.round,
                    };
                    if let Some(old) = self.parts.insert(entity, part)
                    {
                        self.rooms.free([old.room]);
                    }
                }
                if let Some(part) = self.parts.get(&entity) {
                    add_indices(part, self.indices.values_mut());
                }
                let end = to_index(self.indices.len());
                if end > start
                    && let (Some((_, range, _)), Some((_, covered))) = (
                        self.batches.last_mut(),
                        self.draws.last_mut(),
                    )
                {
                    range.end = end;
                    covered.end += 1;
                }
            }
            before += phase.items.len();
        }
        // An empty batch draws nothing, and an item covering no
        // others is skipped.
        self.draws.retain(|(_, covered)| !covered.is_empty());
        self.upload(written, gpu);
    }

    /// Frees the rooms of the parts that `phases` no longer draws, or
    /// of all when most of the buffer is unused.
    fn free_undrawn(
        &mut self,
        phases: &ViewSortedRenderPhases<TransparentUi>,
    ) {
        self.round = self.round.wrapping_add(1);
        let round = self.round;
        for item in phases.values().flat_map(|p| p.items.values()) {
            if let Some(part) = self.parts.get_mut(&item.entity.0) {
                part.round = round;
            }
        }
        self.rooms.free(
            self.parts
                .extract_if(|_, part| part.round != round)
                .map(|(_, part)| part.room),
        );
        if self.rooms.unused() > self.rooms.end / 2 {
            self.parts.clear();
            self.rooms = Rooms::default();
            self.corners.clear();
        }
    }

    fn place(&mut self, corners: &[Corner]) -> Range<usize> {
        let room = self.rooms.take(corners.len());
        let all = self.corners.values_mut();
        if all.len() < room.end {
            all.resize(room.end, Corner::zeroed());
        }
        if let Some(to) = all.get_mut(room.clone()) {
            to.copy_from_slice(corners);
        }
        room
    }

    fn upload(&mut self, mut written: Vec<Range<usize>>, gpu: &Gpu) {
        let len = self.corners.len();
        if len > self.corners.capacity() {
            // Text that grows does not take a new buffer for each
            // word.
            self.corners.reserve(len + len / 4, &gpu.device);
            self.corners.write_buffer(&gpu.device, &gpu.queue);
        } else {
            written.retain(|range| !range.is_empty());
            written.sort_unstable_by_key(|range| range.start);
            merge(&mut written, UPLOAD_GAP);
            for range in written {
                if self
                    .corners
                    .write_buffer_range(&gpu.queue, range)
                    .is_err()
                {
                    self.corners
                        .write_buffer(&gpu.device, &gpu.queue);
                    break;
                }
            }
        }
        let len = self.indices.len();
        if len > self.indices.capacity() {
            self.indices.reserve(len + len / 4, &gpu.device);
        }
        self.indices.write_buffer(&gpu.device, &gpu.queue);
    }
}

#[expect(
    clippy::cast_possible_truncation,
    reason = "a window has far fewer than four billion corners"
)]
const fn to_index(at: usize) -> u32 {
    at as u32
}

/// Appends the indices of the triangles of `part`.
fn add_indices(part: &Part, indices: &mut Vec<u32>) {
    let first = to_index(part.room.start);
    match &part.shapes {
        Shapes::Quads => {
            for at in (first..to_index(part.room.end)).step_by(4) {
                indices.extend([
                    at,
                    at + 1,
                    at + 2,
                    at,
                    at + 2,
                    at + 3,
                ]);
            }
        }
        Shapes::Polygons(counts) => {
            let mut at = first;
            for count in counts {
                let count = u32::from(*count);
                for i in 1..count - 1 {
                    indices.extend([at, at + i, at + i + 1]);
                }
                at += count;
            }
        }
    }
}

/// The corners of the part being traced.
#[derive(Default)]
struct Traced {
    corners: Vec<Corner>,
    /// The number of corners of each shape.
    counts: Vec<u8>,
}

const QUAD: [Vec2; 4] = [
    Vec2::new(-0.5, -0.5),
    Vec2::new(0.5, -0.5),
    Vec2::new(0.5, 0.5),
    Vec2::new(-0.5, 0.5),
];

impl Traced {
    fn shapes(&self) -> Shapes {
        if self.counts.iter().all(|count| *count == 4) {
            Shapes::Quads
        } else {
            Shapes::Polygons(self.counts.clone())
        }
    }

    /// Computes the corners of `node` as [`prepare_uinodes`] does.
    fn trace(&mut self, node: &ExtractedUiNode, image_size: Vec2) {
        self.corners.clear();
        self.counts.clear();
        let clip = node.clip.as_ref();
        match &node.item {
            ExtractedUiItem::Node {
                atlas_scaling,
                flip_x,
                flip_y,
                border_radius,
                border,
                node_type,
                rect,
                color,
            } => {
                let is_textured = node.image != AssetId::default();
                let size = rect.size();
                let points = QUAD.map(|at| at * size);
                let uvs = if is_textured {
                    let mut within = *rect;
                    let extent = atlas_scaling
                        .map_or(within.max, |scale| {
                            image_size * scale
                        });
                    if *flip_x {
                        std::mem::swap(
                            &mut within.max.x,
                            &mut within.min.x,
                        );
                    }
                    if *flip_y {
                        std::mem::swap(
                            &mut within.max.y,
                            &mut within.min.y,
                        );
                    }
                    corners_of(within).map(|at| at / extent)
                } else {
                    [Vec2::ZERO, Vec2::X, Vec2::ONE, Vec2::Y]
                };
                let mut flags = if is_textured {
                    shader_flags::TEXTURED
                } else {
                    shader_flags::UNTEXTURED
                };
                match node_type {
                    NodeType::Border(sides) => flags |= sides,
                    NodeType::Inverted => {
                        flags |= shader_flags::INVERT;
                    }
                    NodeType::Rect => {}
                }
                let corner = Corner {
                    position: [0.0; 3],
                    uv: [0.0; 2],
                    color: color.to_f32_array(),
                    flags,
                    radius: (*border_radius).into(),
                    border: [
                        border.min_inset.x,
                        border.min_inset.y,
                        border.max_inset.x,
                        border.max_inset.y,
                    ],
                    size: size.into(),
                    point: [0.0; 2],
                };
                let at = points.map(|point| {
                    node.transform.transform_point2(point)
                });
                self.add(clip, at, uvs, points, corner);
            }
            ExtractedUiItem::Glyphs { glyphs } => {
                for glyph in glyphs {
                    let size = glyph.rect.size();
                    let at = QUAD.map(|at| {
                        node.transform.transform_point2(
                            glyph.translation + at * size,
                        )
                    });
                    let uvs = corners_of(glyph.rect)
                        .map(|at| at / image_size);
                    let corner = Corner {
                        position: [0.0; 3],
                        uv: [0.0; 2],
                        color: glyph.color.to_f32_array(),
                        flags: shader_flags::TEXTURED,
                        radius: [[0.0; 4]; 2],
                        border: [0.0; 4],
                        size: size.into(),
                        point: [0.0; 2],
                    };
                    self.add(clip, at, uvs, [Vec2::ZERO; 4], corner);
                }
            }
        }
    }

    /// Adds a quad, or what `clip` leaves of it. `corner` holds the
    /// values all its corners share.
    fn add(
        &mut self,
        clip: Option<&CalculatedClip>,
        at: [Vec2; 4],
        uvs: [Vec2; 4],
        points: [Vec2; 4],
        corner: Corner,
    ) {
        let make = |(at, (uv, point)): (Vec2, (Vec2, Vec2))| Corner {
            position: at.extend(0.0).into(),
            uv: uv.into(),
            point: point.into(),
            ..corner
        };
        let quad: [_; 4] =
            std::array::from_fn(|i| (at[i], (uvs[i], points[i])));
        if is_inside(clip, &at) {
            self.corners.extend(quad.map(make));
            self.counts.push(4);
            return;
        }
        let cut = clip_polygon(clip, &quad, |a, b, t| {
            (a.0.lerp(b.0, t), a.1.lerp(b.1, t))
        });
        // Four sides cut by the four of each clip that applies.
        if let Ok(count @ 3..) = u8::try_from(cut.len()) {
            self.corners.extend(cut.into_iter().map(make));
            self.counts.push(count);
        }
    }
}

fn corners_of(rect: Rect) -> [Vec2; 4] {
    [
        rect.min,
        Vec2::new(rect.max.x, rect.min.y),
        rect.max,
        Vec2::new(rect.min.x, rect.max.y),
    ]
}

/// Whether `clip` cuts nothing off a shape with these corners.
fn is_inside(
    clip: Option<&CalculatedClip>,
    corners: &[Vec2],
) -> bool {
    let Some(clip) = clip else { return true };
    clip.rects().is_some_and(|rects| {
        rects.iter().all(|region| {
            corners.iter().all(|at| {
                let at =
                    region.world_to_clip_local.transform_point2(*at);
                at.cmpge(region.rect.min).all()
                    && at.cmple(region.rect.max).all()
            })
        })
    })
}

type DrawPanels = (
    SetItemPipeline,
    SetView<0>,
    SetUiTextureBindGroup<1>,
    DrawPoints,
);

struct SetView<const I: usize>;

impl<P: PhaseItem, const I: usize> RenderCommand<P> for SetView<I> {
    type Param = SRes<Points>;
    type ViewQuery = Read<ViewUniformOffset>;
    type ItemQuery = ();

    fn render<'w>(
        _: &P,
        view: ROQueryItem<'w, '_, Self::ViewQuery>,
        _: Option<()>,
        points: SystemParamItem<'w, '_, Self::Param>,
        pass: &mut TrackedRenderPass<'w>,
    ) -> RenderCommandResult {
        let Some((_, group)) = &points.into_inner().view else {
            return RenderCommandResult::Skip;
        };
        pass.set_bind_group(I, group, &[view.offset]);
        RenderCommandResult::Success
    }
}

struct DrawPoints;

impl<P: PhaseItem> RenderCommand<P> for DrawPoints {
    type Param = SRes<Points>;
    type ViewQuery = ();
    type ItemQuery = Read<UiBatch>;

    fn render<'w>(
        _: &P,
        (): (),
        batch: Option<&'w UiBatch>,
        points: SystemParamItem<'w, '_, Self::Param>,
        pass: &mut TrackedRenderPass<'w>,
    ) -> RenderCommandResult {
        let points = points.into_inner();
        let buffers: Option<(&Buffer, &Buffer)> =
            points.corners.buffer().zip(points.indices.buffer());
        let (Some(batch), Some((corners, indices))) =
            (batch, buffers)
        else {
            return RenderCommandResult::Skip;
        };
        pass.set_vertex_buffer(0, corners.slice(..));
        pass.set_index_buffer(indices.slice(..), IndexFormat::Uint32);
        pass.draw_indexed(batch.range.clone(), 0, 0..1);
        RenderCommandResult::Success
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rooms_in_use_never_overlap() {
        let mut rooms = Rooms::default();
        let mut used = Vec::<Range<usize>>::new();
        // A fixed run of lengths and of which to free.
        let mut seed = 7_usize;
        for _ in 0..500 {
            seed = seed.wrapping_mul(1_103_515_245) + 12_345;
            let pick = seed >> 16;
            if used.len() > 20 {
                let gone = used.swap_remove(pick % used.len());
                rooms.free([gone]);
            }
            used.push(rooms.take(pick % 40));
            let mut sorted = used
                .iter()
                .chain(&rooms.free)
                .filter(|room| !room.is_empty())
                .cloned()
                .collect::<Vec<_>>();
            sorted.sort_unstable_by_key(|room| room.start);
            merge(&mut sorted, 0);
            let filled = used.iter().map(Range::len).sum::<usize>();
            assert_eq!(filled + rooms.unused(), rooms.end);
            assert_eq!(sorted.len(), usize::from(rooms.end > 0));
        }
    }
}
