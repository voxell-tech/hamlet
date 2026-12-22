//! The devices a chief pairs with the server: each keeps a key of its
//! own and proves it holds it, at a level, and can be revoked (S31).

use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

use crate::Version;
use crate::client::RequestId;

/// A device of the realm's chief.
#[derive(
    Clone,
    Copy,
    Debug,
    PartialEq,
    Eq,
    Hash,
    PartialOrd,
    Ord,
    Serialize,
    Deserialize,
    JsonSchema,
)]
#[serde(transparent)]
pub struct DeviceId(pub u64);

/// How far a device may go, from least to most: what a higher level
/// may do includes what the lower ones may.
#[derive(
    Clone,
    Copy,
    Debug,
    PartialEq,
    Eq,
    Hash,
    PartialOrd,
    Ord,
    Serialize,
    Deserialize,
    JsonSchema,
)]
pub enum DeviceLevel {
    /// Reads: opens conversations and documents, sees the state.
    #[serde(rename = "view")]
    View,
    /// Also talks: says, withdraws, steers, stops, resumes, rewinds,
    /// compacts and retries.
    #[serde(rename = "chat")]
    Chat,
    /// Everything: answers waits, edits, commands, pairs and
    /// revokes.
    #[serde(rename = "full")]
    Full,
}

impl DeviceLevel {
    /// Whether it may talk to agents: say, withdraw, steer, stop,
    /// resume, rewind, compact and retry.
    pub fn can_chat(self) -> bool {
        self >= Self::Chat
    }

    /// Whether it may do everything, pairing and revoking included.
    pub fn can_full(self) -> bool {
        self == Self::Full
    }
}

/// A paired device, as the state shows it. A revoked one is not
/// shown.
#[derive(
    Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema,
)]
#[serde(deny_unknown_fields)]
pub struct Device {
    pub id: DeviceId,
    pub level: DeviceLevel,
    /// This server's own machine, whose window and CLI use the
    /// connection token. It cannot be revoked or renamed.
    pub local: bool,
    /// The name of the device, unique among the living ones.
    pub name: String,
    /// Whether a connection of it is open now.
    pub online: bool,
    /// When it was paired, in unix milliseconds.
    #[serde(rename = "pairedAt")]
    pub paired_at: i64,
    /// When it last connected or spoke, in unix milliseconds, at
    /// most a minute late; left out until it did.
    #[serde(rename = "lastSeen")]
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[serde(deserialize_with = "crate::client::present")]
    #[schemars(with = "u64")]
    pub last_seen: Option<u64>,
}

/// Pairs this device with the server, as the first message in place
/// of `hello`: `code` is one an invitation gave. The answer is
/// `paired`, then the `welcome` and the state as for a hello; a code
/// that is wrong, used or expired is a `fault` and close 4003, and a
/// `name` another device has is a `fault` that suggests another, with
/// the connection kept for another try.
#[derive(
    Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema,
)]
#[serde(deny_unknown_fields)]
pub struct Pair {
    #[schemars(length(min = 1, max = 32))]
    pub code: String,
    /// What the chief calls this device, such as `iPhone`.
    #[schemars(length(min = 1, max = 40))]
    pub name: String,
    /// The device's public key, as unpadded URL-safe base64 of its
    /// 32 bytes. The device keeps the private one.
    #[schemars(
        length(min = 43, max = 43),
        regex(pattern = "^[A-Za-z0-9_-]{43}$")
    )]
    pub key: String,
    pub v: Version,
}

/// The answer to a `hello` with a `device`: 32 random bytes, as
/// unpadded URL-safe base64, for the device to sign. It is good once,
/// for this connection's hello window.
#[derive(
    Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema,
)]
#[serde(deny_unknown_fields)]
pub struct Challenge {
    #[schemars(
        length(min = 43, max = 43),
        regex(pattern = "^[A-Za-z0-9_-]{43}$")
    )]
    pub challenge: String,
}

/// A device's proof that it holds its key: the signature, as
/// unpadded URL-safe base64 of its 64 bytes, of the challenge with
/// the device's id and, on a TLS link, the server's pin.
#[derive(
    Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema,
)]
#[serde(deny_unknown_fields)]
pub struct Prove {
    #[schemars(
        length(min = 86, max = 86),
        regex(pattern = "^[A-Za-z0-9_-]{86}$")
    )]
    pub signature: String,
}

/// A request about the devices. Every kind needs the `full` level.
#[derive(
    Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema,
)]
#[serde(tag = "kind", deny_unknown_fields)]
pub enum DeviceRequest {
    /// Asks for an invitation to pair one more device at `level`.
    /// The answer is an `invitation`.
    #[serde(rename = "invite")]
    Invite {
        id: RequestId,
        level: DeviceLevel,
        /// A name to show on the pairing screen as the one expected.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        #[schemars(length(min = 1, max = 40))]
        name: Option<String>,
    },
    /// Revokes a device: its key stops working and its open
    /// connections close with 4005. The local device cannot be.
    #[serde(rename = "revoke")]
    Revoke { device: DeviceId, id: RequestId },
    /// Gives a device another name, unique among the living ones.
    #[serde(rename = "rename")]
    Rename {
        device: DeviceId,
        id: RequestId,
        #[schemars(length(min = 1, max = 40))]
        name: String,
    },
}

/// Which device this connection is, sent after a successful `hello`
/// or `paired` and before the state.
#[derive(
    Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema,
)]
#[serde(deny_unknown_fields)]
pub struct Welcome {
    pub device: DeviceId,
    pub level: DeviceLevel,
    pub name: String,
}

/// The answer to a `pair` that worked. The device logs in from now on
/// with `hello` and its `device`, proving it holds the key it sent;
/// the server keeps only the public one.
#[derive(
    Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema,
)]
#[serde(deny_unknown_fields)]
pub struct Paired {
    pub device: DeviceId,
    pub level: DeviceLevel,
    pub name: String,
}

/// The answer to an `invite`: how another device pairs. A link is
/// `hamlet://pair?a=<address>&a=<address>&k=<pin>&c=<code>`, each
/// value percent-encoded, with an `a` for each of `addresses` in
/// order, `k` only when there is a `pin` and one `c`.
#[derive(
    Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema,
)]
#[serde(deny_unknown_fields)]
pub struct Invitation {
    /// Where to reach the server, best first, each a URL whose
    /// scheme says how: `ws://` or `wss://`. A device tries them in
    /// order and skips the schemes it does not know.
    pub addresses: Vec<String>,
    /// What to type, or what the link carries: eight characters.
    pub code: String,
    /// When the code stops working, in unix milliseconds.
    pub expires: i64,
    /// The SHA-256 of the server's public key, as 43 characters of
    /// unpadded URL-safe base64, that a `wss://` address must
    /// present; left out while the addresses are plain loopback
    /// ones.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[serde(deserialize_with = "crate::client::present")]
    #[schemars(
        with = "String",
        length(min = 43, max = 43),
        regex(pattern = "^[A-Za-z0-9_-]{43}$")
    )]
    pub pin: Option<String>,
    pub to: RequestId,
}

/// The link that carries an invitation to another device, as a QR or
/// a share: `hamlet://pair?a=<address>&a=<address>&k=<pin>&c=<code>`,
/// each value percent-encoded, with an `a` for each address in order,
/// `k` only when there is a pin and one `c`. Keys it does not know
/// are left out when it is read.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct InvitationLink {
    /// Where to reach the server, best first.
    pub addresses: Vec<String>,
    /// The SHA-256 of the server's public key, as 43 characters of
    /// unpadded URL-safe base64, when an address needs it.
    pub pin: Option<String>,
    pub code: String,
}

/// Why a link is not an invitation's.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum InvitationLinkError {
    /// It does not begin `hamlet://pair?`.
    Scheme,
    /// It has no address.
    NoAddress,
    /// It has no code, or more than one.
    NoCode,
    /// It has more than one pin, or one that is not 43 characters of
    /// URL-safe base64.
    BadPin,
    /// A `%` that is not followed by two hexadecimal digits, or a
    /// value that is not UTF-8 once decoded.
    BadEncoding,
}

impl std::fmt::Display for InvitationLinkError {
    fn fmt(
        &self,
        f: &mut std::fmt::Formatter<'_>,
    ) -> std::fmt::Result {
        f.write_str(match self {
            Self::Scheme => {
                "an invitation link begins hamlet://pair?"
            }
            Self::NoAddress => "the invitation link has no address",
            Self::NoCode => "the invitation link needs one code",
            Self::BadPin => {
                "the invitation link's pin is not a key's"
            }
            Self::BadEncoding => {
                "the invitation link is badly encoded"
            }
        })
    }
}

impl std::error::Error for InvitationLinkError {}

const LINK: &str = "hamlet://pair?";

/// Whether `pin` is a SHA-256 as unpadded URL-safe base64.
fn is_pin(pin: &str) -> bool {
    pin.len() == 43
        && pin.bytes().all(|b| {
            b.is_ascii_alphanumeric() || b == b'-' || b == b'_'
        })
}

fn encode(value: &str, out: &mut String) {
    for byte in value.bytes() {
        if byte.is_ascii_alphanumeric()
            || matches!(byte, b'-' | b'_' | b'.' | b'~')
        {
            out.push(char::from(byte));
        } else {
            out.push_str(&format!("%{byte:02X}"));
        }
    }
}

fn decode(value: &str) -> Result<String, InvitationLinkError> {
    let bytes = value.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut at = 0;
    while at < bytes.len() {
        if bytes[at] == b'%' {
            let hex = value
                .get(at + 1..at + 3)
                .filter(|hex| {
                    hex.bytes().all(|b| b.is_ascii_hexdigit())
                })
                .and_then(|hex| u8::from_str_radix(hex, 16).ok())
                .ok_or(InvitationLinkError::BadEncoding)?;
            out.push(hex);
            at += 3;
        } else {
            out.push(bytes[at]);
            at += 1;
        }
    }
    String::from_utf8(out)
        .map_err(|_| InvitationLinkError::BadEncoding)
}

impl std::fmt::Display for InvitationLink {
    fn fmt(
        &self,
        f: &mut std::fmt::Formatter<'_>,
    ) -> std::fmt::Result {
        let mut out = String::from(LINK);
        let mut first = true;
        let mut part = |key: &str, value: &str| {
            if !first {
                out.push('&');
            }
            first = false;
            out.push_str(key);
            out.push('=');
            encode(value, &mut out);
        };
        for address in &self.addresses {
            part("a", address);
        }
        if let Some(pin) = &self.pin {
            part("k", pin);
        }
        part("c", &self.code);
        f.write_str(&out)
    }
}

impl std::str::FromStr for InvitationLink {
    type Err = InvitationLinkError;

    fn from_str(link: &str) -> Result<Self, Self::Err> {
        let query = link
            .trim()
            .strip_prefix(LINK)
            .ok_or(InvitationLinkError::Scheme)?;
        let (mut addresses, mut pins, mut codes) =
            (Vec::new(), Vec::new(), Vec::new());
        for part in query.split('&').filter(|part| !part.is_empty()) {
            let (key, value) =
                part.split_once('=').unwrap_or((part, ""));
            match key {
                "a" => addresses.push(decode(value)?),
                "k" => pins.push(decode(value)?),
                "c" => codes.push(decode(value)?),
                _ => {}
            }
        }
        if addresses.is_empty()
            || addresses.iter().any(String::is_empty)
        {
            return Err(InvitationLinkError::NoAddress);
        }
        let [code] = <[String; 1]>::try_from(codes)
            .map_err(|_| InvitationLinkError::NoCode)?;
        if code.is_empty() {
            return Err(InvitationLinkError::NoCode);
        }
        let pin = match pins.as_slice() {
            [] => None,
            [pin] if is_pin(pin) => Some(pin.clone()),
            _ => return Err(InvitationLinkError::BadPin),
        };
        Ok(Self {
            addresses,
            pin,
            code,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const PIN: &str = "47DEQpj8HBSa-_TImW-5JCeuQeRkm5NMpJWZG3hSuFU";

    #[test]
    fn a_link_with_two_addresses_and_a_pin_reads_back_as_made() {
        let link = InvitationLink {
            addresses: vec![
                "wss://192.168.1.4:7443".into(),
                "ws://127.0.0.1:41337/a b".into(),
            ],
            pin: Some(PIN.into()),
            code: "K7QM2XRT".into(),
        };
        let text = link.to_string();
        assert!(text.starts_with("hamlet://pair?a=wss%3A%2F%2F"));
        assert!(text.ends_with(&format!("&k={PIN}&c=K7QM2XRT")));
        assert_eq!(text.parse::<InvitationLink>().unwrap(), link);
    }

    #[test]
    fn a_link_without_a_pin_has_no_k_and_unknown_keys_are_left_out() {
        let link = InvitationLink {
            addresses: vec!["ws://127.0.0.1:1".into()],
            pin: None,
            code: "ABCD2345".into(),
        };
        let text = link.to_string();
        assert!(!text.contains("&k="));
        let more = format!("{text}&x=1&y");
        assert_eq!(more.parse::<InvitationLink>().unwrap(), link);
    }

    #[test]
    fn a_link_without_an_address_or_with_another_scheme_is_refused() {
        assert_eq!(
            "hamlet://pair?c=ABCD2345".parse::<InvitationLink>(),
            Err(InvitationLinkError::NoAddress)
        );
        assert_eq!(
            "https://pair?a=ws%3A%2F%2Fx&c=ABCD2345"
                .parse::<InvitationLink>(),
            Err(InvitationLinkError::Scheme)
        );
        assert_eq!(
            "hamlet://pair?a=ws%3A%2F%2Fx".parse::<InvitationLink>(),
            Err(InvitationLinkError::NoCode)
        );
        assert_eq!(
            "hamlet://pair?a=ws%3A%2F%2Fx&k=short&c=C"
                .parse::<InvitationLink>(),
            Err(InvitationLinkError::BadPin)
        );
        assert_eq!(
            "hamlet://pair?a=%zz&c=C".parse::<InvitationLink>(),
            Err(InvitationLinkError::BadEncoding)
        );
    }

    #[test]
    fn a_level_says_what_it_may_do() {
        assert!(!DeviceLevel::View.can_chat());
        assert!(
            DeviceLevel::Chat.can_chat()
                && !DeviceLevel::Chat.can_full()
        );
        assert!(
            DeviceLevel::Full.can_chat()
                && DeviceLevel::Full.can_full()
        );
    }

    #[test]
    fn repeated_addresses_keep_their_order() {
        let link = "hamlet://pair?a=b&a=a&a=c&c=X"
            .parse::<InvitationLink>()
            .unwrap();
        assert_eq!(link.addresses, ["b", "a", "c"]);
    }
}
