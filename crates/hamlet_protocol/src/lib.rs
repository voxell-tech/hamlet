//! Hamlet's protocols, defined by these serde types:
//!
//! - [`client`]: the window or CLI and the server.
//! - [`runtime`]: the server and a harness runtime, such as pi or a
//!   harness written in Rust.
//!
//! [`screen`] keeps a terminal's screen as both ends of the client
//! protocol draw it, and [`address`] reads and writes the addresses
//! agents and profiles are named by. [`signs`] are what a word of a
//! chief's line starts with to name an agent, a command, a skill or a
//! file.

use hamlet_protocol_macros::wire;

pub mod address;
pub mod client;
pub mod fuzzy;
pub mod runtime;
pub mod screen;
pub mod signs;
mod version;

pub use version::{BadVersion, Version};

/// The address of the Hand.
pub const HAND: &str = "hand";
/// The agent of an address that names a hamlet's lead, whoever holds
/// the office.
pub const LEAD: &str = "lead";

/// How hard a model thinks before it answers, where its provider
/// lets it be asked.
#[wire]
#[derive(Copy, Eq)]
#[serde(rename_all = "lowercase")]
pub enum Effort {
    Off,
    Minimal,
    Low,
    Medium,
    High,
    XHigh,
    Max,
}

/// A field that is present, so `null` is refused rather than read as
/// absent.
pub(crate) fn present<'de, D, T>(
    deserializer: D,
) -> Result<Option<T>, D::Error>
where
    D: serde::Deserializer<'de>,
    T: serde::Deserialize<'de>,
{
    T::deserialize(deserializer).map(Some)
}
