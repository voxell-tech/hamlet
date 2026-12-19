//! Which agents finished a turn the chief has not read yet.
//!
//! The state is this window's: a realm keeps nothing about what a
//! chief has read. A turn counts as finished when the agent stops
//! being busy, and as read once the chief has the chat in front, at
//! its end, with the window focused. It can be marked unread again.

use std::collections::HashMap;

use bevy::app::{App, PreUpdate};
use bevy::ecs::entity::Entity;
use bevy::ecs::lifecycle::RemovedComponents;
use bevy::ecs::query::With;
use bevy::ecs::resource::Resource;
use bevy::ecs::schedule::IntoScheduleConfigs;
use bevy::ecs::system::{Local, Query, ResMut};
use bevy::ecs::world::World;
use bevy::prelude::{Display, Has};
use bevy::ui::{UiRect, px};
use bevy::window::{PrimaryWindow, Window};
use hamlet_core::client::realm::{Busy, Identity, Left};
use hamlet_core::fynix::dock::DockTree;
use hamlet_core::fynix::views::{FrameProps, row};
use hamlet_core::fynix::{ViewExt, derived, every_frame};
use hamlet_core::panels::{PanelSystems, is_in_front};
use hamlet_core::protocol::client::AgentId;
use hamlet_core::ui::theme::StatusKind;
use hamlet_core::ui::{AnyView, View, with_cx};

use crate::chat::AwayFromEnd;
use crate::convo::Convo;
use crate::hub::{Hub, Sheet, Showing};

pub(crate) fn plugin(app: &mut App) {
    app.init_resource::<Unread>().add_systems(
        PreUpdate,
        (note_finished, mark_read)
            .chain()
            .in_set(PanelSystems::Bind),
    );
}

/// The chief's place in each agent's finished turns: how many turns
/// have finished, and how many of them the chief has read.
#[derive(Resource, Default, PartialEq, Debug)]
pub struct Unread {
    finished: HashMap<AgentId, u64>,
    read: HashMap<AgentId, u64>,
}

impl Unread {
    /// A turn of `agent` finished: one more to read.
    pub fn finish(&mut self, agent: AgentId) {
        *self.finished.entry(agent).or_default() += 1;
    }

    /// Whether `agent` has a finished turn the chief has not read.
    pub fn is_unread(&self, agent: AgentId) -> bool {
        let finished =
            self.finished.get(&agent).copied().unwrap_or(0);
        finished > self.read.get(&agent).copied().unwrap_or(0)
    }

    /// The chief has read everything `agent` finished.
    pub fn read(&mut self, agent: AgentId) {
        let finished =
            self.finished.get(&agent).copied().unwrap_or(0);
        if self.read.get(&agent).copied().unwrap_or(0) < finished {
            self.read.insert(agent, finished);
        }
    }

    /// Marks `agent` unread again, when it has something finished to
    /// read.
    pub fn mark_unread(&mut self, agent: AgentId) {
        let finished =
            self.finished.get(&agent).copied().unwrap_or(0);
        if finished == 0 {
            return;
        }
        if !self.is_unread(agent) {
            self.read.insert(agent, finished - 1);
        }
    }

    /// Whether `agent` finished a turn at all.
    pub fn has_finished(&self, agent: AgentId) -> bool {
        self.finished.get(&agent).copied().unwrap_or(0) > 0
    }
}

/// Whether `agent` has finished a turn the chief has not read, and
/// is not working on another now.
pub(crate) fn is_unread(world: &World, agent: Entity) -> bool {
    let Some(id) = world.get::<Identity>(agent).map(|id| id.0) else {
        return false;
    };
    world.get::<Left>(agent).is_none()
        && world.get::<Busy>(agent).is_none()
        && world
            .get_resource::<Unread>()
            .is_some_and(|unread| unread.is_unread(id))
}

/// Whether `agent` finished a turn the chief could mark unread.
pub(crate) fn has_finished(world: &World, agent: Entity) -> bool {
    let Some(id) = world.get::<Identity>(agent).map(|id| id.0) else {
        return false;
    };
    world
        .get_resource::<Unread>()
        .is_some_and(|unread| unread.has_finished(id))
}

/// Marks `agent` unread again, from the menu.
pub(crate) fn mark_unread(world: &mut World, agent: Entity) {
    if let Some(id) = world.get::<Identity>(agent).map(|id| id.0)
        && let Some(mut unread) = world.get_resource_mut::<Unread>()
    {
        unread.mark_unread(id);
    }
}

/// Marks everything `agent` finished as read, from the menu.
pub(crate) fn mark_read_now(world: &mut World, agent: Entity) {
    if let Some(id) = world.get::<Identity>(agent).map(|id| id.0)
        && let Some(mut unread) = world.get_resource_mut::<Unread>()
    {
        unread.read(id);
    }
}

/// Notes each agent that stops being busy: its turn finished.
fn note_finished(
    mut done: RemovedComponents<Busy>,
    agents: Query<(&Identity, Has<Left>)>,
    mut unread: ResMut<Unread>,
) {
    for entity in done.read() {
        if let Ok((id, left)) = agents.get(entity)
            && !left
        {
            unread.finish(id.0);
        }
    }
}

/// Whether `hub` shows its chat with the chief looking at its end.
fn looking(world: &World, hub: Entity, focused: bool) -> bool {
    if !focused
        || world.get::<Showing>(hub).copied() != Some(Showing::Thread)
        || world.get::<Sheet>(hub).copied() == Some(Sheet::Details)
    {
        return false;
    }
    let away =
        world.get::<AwayFromEnd>(hub).is_some_and(|away| away.0);
    if away {
        return false;
    }
    world.get_resource::<DockTree>().is_none_or(|tree| {
        world
            .get::<Hub>(hub)
            .is_some_and(|hub| is_in_front(tree, &hub.0))
    })
}

/// Marks an agent read while a Hub shows its chat in front, at its
/// end, with the window focused.
///
/// A Hub counts only once it has shown the same chat for a frame,
/// so the scroll it measured is that chat's, not the last one's.
fn mark_read(
    world: &mut World,
    mut shown: Local<HashMap<Entity, Entity>>,
) {
    let focused = world
        .try_query_filtered::<&Window, With<PrimaryWindow>>()
        .is_some_and(|mut windows| {
            windows.iter(world).next().is_some_and(|w| w.focused)
        });
    let mut read = Vec::new();
    let mut now = HashMap::new();
    if let Some(mut hubs) = world.try_query::<(Entity, &Convo)>() {
        for (hub, convo) in hubs.iter(world) {
            now.insert(hub, convo.chat);
            let Some(id) = world.get::<Identity>(convo.agent) else {
                continue;
            };
            let settled = shown.get(&hub) == Some(&convo.chat);
            if settled
                && looking(world, hub, focused)
                && world.resource::<Unread>().is_unread(id.0)
            {
                read.push(id.0);
            }
        }
    }
    *shown = now;
    if read.is_empty() {
        return;
    }
    let mut unread = world.resource_mut::<Unread>();
    for id in read {
        unread.read(id);
    }
}

/// A small round mark of a status that means done, not read yet.
pub(crate) fn dot() -> impl View {
    with_cx(|cx| {
        let fill =
            cx.theme().palette.status.get(StatusKind::Success).solid;
        row(())
            .width(px(6.0))
            .height(px(6.0))
            .radius(3.0)
            .fill(fill)
            .shrink(0.0)
    })
}

/// What a tooltip or a label says of the mark.
pub(crate) fn words() -> &'static str {
    "Done, not read yet"
}

/// Whether the Hub panel `id` shows an agent whose finished turn the
/// chief has not read.
fn hub_unread(world: &World, id: &str) -> bool {
    let Some(hub) = crate::hub::hub_of(world, id) else {
        return false;
    };
    world
        .get::<Convo>(hub)
        .is_some_and(|convo| is_unread(world, convo.agent))
}

/// A dot after the Hub's name on its tab while the agent its chat is
/// with has a finished turn the chief has not read.
pub(crate) fn tab_mark(id: String) -> AnyView {
    with_cx(move |cx| {
        let fill =
            cx.theme().palette.status.get(StatusKind::Success).solid;
        let on = derived(move |world: &World| hub_unread(world, &id))
            .when(every_frame());
        row(())
            .width(px(6.0))
            .height(px(6.0))
            .radius(3.0)
            .fill(fill)
            .shrink(0.0)
            .margin(UiRect::left(px(4.0)))
            .display(on.map(|on| {
                if on { Display::Flex } else { Display::None }
            }))
    })
    .boxed()
}

#[cfg(test)]
mod tests {
    use hamlet_core::client::realm::{first_lead, id_of};
    use hamlet_core::protocol::client::{
        ServerMessage, State as Realm,
    };
    use hamlet_core::testing::realm;

    use super::*;
    use crate::hub::Showing;
    use crate::testing::{hub, panel_app};

    fn state_with(busy: bool) -> Realm {
        let mut state = realm::state();
        for agent in &mut state.agents {
            agent.busy = busy;
        }
        state
    }

    /// A window focused, with only the unread module added.
    fn app() -> App {
        let mut app = panel_app();
        app.add_plugins(plugin);
        app.world_mut().spawn((
            Window {
                focused: true,
                ..Window::default()
            },
            PrimaryWindow,
        ));
        app
    }

    /// Leads a turn: busy, then its end. Answers with the lead.
    fn finished(app: &mut App) -> Entity {
        hamlet_core::client::receive(
            app.world_mut(),
            ServerMessage::State(state_with(true)),
        );
        app.update();
        hamlet_core::client::receive(
            app.world_mut(),
            ServerMessage::State(state_with(false)),
        );
        app.update();
        first_lead(app.world()).unwrap()
    }

    /// Shows `agent`'s chat in `hub`'s Hub.
    fn show(app: &mut App, hub: Entity, agent: Entity) {
        app.world_mut().entity_mut(hub).insert(Convo {
            chat: Entity::PLACEHOLDER,
            agent,
            with: Some("home".into()),
        });
        app.world_mut().entity_mut(hub).insert(Showing::Thread);
    }

    #[test]
    fn a_finished_turn_is_unread_until_read_and_can_be_marked_again()
    {
        let mut unread = Unread::default();
        let id = AgentId(2);
        assert!(!unread.is_unread(id));
        unread.finish(id);
        assert!(unread.is_unread(id));
        unread.read(id);
        assert!(!unread.is_unread(id));
        unread.mark_unread(id);
        assert!(unread.is_unread(id));
        // Nothing finished, nothing to mark.
        let mut fresh = Unread::default();
        fresh.read(id);
        fresh.mark_unread(id);
        assert!(!fresh.is_unread(id));
        assert!(!fresh.has_finished(id));
    }

    #[test]
    fn a_turn_that_finishes_marks_the_agent_unread_until_the_chat_is_in_front()
     {
        let mut app = app();
        let world = app.world_mut();
        hamlet_core::client::receive(
            world,
            ServerMessage::State(state_with(true)),
        );
        app.update();
        let lead = first_lead(app.world()).unwrap();
        assert_eq!(id_of(app.world(), lead), Some(AgentId(2)));
        assert!(!is_unread(app.world(), lead), "working");
        let lead = finished(&mut app);
        assert!(is_unread(app.world(), lead), "its turn ended");
        let hub = hub(&mut app);
        show(&mut app, hub, lead);
        app.update();
        app.update();
        assert!(!is_unread(app.world(), lead), "viewed");
        mark_unread(app.world_mut(), lead);
        assert!(is_unread(app.world(), lead), "marked unread again");
        mark_read_now(app.world_mut(), lead);
        assert!(!is_unread(app.world(), lead), "marked read");
    }

    #[test]
    fn a_chat_scrolled_away_or_details_shown_is_not_read() {
        let mut app = app();
        let lead = finished(&mut app);
        let hub = hub(&mut app);
        show(&mut app, hub, lead);
        app.world_mut().entity_mut(hub).insert(AwayFromEnd(true));
        app.update();
        assert!(is_unread(app.world(), lead), "scrolled away");
        app.world_mut().entity_mut(hub).insert(AwayFromEnd(false));
        app.world_mut().entity_mut(hub).insert(Sheet::Details);
        app.update();
        assert!(is_unread(app.world(), lead), "details, not chat");
        app.world_mut().entity_mut(hub).remove::<Sheet>();
        app.update();
        assert!(!is_unread(app.world(), lead));
    }

    #[test]
    fn an_unfocused_window_does_not_mark_a_chat_read() {
        let mut app = app();
        let lead = finished(&mut app);
        let hub = hub(&mut app);
        show(&mut app, hub, lead);
        let mut windows = app
            .world_mut()
            .query_filtered::<&mut Window, With<PrimaryWindow>>();
        let mut window = windows.single_mut(app.world_mut()).unwrap();
        window.focused = false;
        app.update();
        assert!(is_unread(app.world(), lead));
    }

    #[test]
    fn a_working_agent_is_not_marked_unread() {
        let mut app = app();
        let lead = finished(&mut app);
        assert!(is_unread(app.world(), lead));
        hamlet_core::client::receive(
            app.world_mut(),
            ServerMessage::State(state_with(true)),
        );
        app.update();
        assert!(!is_unread(app.world(), lead));
    }

    #[test]
    fn a_tab_marks_a_hub_whose_agent_finished_an_unread_turn() {
        let mut app = app();
        let lead = finished(&mut app);
        let hub = hub(&mut app);
        show(&mut app, hub, lead);
        let hub_id = app.world().get::<Hub>(hub).unwrap().0.clone();
        // The chief is looking at it: not unread.
        app.update();
        app.update();
        assert!(!hub_unread(app.world(), &hub_id));
        mark_unread(app.world_mut(), lead);
        assert!(hub_unread(app.world(), &hub_id));
    }
}
