//! Hamlet's client protocol, defined by the serde types in
//! [`client`]: the window or CLI and the server. The runtime
//! protocol, between the server and a harness runtime such as pi, is
//! `agent_runtime_protocol`.
//!
//! [`screen`] keeps a terminal's screen as both ends of the client
//! protocol draw it, and [`address`] reads and writes the addresses
//! agents and profiles are named by. [`signs`] are what a word of a
//! chief's line starts with to name an agent, a command, a skill or a
//! file.

pub mod address;
pub mod client;
pub mod fuzzy;
pub mod screen;
pub mod signs;

/// The address of the Hand.
pub const HAND: &str = "hand";
/// The agent of an address that names a hamlet's lead, whoever holds
/// the office.
pub const LEAD: &str = "lead";
