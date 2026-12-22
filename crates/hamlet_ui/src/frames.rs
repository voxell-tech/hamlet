//! What the widget and panel systems tell the window they need frames
//! for.

use std::sync::atomic::{AtomicBool, Ordering};

use bevy::app::App;
use bevy::ecs::resource::Resource;

pub fn plugin(app: &mut App) {
    app.init_resource::<FrameNeed>();
}

/// A one-frame request to keep drawing, or a timed task that asks for
/// a low-power wake until its deadline clears.
#[derive(Resource)]
pub struct FrameNeed {
    now: AtomicBool,
    later: AtomicBool,
}

impl Default for FrameNeed {
    fn default() -> Self {
        Self {
            now: AtomicBool::new(false),
            later: AtomicBool::new(false),
        }
    }
}

impl FrameNeed {
    /// Asks for another frame after this one.
    pub fn need(&self) {
        self.now.store(true, Ordering::Release);
    }

    /// Asks for a low-power wake until a timed task is done.
    pub fn later(&self) {
        self.later.store(true, Ordering::Release);
    }

    /// Takes the immediate-frame request for the frame just run.
    pub fn take(&self) -> bool {
        self.now.swap(false, Ordering::AcqRel)
    }

    /// Takes the timed-wake request for the frame just run.
    pub fn take_later(&self) -> bool {
        self.later.swap(false, Ordering::AcqRel)
    }
}
