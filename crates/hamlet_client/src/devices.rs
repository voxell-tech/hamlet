//! The devices paired with the server, which one this window is, and
//! the invitation asked for last (S31).

use bevy_ecs::prelude::*;
use hamlet_protocol::client as protocol;
use protocol::{
    Device, DeviceId, DeviceLevel, Invitation, RequestId,
};

use crate::outbox::Outbox;

/// The paired devices, the local one first.
#[derive(Resource, Default, Clone, Debug, PartialEq)]
pub struct Devices(pub Vec<Device>);

/// Which device this window is and how far it may go, as the server
/// said after the hello. Absent until it did.
#[derive(Resource, Clone, Debug, PartialEq)]
pub struct ThisDevice {
    pub id: DeviceId,
    pub level: DeviceLevel,
    pub name: String,
}

impl ThisDevice {
    /// Whether this device may say and steer.
    pub fn can_chat(world: &World) -> bool {
        Self::level(world) >= DeviceLevel::Chat
    }

    /// Whether this device may do everything.
    pub fn can_full(world: &World) -> bool {
        Self::level(world) >= DeviceLevel::Full
    }

    /// The level of this device; full until the server says, as it is
    /// for a server that does not know devices.
    pub fn level(world: &World) -> DeviceLevel {
        world
            .get_resource::<Self>()
            .map_or(DeviceLevel::Full, |this| this.level)
    }
}

/// The invitations the server answered, by the request that asked.
#[derive(Resource, Default, Clone, Debug)]
pub struct Invitations {
    /// The request of the invitation the chief waits for.
    pub asked: Option<RequestId>,
    /// The newest invitation that came.
    pub latest: Option<Invitation>,
}

pub(crate) fn plugin(app: &mut bevy_app::App) {
    app.init_resource::<Devices>()
        .init_resource::<Invitations>();
}

/// Replaces the list with the state's.
pub(crate) fn set(world: &mut World, devices: Vec<Device>) {
    if world.resource::<Devices>().0 != devices {
        world.resource_mut::<Devices>().0 = devices;
    }
}

/// Adds or replaces `device`.
pub(crate) fn upsert(world: &mut World, device: Device) {
    let mut devices = world.resource_mut::<Devices>();
    match devices.0.iter_mut().find(|d| d.id == device.id) {
        Some(known) => *known = device,
        None => devices.0.push(device),
    }
}

/// Forgets the device `id`.
pub(crate) fn gone(world: &mut World, id: DeviceId) {
    world.resource_mut::<Devices>().0.retain(|d| d.id != id);
}

/// Keeps who this window is.
pub(crate) fn welcomed(
    world: &mut World,
    welcome: protocol::Welcome,
) {
    world.insert_resource(ThisDevice {
        id: welcome.device,
        level: welcome.level,
        name: welcome.name,
    });
}

/// What the server gave this device when it paired, shown once: kept
/// for the window to store.
#[derive(Resource, Clone, Debug, PartialEq)]
pub struct JustPaired(pub protocol::Paired);

/// Keeps the token of a pairing, and has later connections say it.
pub(crate) fn paired(world: &mut World, paired: protocol::Paired) {
    if let Some(mut remote) =
        world.get_resource_mut::<crate::connection::Remote>()
    {
        remote.0.credential =
            crate::link::Credential::Token(paired.token.clone());
    }
    world.insert_resource(JustPaired(paired));
}

/// The file in `home` that holds this device's own token, apart from
/// the file every local client shares.
pub fn token_file(home: &std::path::Path) -> std::path::PathBuf {
    home.join("device.json")
}

/// Writes `token` to `file`, readable by its owner alone.
pub fn store_token(
    file: &std::path::Path,
    token: &str,
) -> std::io::Result<()> {
    use std::io::Write;
    let text = serde_json::json!({ "token": token }).to_string();
    let mut options = std::fs::OpenOptions::new();
    options.write(true).create(true).truncate(true);
    #[cfg(unix)]
    std::os::unix::fs::OpenOptionsExt::mode(&mut options, 0o600);
    let mut out = options.open(file)?;
    // A file made before this had other rights.
    #[cfg(unix)]
    out.set_permissions(
        <std::fs::Permissions as std::os::unix::fs::PermissionsExt>::from_mode(
            0o600,
        ),
    )?;
    out.write_all(text.as_bytes())
}

/// The token kept in `file`, if there is one.
pub fn stored_token(file: &std::path::Path) -> Option<String> {
    let text = std::fs::read_to_string(file).ok()?;
    let value: serde_json::Value =
        serde_json::from_str(&text).ok()?;
    value["token"].as_str().map(str::to_owned)
}

/// Keeps an invitation that came.
pub(crate) fn invited(world: &mut World, invitation: Invitation) {
    let mut invitations = world.resource_mut::<Invitations>();
    if invitations.asked.as_ref() == Some(&invitation.to) {
        invitations.asked = None;
    }
    invitations.latest = Some(invitation);
}

/// Asks for an invitation to pair a device at `level`.
pub fn invite(world: &mut World, level: DeviceLevel) {
    let id = world.resource_mut::<Outbox>().send(|id| {
        protocol::ClientMessage::Device(
            protocol::DeviceRequest::Invite {
                id,
                level,
                name: None,
            },
        )
    });
    let mut invitations = world.resource_mut::<Invitations>();
    invitations.asked = Some(id);
    invitations.latest = None;
}

/// Revokes `device`.
pub fn revoke(world: &mut World, device: DeviceId) {
    world.resource_mut::<Outbox>().send(|id| {
        protocol::ClientMessage::Device(
            protocol::DeviceRequest::Revoke { device, id },
        )
    });
}

/// Gives `device` the name `name`.
pub fn rename(world: &mut World, device: DeviceId, name: String) {
    world.resource_mut::<Outbox>().send(|id| {
        protocol::ClientMessage::Device(
            protocol::DeviceRequest::Rename { device, id, name },
        )
    });
}

/// The link that pairs a device with `invitation`:
/// `hamlet://pair?a=<address>&a=<address>&k=<pin>&c=<code>`.
pub fn pairing_link(invitation: &Invitation) -> String {
    let mut link = String::from("hamlet://pair?");
    for address in &invitation.addresses {
        link.push_str("a=");
        link.push_str(&encode(address));
        link.push('&');
    }
    if let Some(pin) = &invitation.pin {
        link.push_str("k=");
        link.push_str(&encode(pin));
        link.push('&');
    }
    link.push_str("c=");
    link.push_str(&encode(&invitation.code));
    link
}

/// What a pairing link carries: the addresses to try in order, the
/// pin of the server's key if any, and the code.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Pairing {
    pub addresses: Vec<String>,
    pub pin: Option<String>,
    pub code: String,
}

/// What `link` carries, or nothing when it is not a pairing link or
/// has no address or no code.
pub fn parse_link(link: &str) -> Option<Pairing> {
    let query = link.trim().strip_prefix("hamlet://pair?")?;
    let (mut addresses, mut pin, mut code) = (Vec::new(), None, None);
    for pair in query.split('&') {
        let (key, value) = pair.split_once('=')?;
        let value = decode(value)?;
        match key {
            "a" => addresses.push(value),
            "k" => pin = Some(value),
            "c" => code = Some(value),
            _ => {}
        }
    }
    let code = code.filter(|code| !code.is_empty())?;
    (!addresses.is_empty()).then_some(Pairing {
        addresses,
        pin,
        code,
    })
}

fn encode(text: &str) -> String {
    let mut out = String::new();
    for byte in text.bytes() {
        match byte {
            b'A'..=b'Z'
            | b'a'..=b'z'
            | b'0'..=b'9'
            | b'-'
            | b'.'
            | b'_'
            | b'~' => out.push(byte as char),
            _ => out.push_str(&format!("%{byte:02X}")),
        }
    }
    out
}

fn decode(text: &str) -> Option<String> {
    let bytes = text.as_bytes();
    let mut out = Vec::new();
    let mut at = 0;
    while at < bytes.len() {
        if bytes[at] == b'%' {
            let hex = text.get(at + 1..at + 3)?;
            out.push(u8::from_str_radix(hex, 16).ok()?);
            at += 3;
        } else {
            out.push(bytes[at]);
            at += 1;
        }
    }
    String::from_utf8(out).ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_stored_token_comes_back_and_only_its_owner_reads_it() {
        let home = hamlet_testing::Scratch::new("device-token");
        let file = token_file(&home);
        assert_eq!(stored_token(&file), None);
        store_token(&file, "secret").unwrap();
        assert_eq!(stored_token(&file).as_deref(), Some("secret"));
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let mode = std::fs::metadata(&file)
                .unwrap()
                .permissions()
                .mode();
            assert_eq!(mode & 0o777, 0o600);
        }
    }

    #[test]
    fn a_link_carries_the_addresses_in_order_and_the_code_back() {
        let invitation = Invitation {
            addresses: vec![
                "wss://192.168.1.4:7117/ws".into(),
                "ws://127.0.0.1:7117".into(),
            ],
            code: "AB12 CD&".into(),
            expires: 0,
            pin: Some("00ff".into()),
            to: RequestId::new(),
        };
        let link = pairing_link(&invitation);
        assert!(link.starts_with("hamlet://pair?a=wss%3A%2F%2F"));
        assert_eq!(
            parse_link(&link),
            Some(Pairing {
                addresses: invitation.addresses.clone(),
                pin: invitation.pin.clone(),
                code: invitation.code.clone(),
            })
        );
        assert_eq!(parse_link("https://example.com"), None);
        assert_eq!(parse_link("hamlet://pair?c=ABCD"), None);
    }
}
