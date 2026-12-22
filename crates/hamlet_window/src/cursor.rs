//! The pointer (docs/cursors.md): the chief's taper, whose flame is
//! the point, and the chief's glove for what is pressed or held.

mod art;

use bevy::app::{App, First, PostUpdate};
use bevy::asset::{Assets, Handle};
use bevy::ecs::entity::Entity;
use bevy::ecs::query::With;
use bevy::ecs::resource::Resource;
use bevy::ecs::schedule::IntoScheduleConfigs;
use bevy::ecs::schedule::common_conditions::{
    on_message, resource_exists,
};
use bevy::ecs::system::{Commands, Query, Res};
use bevy::ecs::world::World;
use bevy::image::Image;
use bevy::time::{Real, Time};
use bevy::window::{
    CursorIcon, CustomCursor, CustomCursorImage, PrimaryWindow,
    SystemCursorIcon, WindowTheme,
};
use hamlet_core::fynix::Theme;
use hamlet_core::pointer::{
    AskedCursor, Busy, Pointing, WorldPointer,
};
use hamlet_core::ui::frames::FrameNeed;
use hamlet_core::ui::theme::{
    HamletTheme, Palette, ThemeChanged, Themes,
};

pub use self::art::{Inks, face, frames, hot, side};
use crate::appearance::Appearance;

/// The share of a cursor that is left while the hand carries a thing
/// of the world, so that the thing is seen through it.
const FAINT: f32 = 0.4;

pub(crate) fn plugin(app: &mut App) {
    app.init_resource::<FrameNeed>()
        .add_systems(First, draw.run_if(on_message::<ThemeChanged>))
        .add_systems(
            PostUpdate,
            dress
                .run_if(resource_exists::<Cursors>)
                .after(AskedCursor),
        );
}

/// The line a cursor that resizes lies along.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Axis {
    /// West to east.
    Across,
    /// North to south.
    Upright,
    /// North-west to south-east.
    Falling,
    /// South-west to north-east.
    Rising,
}

/// The action the pointer says can be done where it is.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Mode {
    Point,
    /// Over what can be pressed, or a thing of the world that can
    /// be selected.
    Press,
    /// Over what can be taken hold of.
    Grab,
    /// Holding something.
    Carry,
    /// Sliding the ground.
    Slide,
    /// Turning the view.
    Turn,
    /// Over text that can be typed in.
    Write,
    Resize(Axis),
    /// The action asked for is not allowed here.
    Refuse,
    /// The app is about to be busy.
    Wait,
    /// Over what leads somewhere else: a link or a shortcut.
    Link,
    /// What is dropped here is copied.
    Duplicate,
    /// Over what has help to give.
    Help,
    /// Over what has a menu of its own.
    Menu,
    ZoomIn,
    ZoomOut,
}

/// All that the cursor is chosen from.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Facts {
    /// The window is about to be busy.
    pub busy: bool,
    /// What the world asks for.
    pub world: WorldPointer,
    /// The cursor the panels ask for.
    pub asked: Option<SystemCursorIcon>,
}

impl Mode {
    pub fn all() -> Vec<Mode> {
        let mut all = vec![
            Mode::Point,
            Mode::Press,
            Mode::Grab,
            Mode::Carry,
            Mode::Slide,
            Mode::Turn,
            Mode::Write,
        ];
        all.extend(
            [
                Axis::Across,
                Axis::Upright,
                Axis::Falling,
                Axis::Rising,
            ]
            .map(Mode::Resize),
        );
        all.extend([
            Mode::Refuse,
            Mode::Wait,
            Mode::Link,
            Mode::Duplicate,
            Mode::Help,
            Mode::Menu,
            Mode::ZoomIn,
            Mode::ZoomOut,
        ]);
        all
    }

    /// The mode a cursor of the system stands for. None for the
    /// plain arrow and for what means nothing here.
    pub(crate) fn of_system(icon: SystemCursorIcon) -> Option<Mode> {
        use SystemCursorIcon as S;
        Some(match icon {
            S::Pointer | S::Cell | S::Crosshair => Mode::Press,
            S::Grab => Mode::Grab,
            S::Grabbing => Mode::Carry,
            S::Move | S::AllScroll => Mode::Slide,
            S::Text | S::VerticalText => Mode::Write,
            S::EResize | S::WResize | S::EwResize | S::ColResize => {
                Mode::Resize(Axis::Across)
            }
            S::NResize | S::SResize | S::NsResize | S::RowResize => {
                Mode::Resize(Axis::Upright)
            }
            S::NwResize | S::SeResize | S::NwseResize => {
                Mode::Resize(Axis::Falling)
            }
            S::NeResize | S::SwResize | S::NeswResize => {
                Mode::Resize(Axis::Rising)
            }
            S::NoDrop | S::NotAllowed => Mode::Refuse,
            S::Wait | S::Progress => Mode::Wait,
            S::Alias => Mode::Link,
            S::Copy => Mode::Duplicate,
            S::Help => Mode::Help,
            S::ContextMenu => Mode::Menu,
            S::ZoomIn => Mode::ZoomIn,
            S::ZoomOut => Mode::ZoomOut,
            _ => return None,
        })
    }

    /// The mode a part asks for.
    fn of_pointing(pointing: Pointing) -> Mode {
        match pointing {
            Pointing::Press => Mode::Press,
            Pointing::Grab => Mode::Grab,
            Pointing::Carry => Mode::Carry,
            Pointing::Slide => Mode::Slide,
            Pointing::Turn => Mode::Turn,
        }
    }

    /// The mode for `facts`: the window's waiting first, then what
    /// the world asks for over the panels, then the cursor the panels
    /// ask for, then what the world asks for where they ask nothing.
    pub fn choose(facts: &Facts) -> Mode {
        if facts.busy {
            return Mode::Wait;
        }
        facts
            .world
            .first
            .map(Mode::of_pointing)
            .or_else(|| facts.asked.and_then(Mode::of_system))
            .or_else(|| facts.world.then.map(Mode::of_pointing))
            .unwrap_or(Mode::Point)
    }
}

/// The inks of a cursor, from the dark variant of a theme: a light
/// taper and glove with a dark edge, which read over light panels,
/// dark ones and the world alike.
pub fn inks(p: &Palette) -> Inks {
    Inks {
        flame: p.glow_core,
        lamp: p.glow,
        ember: p.particle,
        wax: p.text,
        shade: p.text_pressable,
        brass: p.accent_fill,
        coal: p.danger_glow,
        edge: p.surface,
    }
}

/// The pictures of every mode, and the same again made faint.
#[derive(Resource)]
pub(crate) struct Cursors(Vec<(Mode, [Vec<Handle<Image>>; 2])>);

impl Cursors {
    /// Whether the picture of `mode` has more than one frame.
    fn animated(&self, mode: Mode) -> bool {
        self.0
            .iter()
            .find(|(of, _)| *of == mode)
            .is_some_and(|(_, both)| both[0].len() > 1)
    }

    /// The picture of `mode` at `seconds`, the faint one if `faint`.
    pub(crate) fn at(
        &self,
        mode: Mode,
        seconds: f32,
        faint: bool,
    ) -> Option<&Handle<Image>> {
        let (_, both) = self.0.iter().find(|(of, _)| *of == mode)?;
        let faces = &both[faint as usize];
        // Ten pictures a second.
        faces.get((seconds * 10.0) as usize % faces.len())
    }
}

/// Leaves [`FAINT`] of every pixel of a picture.
fn fade(image: &mut Image) {
    for pixel in image.data.iter_mut().flatten().skip(3).step_by(4) {
        *pixel = (*pixel as f32 * FAINT) as u8;
    }
}

/// Draws every cursor in the shown theme.
pub fn draw(world: &mut World) {
    // The dark variant of the theme picked, in light mode too: drawn
    // from a light palette, the glove would take its near-black ink.
    let night = world
        .get_resource::<Appearance>()
        .zip(world.get_resource::<Themes>())
        .map(|(appearance, themes)| {
            let theme = themes.get(&appearance.pick().theme);
            theme.variants.get(WindowTheme::Dark).palette.clone()
        })
        .unwrap_or_else(|| {
            world.resource::<Theme<HamletTheme>>().0.palette.clone()
        });
    let inks = inks(&night);
    let mut images = world.resource_mut::<Assets<Image>>();
    let cursors = Mode::all()
        .into_iter()
        .map(|mode| {
            let mut faces = |faint: bool| {
                (0..frames(mode))
                    .map(|frame| {
                        let mut image = face(mode, frame, &inks);
                        if faint {
                            fade(&mut image);
                        }
                        images.add(image)
                    })
                    .collect::<Vec<_>>()
            };
            (mode, [faces(false), faces(true)])
        })
        .collect::<Vec<_>>();
    world.insert_resource(Cursors(cursors));
}

/// Shows the cursor of the mode that holds. Fynix puts a cursor of
/// the system on the window each frame it wants one, and that is read
/// here as the panels' asking.
pub(crate) fn dress(
    cursors: Res<Cursors>,
    time: Res<Time<Real>>,
    busy: Option<Res<Busy>>,
    world: Option<Res<WorldPointer>>,
    windows: Query<
        (Entity, Option<&CursorIcon>),
        With<PrimaryWindow>,
    >,
    mut commands: Commands,
    frames: Res<FrameNeed>,
) {
    let world = world.map(|world| *world).unwrap_or_default();
    for (window, shown) in &windows {
        let asked = match shown {
            Some(CursorIcon::System(icon)) => Some(*icon),
            _ => None,
        };
        let mode = Mode::choose(&Facts {
            busy: busy.as_ref().is_some_and(|busy| busy.0),
            world,
            asked,
        });
        let Some(image) =
            cursors.at(mode, time.elapsed_secs(), world.faint)
        else {
            continue;
        };
        if cursors.animated(mode) {
            frames.need();
        }
        let wanted = CursorIcon::Custom(CustomCursor::Image(
            CustomCursorImage {
                handle: image.clone(),
                hotspot: hot(mode),
                ..CustomCursorImage::default()
            },
        ));
        if shown != Some(&wanted) {
            commands.entity(window).try_insert(wanted);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_cursor_the_browser_reports_has_the_mode_that_fits_it() {
        use SystemCursorIcon as S;
        // Each icon bevy_cef's `to_system_cursor_icon` can produce.
        let fits = [
            (S::Default, None),
            (S::Crosshair, Some(Mode::Press)),
            (S::Pointer, Some(Mode::Press)),
            (S::Text, Some(Mode::Write)),
            (S::Wait, Some(Mode::Wait)),
            (S::Help, Some(Mode::Help)),
            (S::EResize, Some(Mode::Resize(Axis::Across))),
            (S::WResize, Some(Mode::Resize(Axis::Across))),
            (S::EwResize, Some(Mode::Resize(Axis::Across))),
            (S::ColResize, Some(Mode::Resize(Axis::Across))),
            (S::NResize, Some(Mode::Resize(Axis::Upright))),
            (S::SResize, Some(Mode::Resize(Axis::Upright))),
            (S::NsResize, Some(Mode::Resize(Axis::Upright))),
            (S::RowResize, Some(Mode::Resize(Axis::Upright))),
            (S::NwResize, Some(Mode::Resize(Axis::Falling))),
            (S::SeResize, Some(Mode::Resize(Axis::Falling))),
            (S::NwseResize, Some(Mode::Resize(Axis::Falling))),
            (S::NeResize, Some(Mode::Resize(Axis::Rising))),
            (S::SwResize, Some(Mode::Resize(Axis::Rising))),
            (S::NeswResize, Some(Mode::Resize(Axis::Rising))),
            (S::AllScroll, Some(Mode::Slide)),
            (S::Move, Some(Mode::Slide)),
            (S::VerticalText, Some(Mode::Write)),
            (S::Cell, Some(Mode::Press)),
            (S::ContextMenu, Some(Mode::Menu)),
            (S::Alias, Some(Mode::Link)),
            (S::Progress, Some(Mode::Wait)),
            (S::NoDrop, Some(Mode::Refuse)),
            (S::Copy, Some(Mode::Duplicate)),
            (S::NotAllowed, Some(Mode::Refuse)),
            (S::ZoomIn, Some(Mode::ZoomIn)),
            (S::ZoomOut, Some(Mode::ZoomOut)),
            (S::Grab, Some(Mode::Grab)),
            (S::Grabbing, Some(Mode::Carry)),
        ];
        for (icon, mode) in fits {
            assert_eq!(Mode::of_system(icon), mode, "{icon:?}");
        }
    }
}
