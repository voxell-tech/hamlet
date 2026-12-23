//! The tools a conversation may offer, and the server's say on each
//! call.

use std::collections::BTreeMap;

use hamlet_protocol_macros::wire;
use serde_json::Value;

use crate::Version;

/// Replaces the runtime's tool definitions before its next request.
#[wire]
pub struct Tools {
    #[schemars(length(min = 1))]
    pub id: String,
    pub tools: Vec<ToolSpec>,
    pub v: Version,
}

/// A tool the server runs, as the model is offered it.
#[wire]
pub struct ToolSpec {
    pub description: String,
    #[schemars(length(min = 1))]
    pub name: String,
    /// The JSON Schema of its arguments.
    pub parameters: BTreeMap<String, Value>,
    /// Whether a call cut off before its result was kept may run
    /// again; one that may not answers that it was cut off.
    pub replay: ToolSpecReplay,
    /// Which end of a result past the runtime's output limits it
    /// keeps; without it, the head.
    pub retain: Option<ToolSpecRetain>,
}

#[wire]
pub enum ToolSpecReplay {
    Safe,
    Unsafe,
}

#[wire]
#[derive(Copy)]
pub enum ToolSpecRetain {
    Head,
    Tail,
}

/// Asks early whether a tool call may run, so a wait shows before the
/// call is kept as begun.
#[wire]
pub struct Allow {
    pub arguments: BTreeMap<String, Value>,
    #[schemars(length(min = 1))]
    pub conversation: String,
    #[schemars(length(min = 1))]
    pub id: String,
    /// The runtime's submission id of the input whose turn makes the
    /// call.
    pub input: Option<String>,
    #[schemars(length(min = 1))]
    pub key: String,
    #[schemars(length(min = 1))]
    pub tool: String,
    pub v: Version,
}

/// The call may run.
#[wire]
pub struct Allowed {
    #[schemars(length(min = 1))]
    pub id: String,
    #[schemars(length(min = 1))]
    pub re: String,
    pub v: Version,
}

/// The call waits for a chief; nothing is kept of it as a result.
/// Asked again once `key` is answered.
#[wire]
pub struct Waiting {
    #[schemars(length(min = 1))]
    pub id: String,
    #[schemars(length(min = 1))]
    pub key: String,
    #[schemars(length(min = 1))]
    pub re: String,
    pub v: Version,
    pub words: String,
}

/// The call may not run, in words for the agent.
#[wire]
pub struct Rejection {
    #[schemars(length(min = 1))]
    pub id: String,
    #[schemars(length(min = 1))]
    pub re: String,
    pub v: Version,
    pub words: String,
}

/// A wait for the operation `key` was answered, so asking again may
/// get further.
#[wire]
pub struct Answered {
    #[schemars(length(min = 1))]
    pub id: String,
    #[schemars(length(min = 1))]
    pub key: String,
    pub v: Version,
}

/// Carries out a tool call under its operation key; the server
/// decides as it runs.
#[wire]
pub struct Operation {
    pub arguments: BTreeMap<String, Value>,
    #[schemars(length(min = 1))]
    pub conversation: String,
    #[schemars(length(min = 1))]
    pub id: String,
    /// The runtime's submission id of the input whose turn makes the
    /// call.
    pub input: Option<String>,
    #[schemars(length(min = 1))]
    pub key: String,
    #[schemars(length(min = 1))]
    pub tool: String,
    pub v: Version,
}

/// The marked result of an operation, for the agent.
#[wire]
pub struct Result {
    pub details: Option<BTreeMap<String, Value>>,
    pub diagnostics: Option<Vec<Diagnostic>>,
    pub error: bool,
    #[schemars(length(min = 1))]
    pub id: String,
    /// Images the result holds, given to the model after `text`.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub images: Vec<crate::runtime::Picture>,
    #[schemars(length(min = 1))]
    pub re: String,
    pub text: String,
    pub v: Version,
}

/// The server's note on a tool's run, shown to the model after its
/// output.
#[wire]
pub struct Diagnostic {
    pub code: String,
    pub message: String,
    pub severity: DiagnosticSeverity,
}

#[wire]
pub enum DiagnosticSeverity {
    Error,
    Warn,
    Info,
}
