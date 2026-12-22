use std::sync::Arc;

use base64::Engine as _;
use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use hamlet_protocol::client::{
    DeviceId, DeviceLevel, DeviceRequest, ReplyKind, ServerMessage,
};
use hamlet_tls::DeviceKey;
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

/// Makes the client a connection that has said nothing yet, with what
/// the server sends before a hello (the state at start) read and
/// dropped once it is sent.
fn stranger(served: &mut Served) {
    // The start-up state is sent once the app settles.
    served.settle();
    served.sent_and_closed();
    let mut core = served.core();
    let mut found = core.connection(1).unwrap();
    found.welcomed = false;
    found.refused = false;
    found.challenge = None;
    found.pin = None;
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

/// The key a test device pairs with, unique to each call.
fn key() -> DeviceKey {
    DeviceKey::make().unwrap()
}

fn pair(code: &str, name: &str) -> Value {
    pair_with(code, name, &key())
}

fn pair_with(code: &str, name: &str, key: &DeviceKey) -> Value {
    json!({
        "type": "pair", "v": "0.1.0", "code": code, "name": name,
        "key": key.public().to_string(),
    })
}

/// Drops leading whole states and changes, published while the client
/// waited for its answer: they are not part of what the last message
/// is answered with.
fn without_state(mut sent: Vec<ServerMessage>) -> Vec<ServerMessage> {
    let published = |m: &ServerMessage| {
        matches!(
            m,
            ServerMessage::State(_) | ServerMessage::Change(_)
        )
    };
    sent.drain(..).skip_while(published).collect()
}

/// Pairs a device with `key` at `level` and returns its id.
fn paired(
    served: &mut Served,
    level: Level,
    name: &str,
    key: &DeviceKey,
) -> u64 {
    stranger(served);
    let code = invite(served, level);
    send(served, &pair_with(&code, name, key));
    let sent = without_state(served.sent());
    let ServerMessage::Paired(paired) = &sent[0] else {
        panic!("paired: {sent:#?}");
    };
    paired.device.0
}

/// Says hello as `device`; the challenge it is given, if any.
/// Says hello as `device`; the challenge it is given, else the code
/// it was closed with.
fn hello_closed(served: &mut Served, device: u64) -> Option<u16> {
    stranger(served);
    send(
        served,
        &json!({"type": "hello", "v": "0.1.0", "device": device}),
    );
    let (sent, closed) = served.sent_and_closed();
    let sent = without_state(sent);
    // A refusal tells why, then closes, and gives no challenge.
    assert!(
        matches!(sent.as_slice(), [] | [ServerMessage::Fault(_)]),
        "a refused hello gets a fault or nothing: {sent:#?}"
    );
    closed.first().copied()
}

fn hello_as(served: &mut Served, device: u64) -> Option<[u8; 32]> {
    stranger(served);
    send(
        served,
        &json!({"type": "hello", "v": "0.1.0", "device": device}),
    );
    let (sent, closed) = served.sent_and_closed();
    let sent = without_state(sent);
    let Some(ServerMessage::Challenge(challenge)) = sent.first()
    else {
        assert!(!closed.is_empty(), "{sent:#?}");
        return None;
    };
    let bytes = URL_SAFE_NO_PAD.decode(&challenge.challenge).unwrap();
    Some(<[u8; 32]>::try_from(bytes.as_slice()).unwrap())
}

/// Sends `signature` as the proof, and what the connection got.
fn prove(
    served: &mut Served,
    signature: &hamlet_tls::Signature,
) -> (Vec<ServerMessage>, Vec<u16>) {
    send(
        served,
        &json!({"type": "prove", "signature": signature.to_string()}),
    );
    let (sent, closed) = served.sent_and_closed();
    (without_state(sent), closed)
}

#[tokio::test]
async fn a_device_pairs_once_and_is_welcomed_with_its_level() {
    let mut served = Served::new();
    stranger(&mut served);
    let code = invite(&mut served, Level::Chat);
    send(&mut served, &pair(&code, "iPhone"));
    let (sent, closed) = served.sent_and_closed();
    assert!(closed.is_empty(), "{closed:?}");
    let sent = without_state(sent);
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
    assert_eq!(paired.level, DeviceLevel::Chat);
    let ServerMessage::State(state) = &sent[2] else {
        unreachable!()
    };
    assert_eq!(state.devices.len(), 2);
    assert!(state.devices[0].local);
    assert!(state.devices[1].online);
    // Only its public key is kept.
    let mut core = served.core();
    let db = core.realm.store().connection();
    let found = devices::get(db, devices::from_wire(paired.device))
        .unwrap()
        .unwrap();
    assert_eq!(found.public_key.as_deref().map(str::len), Some(43));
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
    let sent = without_state(sent);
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
    let sent = without_state(sent);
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
    let sent = without_state(served.sent());
    let Some(ServerMessage::Welcome(welcome)) = sent.first() else {
        panic!("a welcome first: {sent:#?}");
    };
    assert_eq!(welcome.level, DeviceLevel::Full);
}

#[tokio::test]
async fn a_revoked_device_is_closed_and_refused_with_4005() {
    let mut served = Served::new();
    let key = key();
    let device = paired(&mut served, Level::Full, "iPhone", &key);
    // The device asks for its own revocation, through the handler.
    served
        .core()
        .device(
            1,
            DeviceRequest::Revoke {
                device: DeviceId(device),
                id: serde_json::from_value(json!(ID)).unwrap(),
            },
        )
        .unwrap();
    served.settle();
    let (_, closed) = served.sent_and_closed();
    assert_eq!(closed, [4005]);
    // Its hello is refused before any challenge.
    assert_eq!(hello_closed(&mut served, device), Some(4005));
}

#[tokio::test]
async fn a_paired_device_logs_in_by_proving_its_key() {
    let mut served = Served::new();
    let key = key();
    let device = paired(&mut served, Level::Chat, "iPhone", &key);
    let challenge = hello_as(&mut served, device).unwrap();
    let (sent, closed) =
        prove(&mut served, &key.prove(&challenge, device, None));
    assert!(closed.is_empty(), "{closed:?}");
    let Some(ServerMessage::Welcome(welcome)) = sent.first() else {
        panic!("a welcome: {sent:#?}");
    };
    assert_eq!(welcome.device.0, device);
    assert_eq!(welcome.level, DeviceLevel::Chat);
}

#[tokio::test]
async fn a_proof_of_another_key_device_or_link_closes_with_4001() {
    let mut served = Served::new();
    let (key, other) = (key(), key());
    let device = paired(&mut served, Level::Full, "iPhone", &key);
    let second = paired(&mut served, Level::Full, "iPad", &other);
    // Another key.
    let challenge = hello_as(&mut served, device).unwrap();
    let (_, closed) =
        prove(&mut served, &other.prove(&challenge, device, None));
    assert_eq!(closed, [4001]);
    // Another device's id.
    let challenge = hello_as(&mut served, device).unwrap();
    let (_, closed) =
        prove(&mut served, &key.prove(&challenge, second, None));
    assert_eq!(closed, [4001]);
    // A pin the link does not have: the proof is for a TLS link.
    let pin = "A".repeat(43).parse::<hamlet_tls::Pin>().unwrap();
    let challenge = hello_as(&mut served, device).unwrap();
    let (_, closed) = prove(
        &mut served,
        &key.prove(&challenge, device, Some(&pin)),
    );
    assert_eq!(closed, [4001]);
}

#[tokio::test]
async fn a_proof_is_bound_to_the_pin_of_a_tls_link() {
    let mut served = Served::new();
    let key = key();
    let device = paired(&mut served, Level::Full, "iPhone", &key);
    let pin = "A".repeat(43).parse::<hamlet_tls::Pin>().unwrap();
    let challenge = hello_as(&mut served, device).unwrap();
    served.core().connection(1).unwrap().pin = Some(pin);
    let (sent, closed) = prove(
        &mut served,
        &key.prove(&challenge, device, Some(&pin)),
    );
    assert!(closed.is_empty(), "{closed:?}");
    assert!(matches!(sent[0], ServerMessage::Welcome(_)));
    // The plain-link proof does not do on it.
    let challenge = hello_as(&mut served, device).unwrap();
    served.core().connection(1).unwrap().pin = Some(pin);
    let (_, closed) =
        prove(&mut served, &key.prove(&challenge, device, None));
    assert_eq!(closed, [4001]);
}

#[tokio::test]
async fn a_signature_made_for_one_challenge_does_not_do_for_a_new_one()
 {
    let mut served = Served::new();
    let key = key();
    let device = paired(&mut served, Level::Full, "iPhone", &key);
    let first = hello_as(&mut served, device).unwrap();
    let old = key.prove(&first, device, None);
    let second = hello_as(&mut served, device).unwrap();
    assert_ne!(first, second);
    let (_, closed) = prove(&mut served, &old);
    assert_eq!(closed, [4001]);
}

#[tokio::test]
async fn a_challenge_is_good_once() {
    let mut served = Served::new();
    let key = key();
    let device = paired(&mut served, Level::Full, "iPhone", &key);
    let challenge = hello_as(&mut served, device).unwrap();
    let proof = key.prove(&challenge, device, None);
    let (_, closed) = prove(&mut served, &proof);
    assert!(closed.is_empty());
    // After the welcome a second proof has no challenge to answer.
    let (sent, closed) = prove(&mut served, &proof);
    assert!(closed.is_empty(), "{closed:?}");
    let ServerMessage::Fault(fault) = &sent[0] else {
        panic!("a fault: {sent:#?}");
    };
    assert_eq!(fault.text, "There is no challenge to answer.");
}

#[tokio::test]
async fn an_unknown_device_closes_with_4001_and_a_hello_gives_one_way()
 {
    let mut served = Served::new();
    assert_eq!(hello_closed(&mut served, 99), Some(4001));
    // The local device has no key to prove.
    let local = {
        let mut core = served.core();
        let db = core.realm.store().connection();
        devices::local(db).unwrap().unwrap().id
    };
    assert_eq!(hello_closed(&mut served, local.0 as u64), Some(4001));
    // A hello with a token and a device, or with neither.
    for hello in [
        json!({"type": "hello", "v": "0.1.0", "token": "t", "device": 1}),
        json!({"type": "hello", "v": "0.1.0"}),
    ] {
        stranger(&mut served);
        send(&mut served, &hello);
        let (_, closed) = served.sent_and_closed();
        assert_eq!(closed, [1008], "{hello}");
    }
}

#[tokio::test]
async fn a_second_hello_while_a_challenge_waits_is_a_fault() {
    let mut served = Served::new();
    let key = key();
    let device = paired(&mut served, Level::Full, "iPhone", &key);
    let challenge = hello_as(&mut served, device).unwrap();
    send(
        &mut served,
        &json!({"type": "hello", "v": "0.1.0", "device": device}),
    );
    let (sent, closed) = served.sent_and_closed();
    assert!(closed.is_empty(), "{closed:?}");
    let sent = without_state(sent);
    assert!(matches!(sent[0], ServerMessage::Fault(_)));
    // The first challenge still serves.
    let (sent, _) =
        prove(&mut served, &key.prove(&challenge, device, None));
    assert!(matches!(sent[0], ServerMessage::Welcome(_)));
}
