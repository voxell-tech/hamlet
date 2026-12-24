//! The light over what is picked: the glow, strongest at one edge
//! and fading to nothing across, as lamplight falls. The pointer on
//! what is not picked lays the flat fill every row is hovered with.

use bevy::color::Alpha;
use bevy::ecs::component::Component;
use bevy::ecs::entity::Entity;
use bevy::ecs::query::Has;
use bevy::ecs::system::{Commands, Query, Res};
use bevy::picking::hover::Hovered;
use bevy::time::Time;
use bevy::ui::{
    BackgroundGradient, ColorStop, Gradient, LinearGradient, percent,
};
use bevy_fynix::tokens::SurfaceTokens;

use super::{Tuned, ease, lit_panels};
use crate::frames::FrameNeed;
use crate::theme::{HamletTheme, Themed};

/// How strong the glow is at its edge, over dark panels and over
/// light ones, where the same glow shows far less: across a row, and
/// up a tab, which is short, so the light there is softer.
const PEAK: [f32; 2] = [0.16, 0.6];
const TAB_PEAK: [f32; 2] = [0.12, 0.38];
/// The stops of a tab's light, which falls away quickly from its
/// underline and then slowly, with no line where it ends.
const TAB_STOPS: u8 = 6;

/// The edge a wash falls from.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Edge {
    /// A row's start, fading across it.
    Left,
    /// A tab's underline, fading up it.
    Bottom,
}

/// A node washed with light while it is `held`, and filled under the
/// pointer while it is not.
#[derive(Component, Clone, Copy, Debug)]
#[require(Hovered)]
pub struct Wash {
    pub held: bool,
    pub from: Edge,
    level: f32,
    /// Whether the gradient last set is the pointer's flat fill.
    flat: bool,
}

impl Wash {
    pub fn new(held: bool, from: Edge) -> Self {
        Self {
            held,
            from,
            level: 0.0,
            flat: false,
        }
    }
}

/// The wash of `theme`'s glow from `from` at `level`, 1 for what is
/// picked.
pub fn wash(theme: &HamletTheme, from: Edge, level: f32) -> Gradient {
    let lit = usize::from(lit_panels(theme));
    let glow = theme.palette.glow;
    match from {
        Edge::Left => {
            let peak = PEAK[lit] * level;
            Gradient::from(LinearGradient::to_right(vec![
                ColorStop::new(glow.with_alpha(peak), percent(0.0)),
                ColorStop::new(glow.with_alpha(0.0), percent(100.0)),
            ]))
        }
        Edge::Bottom => {
            let peak = TAB_PEAK[lit] * level;
            let stops = (0..=TAB_STOPS)
                .map(|step| {
                    let t = f32::from(step) / f32::from(TAB_STOPS);
                    let left = (1.0 - t) * (1.0 - t);
                    ColorStop::new(
                        glow.with_alpha(peak * left),
                        percent(t * 100.0),
                    )
                })
                .collect();
            Gradient::from(LinearGradient::to_top(stops))
        }
    }
}

/// The flat hover fill at `level`.
fn fill(theme: &HamletTheme, level: f32) -> Gradient {
    let hover = theme.menu_hover().with_alpha(level);
    Gradient::from(LinearGradient::to_right(vec![
        ColorStop::new(hover, percent(0.0)),
        ColorStop::new(hover, percent(100.0)),
    ]))
}

/// Eases each wash toward its hold or the pointer, and paints it.
pub(super) fn update_washes(
    mut commands: Commands,
    time: Res<Time>,
    tuned: Tuned,
    theme: Themed,
    mut washes: Query<(
        Entity,
        &mut Wash,
        &Hovered,
        Has<BackgroundGradient>,
    )>,
    frames: Res<FrameNeed>,
) {
    let set = tuned.get();
    let dt = time.delta_secs();
    for (node, mut wash_of, hovered, shown) in &mut washes {
        let want = f32::from(wash_of.held || hovered.0);
        // Fading out keeps the look it had.
        let flat = if want > 0.0 {
            !wash_of.held
        } else {
            wash_of.flat
        };
        let level = ease(wash_of.level, want, set.glow_rate, dt);
        let same = level == wash_of.level && flat == wash_of.flat;
        if same && (shown || level == 0.0) {
            continue;
        }
        if level != wash_of.level && level != want {
            frames.need();
        }
        wash_of.level = level;
        wash_of.flat = flat;
        if level <= 0.001 {
            commands.entity(node).try_remove::<BackgroundGradient>();
            continue;
        }
        let light = if flat {
            fill(&theme, level)
        } else {
            wash(&theme, wash_of.from, level)
        };
        commands
            .entity(node)
            .try_insert(BackgroundGradient(vec![light]));
    }
}
