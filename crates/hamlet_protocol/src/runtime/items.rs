//! The entries a conversation keeps, as the protocol shows them.

use std::collections::BTreeMap;

use hamlet_protocol_macros::wire;
use serde_json::Value;

use crate::runtime::Usage;

/// One kept entry of a conversation, as the server shows it.
#[wire]
pub struct Item {
    /// When the entry's message was made, in milliseconds since the
    /// epoch; 0 for an entry with no message.
    pub at: u64,
    /// An assistant's answer.
    pub blocks: Option<Vec<Block>>,
    /// The call a tool result answers.
    pub call: Option<String>,
    /// The server's account of the tool's run, such as its exit
    /// code.
    pub details: Option<BTreeMap<String, Value>>,
    #[schemars(length(min = 1))]
    pub entry: String,
    pub error: Option<bool>,
    /// The words an assistant's answer failed with.
    pub failure: Option<String>,
    pub kind: ItemKind,
    pub mark: Option<Mark>,
    /// How long the tool ran.
    pub ms: Option<u64>,
    /// The request id of the input or write that placed the entry.
    pub request: Option<String>,
    /// Why an assistant's answer ended.
    pub stop: Option<String>,
    /// A user's or a tool result's words.
    pub text: String,
    /// The tool a tool result answers for.
    pub tool: Option<String>,
    pub usage: Option<Usage>,
}

#[wire]
#[serde(rename_all = "snake_case")]
pub enum ItemKind {
    User,
    Assistant,
    ToolResult,
    Summary,
    Other,
}

/// One block of an assistant's answer, in the order the answer gave
/// them.
#[wire]
#[serde(tag = "type")]
pub enum Block {
    Text {
        text: String,
    },
    Thinking {
        thinking: String,
    },
    Call {
        arguments: BTreeMap<String, Value>,
        id: String,
        name: String,
    },
}

/// An image a model is given, with its bytes in base64.
#[wire]
pub struct Picture {
    pub data: String,
    /// Its media type, such as `image/png`.
    pub mime: String,
}

/// Hamlet's own kind and data of an entry, such as a chief's line or
/// a notice, kept as the server gave them.
#[wire]
pub struct Mark {
    pub data: BTreeMap<String, Value>,
    #[schemars(length(min = 1))]
    pub kind: String,
}

/// The answer being written, before it is kept.
#[wire]
pub struct Partial {
    pub at: u64,
    pub blocks: Vec<Block>,
}
