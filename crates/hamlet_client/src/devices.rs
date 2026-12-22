//! The devices paired with the server, which one this window is, and
//! the invitation asked for last (S31).

use bevy_ecs::prelude::*;
use hamlet_protocol::client as protocol;
use protocol::{
    Device, DeviceId, DeviceLevel, Invitation, RequestId,
};
use serde::{Deserialize, Serialize};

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
        .init_resource::<Invitations>()
        .init_resource::<PairResult>();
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

/// How the last pairing went, for the screen that asked for it. No
/// key is held here.
#[derive(Resource, Default, Clone, Debug, PartialEq)]
pub struct PairResult {
    /// Why the server refused, such as a name taken.
    pub fault: Option<String>,
    /// The device the server made, once it did.
    pub paired: Option<(DeviceId, String, DeviceLevel)>,
}

/// The file this device keeps the servers it paired with in, when it
/// has a home for it.
#[derive(Resource, Clone, Debug)]
pub struct DeviceFile(pub std::path::PathBuf);

/// A server this device paired with.
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Known {
    /// The SHA-256 of its key, when its addresses are `wss://`.
    pub pin: Option<String>,
    pub addresses: Vec<String>,
    /// What this device is called there.
    pub name: String,
    /// What the server calls this device.
    pub device: DeviceId,
    /// The device's private key as URL-safe base64 of its PKCS8,
    /// which the server never has.
    pub key: String,
}

impl std::fmt::Debug for Known {
    fn fmt(
        &self,
        f: &mut std::fmt::Formatter<'_>,
    ) -> std::fmt::Result {
        f.debug_struct("Known")
            .field("pin", &self.pin)
            .field("addresses", &self.addresses)
            .field("name", &self.name)
            .field("device", &self.device)
            .field("key", &"[REDACTED]")
            .finish()
    }
}

impl Known {
    /// What tells this server from another: its key, else its first
    /// address.
    pub fn key(&self) -> &str {
        self.pin
            .as_deref()
            .or(self.addresses.first().map(String::as_str))
            .unwrap_or_default()
    }

    /// How to reach it, proving this device holds its key.
    pub fn target(&self) -> Option<crate::link::Target> {
        Some(crate::link::Target {
            addresses: self.addresses.clone(),
            pin: match &self.pin {
                Some(pin) => Some(pin.parse().ok()?),
                None => None,
            },
            credential: crate::link::Credential::Device {
                id: self.device,
                key: crate::link::Key::from_text(&self.key)?,
            },
        })
    }
}

#[derive(Default, Serialize, Deserialize)]
struct Kept {
    /// The key of the server used last.
    last: Option<String>,
    servers: Vec<Known>,
}

fn read_kept(file: &std::path::Path) -> Kept {
    std::fs::read_to_string(file)
        .ok()
        .and_then(|text| serde_json::from_str(&text).ok())
        .unwrap_or_default()
}

/// The file in `home` that holds this device's own keys, apart from
/// the file every local client shares.
pub fn key_file(home: &std::path::Path) -> std::path::PathBuf {
    home.join("device.json")
}

/// Keeps `known` as the server used last, replacing one with its key.
/// The file is written whole through a temporary one, readable by its
/// owner alone.
pub fn remember(
    file: &std::path::Path,
    known: Known,
) -> std::io::Result<()> {
    use std::io::Write;
    let mut kept = read_kept(file);
    kept.last = Some(known.key().to_owned());
    kept.servers.retain(|other| other.key() != known.key());
    kept.servers.push(known);
    let text = serde_json::to_string(&kept)?;
    let temporary = file.with_extension("json.part");
    let mut options = std::fs::OpenOptions::new();
    options.write(true).create(true).truncate(true);
    #[cfg(unix)]
    std::os::unix::fs::OpenOptionsExt::mode(&mut options, 0o600);
    let mut out = options.open(&temporary)?;
    // A file made before this had other rights.
    #[cfg(unix)]
    out.set_permissions(
        <std::fs::Permissions as std::os::unix::fs::PermissionsExt>::from_mode(
            0o600,
        ),
    )?;
    out.write_all(text.as_bytes())?;
    out.sync_all()?;
    std::fs::rename(&temporary, file)
}

/// The server used last, if this device paired with any.
pub fn last_known(file: &std::path::Path) -> Option<Known> {
    let kept = read_kept(file);
    let last = kept.last?;
    kept.servers.into_iter().find(|known| known.key() == last)
}

/// Keeps the key of a pairing for the next connections, and the
/// pairing in `file` if there is one. The private key goes nowhere
/// else.
pub(crate) fn paired(world: &mut World, paired: protocol::Paired) {
    let known = world
        .get_resource_mut::<crate::connection::Remote>()
        .and_then(|mut remote| {
            let crate::link::Credential::Pair { key, .. } =
                &remote.0.credential
            else {
                return None;
            };
            let key = key.clone();
            remote.0.credential = crate::link::Credential::Device {
                id: paired.device,
                key: key.clone(),
            };
            Some(Known {
                pin: remote.0.pin.map(|pin| pin.to_string()),
                addresses: remote.0.addresses.clone(),
                name: paired.name.clone(),
                device: paired.device,
                key: key.to_text(),
            })
        });
    if let (Some(known), Some(file)) =
        (known, world.get_resource::<DeviceFile>())
        && let Err(error) = remember(&file.0.clone(), known)
    {
        bevy_log::warn!("Cannot keep this device's key: {error}");
    }
    world.insert_resource(PairResult {
        fault: None,
        paired: Some((paired.device, paired.name, paired.level)),
    });
}

/// Keeps what the server said when it refused a pairing.
pub(crate) fn faulted(world: &mut World, text: String) {
    if world.contains_resource::<crate::connection::Remote>() {
        world.insert_resource(PairResult {
            fault: Some(text),
            paired: None,
        });
    }
}

/// Where a pairing link leads: a target that says its code and name.
pub fn target_of_link(
    link: &str,
    name: &str,
) -> Result<crate::link::Target, String> {
    let parts = parse_link(link)
        .ok_or("That is not a Hamlet pairing link.")?;
    let name = name.trim();
    if name.is_empty() {
        return Err("Name this device.".into());
    }
    let pin = match parts.pin {
        Some(pin) => Some(
            pin.parse::<hamlet_tls::Pin>()
                .map_err(|_| "The link's key does not read.")?,
        ),
        None => None,
    };
    let key = crate::link::Key::make()
        .map_err(|_| "This device cannot make a key.")?;
    Ok(crate::link::Target {
        addresses: parts.addresses,
        pin,
        credential: crate::link::Credential::Pair {
            code: parts.code,
            name: name.to_owned(),
            key,
        },
    })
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
pub struct LinkParts {
    pub addresses: Vec<String>,
    pub pin: Option<String>,
    pub code: String,
}

/// What `link` carries, or nothing when it is not a pairing link or
/// has no address or no code.
pub fn parse_link(link: &str) -> Option<LinkParts> {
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
    (!addresses.is_empty()).then_some(LinkParts {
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
    fn servers_are_kept_by_their_key_and_only_their_owner_reads_them()
    {
        let home = hamlet_testing::Scratch::new("device-token");
        let file = key_file(&home);
        assert_eq!(last_known(&file), None);
        let one = Known {
            pin: Some("pin-one".into()),
            addresses: vec!["wss://10.0.0.2:7314".into()],
            name: "Phone".into(),
            device: DeviceId(1),
            key: "secret-one".into(),
        };
        let two = Known {
            pin: None,
            addresses: vec!["ws://127.0.0.1:7314".into()],
            name: "Phone".into(),
            device: DeviceId(2),
            key: "secret-two".into(),
        };
        remember(&file, one.clone()).unwrap();
        remember(&file, two.clone()).unwrap();
        // The same server again replaces its entry and is the last.
        let newer = Known {
            key: "secret-three".into(),
            ..one
        };
        remember(&file, newer.clone()).unwrap();
        assert_eq!(last_known(&file), Some(newer));
        assert_eq!(read_kept(&file).servers.len(), 2);
        assert!(!file.with_extension("json.part").exists());
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let mode = std::fs::metadata(&file)
                .unwrap()
                .permissions()
                .mode();
            assert_eq!(mode & 0o777, 0o600);
        }
        assert!(!format!("{:?}", two).contains("secret-two"));
    }

    #[test]
    fn a_kept_server_logs_in_with_the_key_it_kept() {
        let key = crate::link::Key::make().unwrap();
        let known = Known {
            pin: None,
            addresses: vec!["ws://127.0.0.1:7314".into()],
            name: "Phone".into(),
            device: DeviceId(7),
            key: key.to_text(),
        };
        assert_eq!(
            known.target().unwrap().credential,
            crate::link::Credential::Device {
                id: DeviceId(7),
                key
            }
        );
        let broken = Known {
            key: "not a key".into(),
            ..known
        };
        assert!(broken.target().is_none());
    }

    #[test]
    fn a_link_makes_a_target_that_pairs_with_the_name_given() {
        let target = target_of_link(
            "hamlet://pair?a=ws%3A%2F%2F127.0.0.1%3A1&c=K7M2QX9A",
            " iPhone ",
        )
        .unwrap();
        let crate::link::Credential::Pair { code, name, key } =
            &target.credential
        else {
            panic!("not a pairing");
        };
        assert_eq!(
            (code.as_str(), name.as_str()),
            ("K7M2QX9A", "iPhone")
        );
        assert_eq!(key.public().to_string().len(), 43);
        assert!(!format!("{:?}", target.credential).contains("K7M"));
        assert!(target_of_link("hamlet://pair?c=A", "x").is_err());
        assert!(
            target_of_link("hamlet://pair?a=ws%3A%2F%2Fh&c=A", " ")
                .is_err()
        );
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
            Some(LinkParts {
                addresses: invitation.addresses.clone(),
                pin: invitation.pin.clone(),
                code: invitation.code.clone(),
            })
        );
        assert_eq!(parse_link("https://example.com"), None);
        assert_eq!(parse_link("hamlet://pair?c=ABCD"), None);
    }
}
