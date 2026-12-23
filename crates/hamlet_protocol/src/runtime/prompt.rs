//! The prompt's sections, and scrubbing credentials out of what is
//! kept.

use hamlet_protocol_macros::wire;
use serde_json::Value;

use crate::Version;

/// Requests a conversation's prompt sections before each model call.
#[wire]
pub struct Prompt {
    #[schemars(length(min = 1))]
    pub conversation: String,
    #[schemars(length(min = 1))]
    pub id: String,
    /// The runtime's submission id of the input whose turn makes the
    /// call.
    pub input: Option<String>,
    pub v: Version,
}

/// A prompt section by name, rendered in order before each model
/// call.
#[wire]
pub struct Section {
    #[schemars(length(min = 1))]
    pub name: String,
    pub text: String,
}

/// A conversation's prompt sections, in order.
#[wire]
pub struct Sections {
    #[schemars(length(min = 1))]
    pub id: String,
    #[schemars(length(min = 1))]
    pub re: String,
    pub sections: Vec<Section>,
    pub v: Version,
}

/// Asks to remove the server's known credentials from a value before
/// the runtime keeps or shows it.
#[wire]
pub struct Scrub {
    #[schemars(length(min = 1))]
    pub id: String,
    pub v: Version,
    pub value: Value,
}

/// The value with the server's known credentials removed.
#[wire]
pub struct Scrubbed {
    #[schemars(length(min = 1))]
    pub id: String,
    #[schemars(length(min = 1))]
    pub re: String,
    pub v: Version,
    pub value: Value,
}
