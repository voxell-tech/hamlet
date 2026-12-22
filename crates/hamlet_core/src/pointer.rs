//! What the parts ask of the pointer the window draws, beside what
//! the panels under it ask for.

use bevy::ecs::resource::Resource;
use bevy::ecs::schedule::SystemSet;

/// A way of drawing the pointer that a part asks for.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Pointing {
    /// Over something that takes a click.
    Press,
    /// Over something that can be taken hold of.
    Grab,
    /// Holding something.
    Carry,
    /// Sliding the ground.
    Slide,
    /// Turning the view.
    Turn,
}

/// What the world asks of the pointer: `first` over what the panels
/// ask for, `then` only where they ask for nothing.
#[derive(Resource, Clone, Copy, Debug, Default, PartialEq)]
pub struct WorldPointer {
    pub first: Option<Pointing>,
    pub then: Option<Pointing>,
    /// The pointer is drawn faint, so that what it holds is seen
    /// through it.
    pub faint: bool,
}

/// The window is about to be busy: the pointer waits, over all else.
#[derive(Resource, Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Busy(pub bool);

/// Where, in `PostUpdate`, the cursor the panels ask for is settled,
/// before the window draws its own pointer from it.
#[derive(SystemSet, Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub struct AskedCursor;
