//! What the widget and panel systems tell the window they need frames
//! for.

use std::sync::atomic::{AtomicBool, Ordering};

use bevy::app::App;
use bevy::ecs::resource::Resource;

pub fn plugin(app: &mut App) {
    app.init_resource::<FrameNeed>();
}

/// A one-frame request to keep drawing.
#[derive(Resource)]
pub struct FrameNeed(AtomicBool);

impl Default for FrameNeed {
    fn default() -> Self {
        Self(AtomicBool::new(false))
    }
}

impl FrameNeed {
    /// Asks for another frame after this one.
    pub fn need(&self) {
        self.0.store(true, Ordering::Release);
    }

    /// Takes the request for the frame just run.
    pub fn take(&self) -> bool {
        self.0.swap(false, Ordering::AcqRel)
    }
}
