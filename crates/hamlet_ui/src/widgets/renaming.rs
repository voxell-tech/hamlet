//! A field a new name is typed in, in the place of the name. Enter
//! keeps the name; Escape, or the keyboard leaving the field, drops
//! it. The panel marks its field with a component of its own, `F`.

use bevy::ecs::component::Component;
use bevy::ecs::entity::Entity;
use bevy::ecs::hierarchy::{ChildOf, Children};
use bevy::ecs::query::{Added, With};
use bevy::ecs::system::{Query, Res, ResMut, SystemParam};
use bevy::ecs::world::World;
use bevy::input::ButtonInput;
use bevy::input::keyboard::KeyCode;
use bevy::input_focus::{FocusCause, InputFocus};
use bevy::text::EditableText;

/// Puts the keyboard in a new field.
pub fn focus_new<F: Component>(
    fields: Query<&Children, Added<F>>,
    texts: Query<(), With<EditableText>>,
    mut focus: ResMut<InputFocus>,
) {
    for children in &fields {
        if let Some(&text) =
            children.iter().find(|&&kid| texts.contains(kid))
        {
            focus.set(text, FocusCause::Navigated);
        }
    }
}

/// Whether the keyboard is in a field, as it is when Enter commits
/// one: a press elsewhere takes it out first.
pub fn is_entered<F: Component>(world: &World) -> bool {
    world
        .get_resource::<InputFocus>()
        .and_then(InputFocus::get)
        .and_then(|input| world.get::<ChildOf>(input))
        .is_some_and(|parent| {
            world.get::<F>(parent.parent()).is_some()
        })
}

/// The keyboard, and the fields it may be in.
#[derive(SystemParam)]
pub struct NameKeys<'w, 's, F: Component> {
    keys: Res<'w, ButtonInput<KeyCode>>,
    focus: Res<'w, InputFocus>,
    fields: Query<'w, 's, Entity, With<F>>,
    parents: Query<'w, 's, &'static ChildOf>,
}

impl<F: Component> NameKeys<'_, '_, F> {
    pub fn is_escaped(&self) -> bool {
        self.keys.just_pressed(KeyCode::Escape)
    }

    /// Whether the keyboard is in a field.
    pub fn is_inside(&self) -> bool {
        self.focus.get().is_some_and(|input| {
            self.fields.contains(input)
                || self
                    .parents
                    .iter_ancestors(input)
                    .any(|above| self.fields.contains(above))
        })
    }

    /// Whether the name in an open field is dropped.
    pub fn is_dropped(&self) -> bool {
        !self.fields.is_empty()
            && (self.is_escaped() || !self.is_inside())
    }
}
