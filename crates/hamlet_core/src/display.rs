//! How the window draws: whether it waits for the display, the most
//! frames a second, and how often it updates.

use std::time::Duration;

use bevy::app::App;
use bevy::ecs::resource::Resource;
use bevy::state::app::AppExtStates;
use bevy::state::state::{ComputedStates, States};
use hamlet_ui::frames::FrameNeed;
use serde::{Deserialize, Serialize};

pub fn plugin(app: &mut App) {
    app.init_state::<WorldPace>()
        .init_state::<WebPace>()
        .init_state::<Interaction>()
        .init_state::<UiPace>()
        .init_state::<WindowFocus>()
        .add_computed_state::<Pacing>()
        .init_resource::<FrameNeed>();
}

/// How often the visible realm needs frames.
#[derive(
    States, Clone, Copy, PartialEq, Eq, Hash, Debug, Default,
)]
pub enum WorldPace {
    #[default]
    Hidden,
    Near,
    Far,
}

/// Whether a Web page is visible.
#[derive(
    States, Clone, Copy, PartialEq, Eq, Hash, Debug, Default,
)]
pub enum WebPace {
    #[default]
    Hidden,
    Shown,
}

/// Whether input needs display-rate frames.
#[derive(
    States, Clone, Copy, PartialEq, Eq, Hash, Debug, Default,
)]
pub enum Interaction {
    #[default]
    Idle,
    Active,
}

/// Whether visible UI needs frames for an animation or timer.
#[derive(
    States, Clone, Copy, PartialEq, Eq, Hash, Debug, Default,
)]
pub enum UiPace {
    #[default]
    Idle,
    Busy,
}

/// Whether the window has the focus.
#[derive(
    States, Clone, Copy, PartialEq, Eq, Hash, Debug, Default,
)]
pub enum WindowFocus {
    #[default]
    Focused,
    Unfocused,
}

/// How often the window draws.
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub enum Pacing {
    Sleeping,
    Behind,
    Thirty,
    Interactive,
}

impl ComputedStates for Pacing {
    type SourceStates =
        (WorldPace, WebPace, Interaction, UiPace, WindowFocus);

    fn compute(
        (world, web, interaction, ui, focus): Self::SourceStates,
    ) -> Option<Self> {
        let web = web == WebPace::Shown;
        let ui = ui == UiPace::Busy;
        let visible = web || world != WorldPace::Hidden || ui;
        let interactive = focus == WindowFocus::Focused
            && interaction == Interaction::Active
            && (web || world != WorldPace::Far);
        Some(if interactive {
            Self::Interactive
        } else if !visible {
            Self::Sleeping
        } else if focus == WindowFocus::Unfocused && !web {
            Self::Behind
        } else {
            Self::Thirty
        })
    }
}

/// Whether the window waits for the display before it shows each
/// frame, so that no frame shows torn. On unless the chief turned it
/// off.
#[derive(Resource, Clone, Copy, PartialEq, Eq, Debug)]
pub struct Vsync(pub bool);

impl Default for Vsync {
    fn default() -> Self {
        Self(true)
    }
}

/// The most frames a second the window draws.
#[derive(
    Resource,
    Clone,
    Copy,
    PartialEq,
    Eq,
    Debug,
    Default,
    Serialize,
    Deserialize,
)]
#[serde(rename_all = "lowercase")]
pub enum FrameCap {
    /// As fast as the screen and the work allow.
    #[default]
    Display,
    Sixty,
    Thirty,
}

impl FrameCap {
    pub const ALL: [Self; 3] =
        [Self::Display, Self::Sixty, Self::Thirty];

    pub fn name(self) -> &'static str {
        match self {
            Self::Display => "Display",
            Self::Sixty => "60 fps",
            Self::Thirty => "30 fps",
        }
    }

    /// The time one frame takes at the cap, if there is one.
    pub fn interval(self) -> Option<Duration> {
        match self {
            Self::Display => None,
            Self::Sixty => Some(Duration::from_secs_f64(1.0 / 60.0)),
            Self::Thirty => Some(Duration::from_secs_f64(1.0 / 30.0)),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn pacing(
        world: WorldPace,
        web: WebPace,
        interaction: Interaction,
    ) -> Pacing {
        Pacing::compute((
            world,
            web,
            interaction,
            UiPace::Idle,
            WindowFocus::Focused,
        ))
        .unwrap()
    }

    #[test]
    fn pacing_uses_the_highest_visible_need() {
        assert_eq!(
            pacing(
                WorldPace::Hidden,
                WebPace::Hidden,
                Interaction::Idle,
            ),
            Pacing::Sleeping
        );
        assert_eq!(
            pacing(
                WorldPace::Near,
                WebPace::Hidden,
                Interaction::Idle,
            ),
            Pacing::Thirty
        );
        assert_eq!(
            pacing(
                WorldPace::Near,
                WebPace::Hidden,
                Interaction::Active,
            ),
            Pacing::Interactive
        );
        assert_eq!(
            pacing(
                WorldPace::Far,
                WebPace::Hidden,
                Interaction::Active,
            ),
            Pacing::Thirty
        );
        assert_eq!(
            pacing(
                WorldPace::Hidden,
                WebPace::Shown,
                Interaction::Active,
            ),
            Pacing::Interactive
        );
    }

    #[test]
    fn ui_motion_and_focus_shape_the_pace() {
        let pace = |world, web, interaction, ui, focus| {
            Pacing::compute((world, web, interaction, ui, focus))
                .unwrap()
        };
        assert_eq!(
            pace(
                WorldPace::Hidden,
                WebPace::Hidden,
                Interaction::Idle,
                UiPace::Busy,
                WindowFocus::Focused,
            ),
            Pacing::Thirty
        );
        assert_eq!(
            pace(
                WorldPace::Hidden,
                WebPace::Hidden,
                Interaction::Active,
                UiPace::Busy,
                WindowFocus::Focused,
            ),
            Pacing::Interactive
        );
        assert_eq!(
            pace(
                WorldPace::Near,
                WebPace::Hidden,
                Interaction::Idle,
                UiPace::Idle,
                WindowFocus::Unfocused,
            ),
            Pacing::Behind
        );
        assert_eq!(
            pace(
                WorldPace::Far,
                WebPace::Hidden,
                Interaction::Active,
                UiPace::Busy,
                WindowFocus::Unfocused,
            ),
            Pacing::Behind
        );
        assert_eq!(
            pace(
                WorldPace::Hidden,
                WebPace::Shown,
                Interaction::Idle,
                UiPace::Idle,
                WindowFocus::Unfocused,
            ),
            Pacing::Thirty
        );
    }
}
