//! Devices: pairing with a key, logging in by proving it, and
//! revoking.

use hamlet_acceptance::*;
use hamlet_protocol::client::*;
use hamlet_tls::DeviceKey;
use serde_json::json;

/// The code of an invitation the chief asks for.
async fn invite(s: &mut Session, level: DeviceLevel) -> String {
    let id = RequestId::new();
    s.chief
        .send(ClientMessage::Device(DeviceRequest::Invite {
            id: id.clone(),
            level,
            name: None,
        }))
        .await;
    let ServerMessage::Invitation(invitation) =
        s.chief.answer(&id).await
    else {
        panic!("an invitation answers an invite");
    };
    invitation.code
}

/// A hello for `device`, answered with its challenge.
async fn hello_for(
    s: &Session,
    device: DeviceId,
) -> (Wire, [u8; 32]) {
    let mut wire = Wire::open(&s.server.url).await;
    wire.send_json(&ClientMessage::Hello(Hello {
        token: None,
        device: Some(device),
        v: VERSION,
    }))
    .await;
    let Some(ServerMessage::Challenge(challenge)) =
        wire.message().await
    else {
        panic!("a challenge answers a device's hello");
    };
    (wire, decode_challenge(&challenge.challenge))
}

async fn prove(wire: &mut Wire, signature: String) {
    wire.send_json(&ClientMessage::Prove(Prove { signature }))
        .await;
}

#[tokio::test]
async fn a_paired_device_logs_in_with_its_key_alone() {
    let mut s = Session::start(Faux::new()).await;
    let code = invite(&mut s, DeviceLevel::Chat).await;
    let key = DeviceKey::make().unwrap();
    let (_, device) =
        Client::pair(&s.server, &code, "iPhone", &key).await;
    let client = Client::login(&s.server, device, &key).await;
    assert!(matches!(
        client.messages()[0],
        ServerMessage::Welcome(Welcome {
            level: DeviceLevel::Chat,
            ..
        })
    ));
}

#[tokio::test]
async fn a_proof_of_another_key_challenge_or_device_is_refused() {
    let mut s = Session::start(Faux::new()).await;
    let code = invite(&mut s, DeviceLevel::Full).await;
    let key = DeviceKey::make().unwrap();
    let (_, device) =
        Client::pair(&s.server, &code, "iPhone", &key).await;
    let code = invite(&mut s, DeviceLevel::Full).await;
    let other = DeviceKey::make().unwrap();
    let (_, second) =
        Client::pair(&s.server, &code, "iPad", &other).await;
    // Another device's key.
    let (mut wire, challenge) = hello_for(&s, device).await;
    prove(
        &mut wire,
        other.prove(&challenge, device.0, None).to_string(),
    )
    .await;
    let (_, ending) = wire.rest().await;
    assert_eq!(ending, Ending::Closed(4001));
    // A proof as another device.
    let (mut wire, challenge) = hello_for(&s, device).await;
    prove(
        &mut wire,
        key.prove(&challenge, second.0, None).to_string(),
    )
    .await;
    let (_, ending) = wire.rest().await;
    assert_eq!(ending, Ending::Closed(4001));
    // A proof of an earlier connection's challenge.
    let (mut first, old) = hello_for(&s, device).await;
    let stale = key.prove(&old, device.0, None).to_string();
    first.close().await;
    let (mut wire, _) = hello_for(&s, device).await;
    prove(&mut wire, stale).await;
    let (_, ending) = wire.rest().await;
    assert_eq!(ending, Ending::Closed(4001));
    // A proof bound to a server's pin is not a plain link's.
    let (mut wire, challenge) = hello_for(&s, device).await;
    let pin = "A".repeat(43).parse::<hamlet_tls::Pin>().unwrap();
    prove(
        &mut wire,
        key.prove(&challenge, device.0, Some(&pin)).to_string(),
    )
    .await;
    let (_, ending) = wire.rest().await;
    assert_eq!(ending, Ending::Closed(4001));
}

#[tokio::test]
async fn a_revoked_device_is_closed_and_cannot_log_in_again() {
    let mut s = Session::start(Faux::new()).await;
    let code = invite(&mut s, DeviceLevel::Full).await;
    let key = DeviceKey::make().unwrap();
    let (_, device) =
        Client::pair(&s.server, &code, "iPhone", &key).await;
    let id = RequestId::new();
    s.chief
        .send(ClientMessage::Device(DeviceRequest::Revoke {
            device,
            id: id.clone(),
        }))
        .await;
    s.chief.answer(&id).await;
    let mut wire = Wire::open(&s.server.url).await;
    wire.send_json(&ClientMessage::Hello(Hello {
        token: None,
        device: Some(device),
        v: VERSION,
    }))
    .await;
    let (_, ending) = wire.rest().await;
    assert_eq!(ending, Ending::Closed(4005));
}

#[tokio::test]
async fn an_unknown_device_and_a_prove_without_a_challenge_are_refused()
 {
    let s = Session::start(Faux::new()).await;
    let mut wire = Wire::open(&s.server.url).await;
    wire.send_json(&ClientMessage::Hello(Hello {
        token: None,
        device: Some(DeviceId(99)),
        v: VERSION,
    }))
    .await;
    let (_, ending) = wire.rest().await;
    assert_eq!(ending, Ending::Closed(4001));
    // A prove before any hello is the first message wrongly.
    let mut wire = Wire::open(&s.server.url).await;
    wire.send_text(
        &json!({"type": "prove", "signature": "A".repeat(86)})
            .to_string(),
    )
    .await;
    let (_, ending) = wire.rest().await;
    assert_eq!(ending, Ending::Closed(1008));
    // After a welcome it is a fault and the connection stays.
    let mut chief = s.join().await;
    chief
        .send(ClientMessage::Prove(Prove {
            signature: "A".repeat(86),
        }))
        .await;
    chief
        .until("a fault", |c| {
            c.messages().iter().any(|m| {
                matches!(m, ServerMessage::Fault(f)
                    if f.text == "There is no challenge to answer.")
            })
        })
        .await;
}
