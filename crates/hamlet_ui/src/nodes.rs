//! What a panel's node is made with.
//!
//! Bevy keeps a table and a list of transitions for each set of
//! components a node has ever had, and never frees one. A component
//! added once the node is made leaves behind a set that every node
//! passed through, with room for all of them.

use bevy::a11y::AccessibilityNode;
use bevy::app::{App, Inherited, Plugin, Propagate};
use bevy::ecs::bundle::Bundle;
use bevy::ecs::hierarchy::{ChildOf, Children};
use bevy::ecs::observer::ObservedBy;
use bevy::ecs::world::World;
use bevy::input_focus::tab_navigation::TabIndex;
use bevy::picking::Pickable;
use bevy::picking::hover::Hovered;
use bevy::ui::{
    BackgroundGradient, BoxShadow, CalculatedClip,
    ComputedUiRenderTargetInfo, ComputedUiTargetCamera, GlobalZIndex,
    Node, Outline, OverrideClip, ZIndex,
};
use bevy_fynix::EntityCursor;
use bevy_fynix::patch::{Paint, Rounding};

/// Makes a node with what Bevy and fynix add to nearly every one.
/// Added before Bevy's own plugins, it also keeps the transitions
/// short: each list is as long as the highest id in it, and ids are
/// given in the order they are asked for.
pub struct NodesPlugin;

impl Plugin for NodesPlugin {
    fn build(&self, app: &mut App) {
        // The values Bevy takes a node without them to have, so they
        // change nothing until the node has a parent or a camera.
        app.register_required_components_with::<
            Node,
            Inherited<ComputedUiTargetCamera>,
        >(|| Inherited(ComputedUiTargetCamera::default()))
            .register_required_components_with::<
                Node,
                Inherited<ComputedUiRenderTargetInfo>,
            >(|| Inherited(ComputedUiRenderTargetInfo::default()))
            .register_required_components::<Node, Paint>()
            .register_required_components::<Node, Rounding>();

        let world = app.world_mut();
        number::<Node>(world);
        number::<ChildOf>(world);
        number::<Children>(world);
        number::<Inherited<ComputedUiTargetCamera>>(world);
        number::<Inherited<ComputedUiRenderTargetInfo>>(world);
        number::<Propagate<ComputedUiTargetCamera>>(world);
        number::<Propagate<ComputedUiRenderTargetInfo>>(world);
        number::<ComputedUiTargetCamera>(world);
        number::<ComputedUiRenderTargetInfo>(world);
        number::<CalculatedClip>(world);
        number::<OverrideClip>(world);
        number::<Paint>(world);
        number::<Rounding>(world);
        number::<ZIndex>(world);
        number::<GlobalZIndex>(world);
        number::<Outline>(world);
        number::<BoxShadow>(world);
        number::<BackgroundGradient>(world);
        number::<Pickable>(world);
        number::<Hovered>(world);
        number::<EntityCursor>(world);
        number::<TabIndex>(world);
        number::<ObservedBy>(world);
        number::<AccessibilityNode>(world);
    }
}

/// Gives a bundle the next free id.
fn number<B: Bundle>(world: &mut World) {
    world.register_bundle::<B>();
}
