use std::sync::Arc;

use hamlet_protocol::client::{
    DeviceLevel, DeviceRequest, ReplyKind, ServerMessage,
};
use serde_json::{Value, json};
use tokio::sync::Semaphore;

use crate::app::clock;
use crate::clients::connection::Event;
use crate::clients::handlers::ClientEvent;
use crate::society::devices::{self, Level};
use crate::testing::Served;

const ID: &str = "6f1d1a8e-4b0c-4a53-9e3e-0b9f2d6c7a11";

/// Has the client send `message` as the loop reads it.
fn send(served: &mut Served, message: &Value) {
    let permit = Arc::new(Semaphore::new(1024))
        .try_acquire_many_owned(1)
        .unwrap();
    served.run(ClientEvent(Event::Message(
        1,
        message.to_string(),
        permit,
    )));
}

/// Makes the client a connection that has said nothing yet.
fn stranger(served: &mut Served) {
    let mut core = served.core();
    let mut found = core.connection(1).unwrap();
    found.welcomed = false;
    found.refused = false;
    found.device = None;
    found.level = Level::View;
}

fn invite(served: &mut Served, level: Level) -> String {
    served
        .core()
        .clients
        .pairings
        .invite(level, clock::now())
        .unwrap()
        .0
}

fn pair(code: &str, name: &str) -> Value {
    json!({"type": "pair", "v": "0.1.0", "code": code, "name": name})
}

#[tokio::test]
async fn a_device_pairs_once_and_is_welcomed_with_its_level() {
    let mut served = Served::new();
    stranger(&mut served);
    let code = invite(&mut served, Level::Chat);
    send(&mut served, &pair(&code, "iPhone"));
    let (sent, closed) = served.sent_and_closed();
    assert!(closed.is_empty(), "{closed:?}");
    let kinds = sent
        .iter()
        .map(|message| match message {
            ServerMessage::Paired(_) => "paired",
            ServerMessage::Welcome(_) => "welcome",
            ServerMessage::State(_) => "state",
            _ => "other",
        })
        .collect::<Vec<_>>();
    assert_eq!(
        &kinds[..3],
        ["paired", "welcome", "state"],
        "{kinds:?}"
    );
    let ServerMessage::Paired(paired) = &sent[0] else {
        unreachable!()
    };
    assert_eq!(paired.token.len(), 64);
    assert_eq!(paired.level, DeviceLevel::Chat);
    let ServerMessage::State(state) = &sent[2] else {
        unreachable!()
    };
    assert_eq!(state.devices.len(), 2);
    assert!(state.devices[0].local);
    assert!(state.devices[1].online);
    // Only its hash is kept.
    let hashed = devices::hash(&paired.token);
    let mut core = served.core();
    let db = core.realm.store().connection();
    assert!(devices::by_token(db, &hashed).unwrap().is_some());
    // The code worked once.
    stranger(&mut served);
    send(&mut served, &pair(&code, "iPad"));
    let (_, closed) = served.sent_and_closed();
    assert_eq!(closed, [4003]);
}

#[tokio::test]
async fn a_wrong_code_closes_the_connection_with_4003() {
    let mut served = Served::new();
    stranger(&mut served);
    send(&mut served, &pair("NOPE2222", "iPhone"));
    let (_, closed) = served.sent_and_closed();
    assert_eq!(closed, [4003]);
}

#[tokio::test]
async fn a_name_that_is_taken_is_refused_and_the_code_stays_good() {
    let mut served = Served::new();
    let local = {
        let mut core = served.core();
        let db = core.realm.store().connection();
        devices::local(db).unwrap().unwrap().name
    };
    stranger(&mut served);
    let code = invite(&mut served, Level::View);
    send(&mut served, &pair(&code, &local));
    let (sent, closed) = served.sent_and_closed();
    assert!(closed.is_empty(), "the connection stays: {closed:?}");
    let ServerMessage::Fault(fault) = &sent[0] else {
        panic!("a fault: {sent:#?}");
    };
    assert!(
        fault.text.contains(&format!("{local} 2")),
        "{}",
        fault.text
    );
    send(&mut served, &pair(&code, "Another"));
    let sent = served.sent();
    assert!(
        sent.iter().any(|m| matches!(m, ServerMessage::Paired(_)))
    );
}

#[tokio::test]
async fn a_message_above_the_level_is_answered_and_the_connection_stays()
 {
    let mut served = Served::new();
    stranger(&mut served);
    let code = invite(&mut served, Level::Chat);
    send(&mut served, &pair(&code, "iPhone"));
    served.sent();
    send(
        &mut served,
        &json!({"type": "device", "kind": "invite", "id": ID, "level": "view"}),
    );
    let (sent, closed) = served.sent_and_closed();
    assert!(closed.is_empty());
    let ServerMessage::Reply(reply) = &sent[0] else {
        panic!("a reply: {sent:#?}");
    };
    assert_eq!(reply.kind, ReplyKind::Error);
    assert_eq!(reply.text, "This device may only chat.");
}

#[tokio::test]
async fn the_connection_token_is_the_local_full_device() {
    let mut served = Served::new();
    stranger(&mut served);
    let token =
        served.core().credentials.connection_token().to_owned();
    send(
        &mut served,
        &json!({"type": "hello", "v": "0.1.0", "token": token}),
    );
    let sent = served.sent();
    let Some(ServerMessage::Welcome(welcome)) = sent.first() else {
        panic!("a welcome first: {sent:#?}");
    };
    assert_eq!(welcome.level, DeviceLevel::Full);
}

#[tokio::test]
async fn a_revoked_device_is_refused_and_its_open_connection_closes()
{
    let mut served = Served::new();
    stranger(&mut served);
    let code = invite(&mut served, Level::Full);
    send(&mut served, &pair(&code, "iPhone"));
    let sent = served.sent();
    let ServerMessage::Paired(paired) = &sent[0] else {
        panic!("paired: {sent:#?}");
    };
    let (token, device) = (paired.token.clone(), paired.device);
    // The device asks for its own revocation, through the handler.
    served
        .core()
        .device(
            1,
            DeviceRequest::Revoke {
                device,
                id: serde_json::from_value(json!(ID)).unwrap(),
            },
        )
        .unwrap();
    served.settle();
    let (_, closed) = served.sent_and_closed();
    assert_eq!(closed, [4005]);
    stranger(&mut served);
    send(
        &mut served,
        &json!({"type": "hello", "v": "0.1.0", "token": token}),
    );
    let (_, closed) = served.sent_and_closed();
    assert_eq!(closed, [4001]);
}
