//! The window's state and requests over the client protocol.

pub mod chats;
pub mod connection;
pub mod devices;
pub mod files;
pub mod images;
pub mod imports;
mod index;
pub mod link;
pub mod messages;
pub mod names;
pub mod outbox;
pub mod realm;
pub mod terminals;
pub mod waits;

use std::path::PathBuf;

use bevy_app::{App, Plugin};
use bevy_ecs::prelude::*;
pub use connection::{Connection, Server};
use hamlet_protocol::client as protocol;
use hamlet_protocol::client::discovery::ServerAddress;
use tokio::runtime::Handle;

/// The window's state, request routing and connection plugins.
pub struct ClientPlugin {
    pub server: Option<ServerAddress>,
}

impl Plugin for ClientPlugin {
    fn build(&self, app: &mut App) {
        realm::register(app.world_mut());
        app.world_mut().register_component::<waits::Waiting>();
        app.world_mut().register_component::<waits::RaisedBy>();
        app.world_mut().register_component::<waits::Needs>();
        if let Some(server) = &self.server {
            app.insert_resource(Server(server.clone()));
        }
        app.init_resource::<realm::Chief>()
            .init_resource::<realm::RealmBylaws>()
            .init_resource::<realm::Confinement>()
            .init_resource::<realm::Settings>()
            .init_resource::<realm::Providers>()
            .init_resource::<realm::Grants>()
            .init_resource::<realm::Actions>()
            .init_resource::<realm::Skills>()
            .init_resource::<realm::Closed>()
            .add_plugins((
                index::plugin,
                names::plugin,
                messages::plugin,
                chats::plugin,
                connection::plugin,
                files::plugin,
                images::plugin,
                imports::plugin,
                terminals::plugin,
                devices::plugin,
            ));
    }
}

/// The server asks this window to act on an agent's page. The window
/// answers with a `web` message in the [`outbox::Outbox`].
#[derive(Event, Clone, Debug)]
pub struct WebAsked(pub protocol::WebAsk);

/// The async runtime shared with the window's connection.
#[derive(Resource, Clone)]
pub struct Tokio(pub Handle);

/// The folder for this window's layout, size and theme.
#[derive(Resource, Clone, Debug)]
pub struct ViewFolder(pub PathBuf);

/// One frame of the server's state or a request's answer.
pub fn receive(world: &mut World, message: protocol::ServerMessage) {
    messages::receive(world, &message);
    match message {
        protocol::ServerMessage::State(state) => {
            realm::state(world, state);
        }
        protocol::ServerMessage::Change(changes) => {
            realm::changes(world, changes);
        }
        protocol::ServerMessage::Terminal(output) => {
            terminals::receive(world, output);
        }
        protocol::ServerMessage::Web(ask) => {
            world.trigger(WebAsked(ask));
        }
        message @ (protocol::ServerMessage::Transcript(_)
        | protocol::ServerMessage::Turn(_)) => {
            chats::receive(world, message);
        }
        protocol::ServerMessage::Welcome(welcome) => {
            devices::welcomed(world, welcome);
        }
        protocol::ServerMessage::Fault(fault)
            if fault.to.is_none() =>
        {
            devices::faulted(world, fault.text);
        }
        protocol::ServerMessage::Paired(paired) => {
            devices::paired(world, paired);
        }
        protocol::ServerMessage::Invitation(invitation) => {
            devices::invited(world, invitation);
        }
        _ => {}
    }
}
