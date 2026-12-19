//! Dictated words put in the chat they were started in, and the
//! terms they are spelled by.

use bevy::ecs::entity::Entity;
use bevy::ecs::query::{With, Without};
use bevy::ecs::world::World;
use bevy::input_focus::InputFocus;
use bevy::text::EditableText;
use hamlet_core::client::realm::{Identity, Left, shown_of};
use hamlet_core::fynix::views::RichField;

use super::{field, focus, suggestions};
use crate::convo;

/// The most agent names in a vocabulary.
const MOST_NAMES: usize = 30;

/// Where dictated words went.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Placed {
    /// At the caret of the field.
    Typed,
    /// At the end of the chat's draft, as its field is not there.
    Drafted,
    /// Nowhere: the Hub or the chat is gone.
    Lost,
}

/// Puts `text` in `chat`'s field of `hub` as typing does, or in its
/// draft; never in the field of another chat the Hub has turned to.
pub(crate) fn insert(
    world: &mut World,
    hub: Entity,
    chat: Entity,
    text: &str,
) -> Placed {
    if world.get_entity(hub).is_err()
        || world.get_entity(chat).is_err()
    {
        return Placed::Lost;
    }
    match field::dictate(world, hub, chat, text) {
        true => {
            refocus(world, hub);
            Placed::Typed
        }
        false => Placed::Drafted,
    }
}

/// Focuses `hub`'s field, if it shows one and the focus is not in
/// another text field.
pub(crate) fn refocus(world: &mut World, hub: Entity) {
    let elsewhere = world
        .get_resource::<InputFocus>()
        .and_then(InputFocus::get)
        .and_then(|node| {
            let entity = world.get_entity(node).ok()?;
            let is_text = entity.contains::<RichField>()
                || entity.contains::<EditableText>();
            Some(
                is_text
                    && crate::hub::holding(world, node) != Some(hub),
            )
        })
        .unwrap_or(false);
    if !elsewhere && field::is_mounted(world, hub) {
        focus(world, hub);
    }
}

/// The terms whisper should spell right in `hub`'s chat, most
/// wanted first: the names of the chat's agent and of the others,
/// and the commands.
pub(crate) fn vocabulary(
    world: &mut World,
    hub: Entity,
) -> Vec<String> {
    let own = convo::agent_of(world, hub);
    let mut agents = world
        .query_filtered::<Entity, (With<Identity>, Without<Left>)>();
    let mut others = agents
        .iter(world)
        .filter(|agent| *agent != own)
        .collect::<Vec<_>>();
    others.sort();
    let mut names = world
        .get::<Identity>(own)
        .map(|_| own)
        .into_iter()
        .chain(others)
        .map(|agent| shown_of(world, agent))
        .filter(|name| !name.trim().is_empty())
        .collect::<Vec<_>>();
    names.truncate(MOST_NAMES);
    names.extend(
        suggestions::commands::names().map(|name| format!("/{name}")),
    );
    names
}

#[cfg(test)]
mod tests {
    use bevy::app::App;
    use bevy::ecs::query::With;
    use bevy::input_focus::{FocusCause, InputFocus};
    use bevy::text::EditableText;
    use hamlet_core::client::realm::shown_of;
    use hamlet_core::fynix::views::{Caret, Piece, RichField};

    use super::super::{ChatField, Draft};
    use super::*;
    use crate::testing::{
        composer_app as composer, convo as seated, seat_hand,
    };

    fn field_node(app: &mut App) -> Entity {
        let world = app.world_mut();
        world
            .query_filtered::<Entity, With<RichField>>()
            .single(world)
            .unwrap()
    }

    fn typed(app: &mut App) -> String {
        let node = field_node(app);
        app.world().get::<RichField>(node).unwrap().plain().text
    }

    fn kept(app: &App, hub: Entity, chat: Entity) -> String {
        field::draft_of(app.world(), hub, chat)
            .into_iter()
            .map(|piece| match piece {
                Piece::Text(text) => text,
                Piece::Atom(_) => String::new(),
            })
            .collect()
    }

    #[test]
    fn words_go_to_the_field_of_the_chat_it_holds_and_focus_it() {
        let (mut app, hub) = composer();
        let chat = seated(&app).chat;
        let node = field_node(&mut app);
        let mut field =
            app.world_mut().get_mut::<RichField>(node).unwrap();
        field.set_content([Piece::Text("Ask there".into())]);
        field.set_caret(Caret::Offset(3));
        app.update();

        // The edit is queued on the field, and applied on its text's
        // layout, which a window draws and this test does not.
        assert_eq!(
            insert(app.world_mut(), hub, chat, "Ada, hello"),
            Placed::Typed
        );
        app.update();
        app.update();

        assert_eq!(
            app.world().resource::<InputFocus>().get(),
            Some(node)
        );
        assert_eq!(kept(&app, hub, chat), "Ask there");
    }

    #[test]
    fn a_space_separates_dictated_words_from_what_precedes_them() {
        assert_eq!(field::lead(None), "");
        assert_eq!(field::lead(Some(' ')), "");
        assert_eq!(field::lead(Some('\n')), "");
        assert_eq!(field::lead(Some('k')), " ");
        assert_eq!(field::lead(Some('.')), " ");
    }

    #[test]
    fn a_text_field_elsewhere_keeps_the_focus_it_has() {
        let (mut app, hub) = composer();
        let chat = seated(&app).chat;
        let other =
            app.world_mut().spawn(EditableText::default()).id();
        app.world_mut()
            .resource_mut::<InputFocus>()
            .set(other, FocusCause::Pressed);
        insert(app.world_mut(), hub, chat, "hello");
        app.update();
        assert_eq!(
            app.world().resource::<InputFocus>().get(),
            Some(other)
        );
    }

    #[test]
    fn words_for_a_chat_the_hub_turned_from_wait_in_its_draft() {
        let (mut app, hub) = composer();
        let ada_chat = seated(&app).chat;
        seat_hand(&mut app);
        app.update();
        app.update();
        let hand_chat = seated(&app).chat;
        assert_ne!(ada_chat, hand_chat);
        let node = field_node(&mut app);
        app.world_mut()
            .get_mut::<RichField>(node)
            .unwrap()
            .set_content([Piece::Text("Mine".into())]);
        app.update();

        let world = app.world_mut();
        assert_eq!(
            insert(world, hub, ada_chat, "one"),
            Placed::Drafted
        );
        assert_eq!(
            insert(world, hub, ada_chat, "two"),
            Placed::Drafted
        );
        app.update();

        assert_eq!(typed(&mut app), "Mine", "the shown chat's field");
        assert_eq!(kept(&app, hub, ada_chat), "one two");
        assert_eq!(kept(&app, hub, hand_chat), "Mine");
        assert!(!app.world().get::<Draft>(hub).unwrap().focus);
    }

    #[test]
    fn words_for_a_hub_that_closed_are_lost() {
        let (mut app, hub) = composer();
        let chat = seated(&app).chat;
        app.world_mut().despawn(hub);
        assert_eq!(
            insert(app.world_mut(), hub, chat, "hello"),
            Placed::Lost
        );
    }

    #[test]
    fn the_vocabulary_is_the_chats_agent_then_the_others_then_the_commands()
     {
        let (mut app, hub) = composer();
        let own = convo::agent_of(app.world(), hub);
        let own = shown_of(app.world(), own);
        let terms = vocabulary(app.world_mut(), hub);
        assert_eq!(terms.first(), Some(&own));
        assert!(
            terms.iter().filter(|term| **term == own).count() == 1
        );
        assert!(terms.contains(&"/compact".to_string()));
        let at = terms.iter().position(|term| term.starts_with('/'));
        assert!(terms[..at.unwrap()].len() >= 2, "{terms:?}");
        // The chat's field is a field of this Hub, and no other.
        let of = app
            .world_mut()
            .query::<&ChatField>()
            .single(app.world())
            .unwrap()
            .0;
        assert_eq!(of, hub);
    }
}
