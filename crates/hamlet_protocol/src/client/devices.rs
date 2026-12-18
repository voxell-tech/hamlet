//! The devices a chief pairs with the server: each reaches it with a
//! token of its own, at a level, and can be revoked (S31).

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
    #[schemars(with = "i64")]
    pub last_seen: Option<i64>,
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
    pub v: Version,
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
    /// Revokes a device: its token stops working and its open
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

/// The answer to a `pair` that worked, with the token the device
/// keeps and sends in `hello` from now on. It is sent once and the
/// server keeps only a hash of it.
#[derive(
    Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema,
)]
#[serde(deny_unknown_fields)]
pub struct Paired {
    pub device: DeviceId,
    pub level: DeviceLevel,
    pub name: String,
    pub token: String,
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
    /// The SHA-256 of the server's public key, in 43 characters of
    /// unpadded URL-safe base64, that a `wss://` address must
    /// present; left out while the addresses are plain loopback
    /// ones.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[serde(deserialize_with = "crate::client::present")]
    #[schemars(with = "String")]
    pub pin: Option<String>,
    pub to: RequestId,
}
