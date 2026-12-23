//! A UI node kept over a point of the world.

use bevy::ecs::system::SystemParam;
use bevy::prelude::*;
use hamlet_core::client::realm::Lead;
use hamlet_society::pick::Thing;

use crate::WorldCamera;
use crate::pick::{Footprint, Named};

/// The world as its transforms have it now. A label over the world
/// is placed from it before the layout, which is ahead of the
/// frame's propagation.
#[derive(SystemParam)]
pub struct Lens<'w, 's> {
    camera: Single<
        'w,
        's,
        (Entity, &'static Camera, &'static GlobalTransform),
        With<WorldCamera>,
    >,
    now: TransformHelper<'w, 's>,
    zoom: Option<Res<'w, UiScale>>,
}

impl Lens<'_, '_> {
    /// The world's camera, as a label places itself by it, and where
    /// it stands.
    pub(crate) fn camera(&self) -> (Projector<'_>, GlobalTransform) {
        let (entity, camera, was) = *self.camera;
        let zoom = self.zoom.as_ref().map_or(1.0, |zoom| zoom.0);
        (Projector { camera, zoom }, self.stands(entity, was))
    }

    /// The transform of `entity` as of this frame. `was` is the one
    /// it was last drawn at.
    pub(crate) fn stands(
        &self,
        entity: Entity,
        was: &GlobalTransform,
    ) -> GlobalTransform {
        self.now.compute_global_transform(entity).unwrap_or(*was)
    }
}

/// The world's camera, which works out where a label goes.
pub(crate) struct Projector<'a> {
    camera: &'a Camera,
    /// The panels' zoom, [`UiScale`].
    zoom: f32,
}

impl Projector<'_> {
    /// Where `at` in the world shows in the panel, in the pixels a
    /// label's `left` and `top` are in, or none while it is behind
    /// the camera.
    pub(crate) fn world_to_panel(
        &self,
        view: &GlobalTransform,
        at: Vec3,
    ) -> Option<Vec2> {
        let point = self.camera.world_to_viewport(view, at).ok()?;
        Some(in_panel_pixels(point, self.zoom))
    }
}

/// `point` of the world's picture, in the window's logical pixels,
/// in the pixels of the panels, which [`UiScale`] makes `zoom`
/// window pixels each.
pub(crate) fn in_panel_pixels(point: Vec2, zoom: f32) -> Vec2 {
    point / zoom.max(f32::EPSILON)
}

/// The top left of a label `computed` big that hangs `gap` pixels
/// over `point`, on whole pixels so that its text stays sharp.
pub(crate) fn above(
    computed: &ComputedNode,
    point: Vec2,
    gap: f32,
) -> Vec2 {
    let size = computed.size() * computed.inverse_scale_factor();
    (point - Vec2::new(size.x * 0.5, size.y + gap)).round()
}

/// How a label `far` from the eye is shown, where labels are read up
/// to `farthest`: a far one smaller and fainter, and a near one drawn
/// over it, so that they read as standing apart.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Depth {
    pub scale: f32,
    /// The share of its plate's, edge's and words' strength it has.
    pub shown: f32,
    pub order: ZIndex,
}

/// The share of `farthest` a label is shown in full up to, the share
/// of its size it shrinks to at `farthest`, and the share of its
/// strength it fades to there.
const CLOSE: f32 = 0.2;
const SMALLEST: f32 = 0.75;
const FAINTEST: f32 = 0.4;

pub(crate) fn depth(far: f32, farthest: f32) -> Depth {
    let near = 1.0
        - ((far - farthest * CLOSE) / (farthest * (1.0 - CLOSE)))
            .clamp(0.0, 1.0);
    Depth {
        scale: SMALLEST + (1.0 - SMALLEST) * near,
        shown: FAINTEST + (1.0 - FAINTEST) * near,
        // Ahead of nothing but farther labels, all under what else
        // hangs over the world.
        order: ZIndex(-1 - (far * 10.0) as i32),
    }
}

/// The dark plate a label's words are written on, by the colours of
/// its edge and its words at their nearest.
pub(crate) struct Plate {
    pub edge: Color,
    pub ink: Color,
}

impl Plate {
    const FILL: Color = Color::srgba(0.004, 0.039, 0.075, 0.85);

    /// A hidden label that says `words`, in a child marked `text`.
    pub(crate) fn label(
        &self,
        text: impl Component,
        words: String,
    ) -> impl Bundle {
        (
            Node {
                position_type: PositionType::Absolute,
                padding: UiRect::axes(px(7), px(2)),
                border: UiRect::all(px(1)),
                ..default()
            },
            BackgroundColor(Self::FILL),
            BorderColor::all(self.edge),
            UiTransform::default(),
            ZIndex(-1),
            Pickable::IGNORE,
            Visibility::Hidden,
            children![(
                text,
                Text::new(words),
                TextFont::from_font_size(12.0),
                TextColor(self.ink),
                Pickable::IGNORE,
            )],
        )
    }

    /// Shows a label's plate as far away as `depth` is.
    pub(crate) fn recede(
        &self,
        depth: Depth,
        transform: &mut UiTransform,
        order: &mut Mut<ZIndex>,
        fill: &mut BackgroundColor,
        edge: &mut BorderColor,
    ) {
        transform.scale = Vec2::splat(depth.scale);
        order.set_if_neq(depth.order);
        let alpha = Self::FILL.alpha() * depth.shown;
        fill.0 = Self::FILL.with_alpha(alpha);
        *edge = BorderColor::all(self.edge.with_alpha(depth.shown));
    }
}

/// The houses of the agents, as a label hangs over one.
#[derive(SystemParam)]
pub(crate) struct Houses<'w, 's> {
    houses: Query<
        'w,
        's,
        (
            Entity,
            &'static Thing,
            &'static Footprint,
            &'static GlobalTransform,
        ),
        With<Named>,
    >,
    leads: Query<'w, 's, (), With<Lead>>,
}

impl Houses<'_, '_> {
    /// The top of the house of `agent`. Only the first hamlet's lead
    /// lives in the cottage.
    pub(crate) fn top(
        &self,
        lens: &Lens,
        agent: Entity,
    ) -> Option<Vec3> {
        let find = |what: Thing| {
            self.houses.iter().find(|(_, thing, ..)| **thing == what)
        };
        let (house, _, room, was) = find(Thing::House(agent))
            .or_else(|| {
                self.leads
                    .contains(agent)
                    .then(|| find(Thing::Cottage))
                    .flatten()
            })?;
        Some(
            lens.stands(house, was).translation()
                + Vec3::Y * (room.height - room.lift),
        )
    }
}

/// Moves a label's corner to `corner`.
pub(crate) fn put(node: &mut Mut<Node>, corner: Vec2) {
    let (left, top) = (px(corner.x), px(corner.y));
    if (node.left, node.top) != (left, top) {
        node.left = left;
        node.top = top;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_point_is_in_panel_pixels_at_any_zoom() {
        let point = Vec2::new(300.0, 150.0);
        assert_eq!(in_panel_pixels(point, 1.0), point);
        assert_eq!(
            in_panel_pixels(point, 1.5),
            Vec2::new(200.0, 100.0)
        );
        assert_eq!(
            in_panel_pixels(point, 0.5),
            Vec2::new(600.0, 300.0)
        );
    }

    #[test]
    fn a_label_placed_by_a_point_is_drawn_back_over_it() {
        // `px` is multiplied by the zoom when the node is laid out.
        for zoom in [0.8, 1.0, 1.5, 2.0] {
            let point = Vec2::new(412.0, 233.0);
            let placed = in_panel_pixels(point, zoom);
            assert!(
                (placed * zoom - point).abs().max_element() < 1e-3
            );
        }
    }
}
