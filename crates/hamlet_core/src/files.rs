//! Asking the Files panel to open a file.

use std::path::PathBuf;

use bevy::ecs::entity::Entity;
use bevy::ecs::event::Event;
use bevy::ecs::resource::Resource;

/// Opens `path` in the Files panel on `hamlet`, read-only when the
/// file is outside the folders the hamlet works on.
#[derive(Event, Clone, Debug, PartialEq)]
pub struct OpenInFiles {
    pub hamlet: Entity,
    pub path: PathBuf,
    pub readonly: bool,
}

/// Present while a Files panel is added to the window to handle
/// [`OpenInFiles`].
#[derive(Resource, Default)]
pub struct FilesPanel;
