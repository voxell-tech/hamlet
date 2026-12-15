//! Creating, feeding, forking and closing a runtime's conversations,
//! and what it reports of them.

use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::Version;
use crate::runtime::{Item, Mark, ModelRef, Partial, Picture};

/// Creates a conversation once per `key`; asking again answers with
/// the same conversation.
#[derive(
    Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema,
)]
#[serde(deny_unknown_fields)]
pub struct Create {
    /// The id of the agent it is for.
    pub agent: u64,
    /// The entries it begins with, kept in order before any input,
    /// for a conversation brought in from another program.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub earlier: Vec<Earlier>,
    pub kind: ConversationKind,
    #[schemars(length(min = 1))]
    pub id: String,
    #[schemars(length(min = 1))]
    pub key: String,
    pub model: ModelRef,
    pub v: Version,
}

/// An entry a created conversation begins with. Times are
/// milliseconds since the epoch.
#[derive(
    Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema,
)]
#[serde(tag = "type", rename_all = "lowercase", deny_unknown_fields)]
pub enum Earlier {
    /// A person's message, given to the model, kept with `mark`.
    User { at: u64, mark: Mark, text: String },
    /// An answer in words, given to the model.
    Assistant {
        at: u64,
        /// The model that gave it, as its source names it.
        #[schemars(length(min = 1))]
        model: String,
        /// The program it came from.
        #[schemars(length(min = 1))]
        source: String,
        text: String,
    },
    /// An entry only people see.
    Note { mark: Mark },
}

/// What a conversation is for.
#[derive(
    Clone,
    Copy,
    Debug,
    PartialEq,
    Eq,
    Serialize,
    Deserialize,
    JsonSchema,
)]
#[serde(rename_all = "lowercase")]
pub enum ConversationKind {
    /// The agent's one conversation, with the chiefs and the agents
    /// that write to it.
    Chat,
    /// A worker's one task.
    Worker,
    /// A one-off call with its own instructions.
    Errand,
    /// The agent tidying what it learned.
    Dream,
}

/// The conversation created or forked, by the id the runtime made for
/// it.
#[derive(
    Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema,
)]
#[serde(deny_unknown_fields)]
pub struct Created {
    #[schemars(length(min = 1))]
    pub conversation: String,
    #[schemars(length(min = 1))]
    pub id: String,
    #[schemars(length(min = 1))]
    pub re: String,
    pub v: Version,
}

/// An input for a conversation, admitted once by its request id.
#[derive(
    Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema,
)]
#[serde(deny_unknown_fields)]
pub struct Submit {
    pub content: String,
    #[schemars(length(min = 1))]
    pub conversation: String,
    #[schemars(length(min = 1))]
    pub id: String,
    /// The images that go with `content`, in its message.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub images: Vec<Picture>,
    /// Hamlet's kind and data for the entry that places it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[serde(deserialize_with = "crate::runtime::present")]
    #[schemars(with = "Mark")]
    pub mark: Option<Mark>,
    #[schemars(length(min = 1))]
    pub request: String,
    pub steer: bool,
    pub v: Version,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[serde(deserialize_with = "crate::runtime::present")]
    #[schemars(with = "u64", range(min = 1))]
    pub window: Option<u64>,
}

/// An entry written without a turn, admitted once by its request id:
/// one only people see, or with `content`, words for the model's
/// context.
#[derive(
    Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema,
)]
#[serde(deny_unknown_fields)]
pub struct Write {
    /// Written at a boundary, so the inputs queued behind a run that
    /// ended without them are placed after it and run.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[serde(deserialize_with = "crate::runtime::present")]
    #[schemars(with = "bool")]
    pub boundary: Option<bool>,
    /// Words the model is given as a user message from now on.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[serde(deserialize_with = "crate::runtime::present")]
    #[schemars(with = "String")]
    pub content: Option<String>,
    #[schemars(length(min = 1))]
    pub conversation: String,
    #[schemars(length(min = 1))]
    pub id: String,
    pub mark: Mark,
    #[schemars(length(min = 1))]
    pub request: String,
    pub v: Version,
}

/// Summarizes the earlier part of a conversation now, placing the
/// summary when idle or at its next boundary. Answered by `admitted`.
#[derive(
    Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema,
)]
#[serde(deny_unknown_fields)]
pub struct Compact {
    #[schemars(length(min = 1))]
    pub conversation: String,
    #[schemars(length(min = 1))]
    pub id: String,
    /// What the summary must keep, beside the harness's own wants.
    pub instructions: String,
    #[schemars(length(min = 1))]
    pub request: String,
    pub v: Version,
}

/// Sets the tools a conversation offers from its next request, kept
/// in the runtime's store; asking again sets the same.
#[derive(
    Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema,
)]
#[serde(deny_unknown_fields)]
pub struct Configure {
    #[schemars(length(min = 1))]
    pub conversation: String,
    #[schemars(length(min = 1))]
    pub id: String,
    pub tools: ConfigureTools,
    pub v: Version,
}

/// Exactly the `only` tools, or every tool but the `remove` ones.
#[derive(
    Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema,
)]
#[serde(untagged, deny_unknown_fields)]
pub enum ConfigureTools {
    Only {
        #[schemars(inner(length(min = 1)))]
        only: Vec<String>,
    },
    Remove {
        #[schemars(inner(length(min = 1)))]
        remove: Vec<String>,
    },
}

/// The conversation's tools are set.
#[derive(
    Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema,
)]
#[serde(deny_unknown_fields)]
pub struct Configured {
    #[schemars(length(min = 1))]
    pub id: String,
    #[schemars(length(min = 1))]
    pub re: String,
    pub v: Version,
}

/// Copies a conversation up to the entry `at`, once per `key`;
/// answered with the copy as `created`.
#[derive(
    Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema,
)]
#[serde(deny_unknown_fields)]
pub struct Fork {
    #[schemars(length(min = 1))]
    pub at: String,
    #[schemars(length(min = 1))]
    pub conversation: String,
    #[schemars(length(min = 1))]
    pub id: String,
    #[schemars(length(min = 1))]
    pub key: String,
    pub v: Version,
}

/// The input is kept in the runtime's store; a repeated request
/// answers as the first did.
#[derive(
    Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema,
)]
#[serde(deny_unknown_fields)]
pub struct Admitted {
    /// What the harness said of an unanswered input.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[serde(deserialize_with = "crate::runtime::present")]
    #[schemars(with = "Value")]
    pub detail: Option<Value>,
    #[schemars(length(min = 1))]
    pub id: String,
    #[schemars(length(min = 1))]
    pub re: String,
    /// Why an unanswered input ended.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[serde(deserialize_with = "crate::runtime::present")]
    #[schemars(with = "String")]
    pub reason: Option<String>,
    pub status: AdmittedStatus,
    pub submission: String,
    pub v: Version,
}

#[derive(
    Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema,
)]
pub enum AdmittedStatus {
    #[serde(rename = "queued")]
    Queued,
    #[serde(rename = "placed")]
    Placed,
    #[serde(rename = "done")]
    Done,
    #[serde(rename = "unanswered")]
    Unanswered,
}

/// Stops a conversation's running turn and drops its queue.
#[derive(
    Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema,
)]
#[serde(deny_unknown_fields)]
pub struct Cancel {
    #[schemars(length(min = 1))]
    pub conversation: String,
    #[schemars(length(min = 1))]
    pub id: String,
    pub v: Version,
}

/// The conversation's turn is stopped and its queue dropped.
#[derive(
    Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema,
)]
#[serde(deny_unknown_fields)]
pub struct Cancelled {
    #[schemars(length(min = 1))]
    pub id: String,
    #[schemars(length(min = 1))]
    pub re: String,
    pub v: Version,
}

/// Takes back an input the runtime admitted and holds, before its
/// conversation reads it. Answered by `withdrawn`.
#[derive(
    Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema,
)]
#[serde(deny_unknown_fields)]
pub struct Withdraw {
    #[schemars(length(min = 1))]
    pub conversation: String,
    #[schemars(length(min = 1))]
    pub id: String,
    /// The input's submission, as `admitted` named it.
    #[schemars(length(min = 1))]
    pub submission: String,
    pub v: Version,
}

/// What became of a withdrawn input.
#[derive(
    Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema,
)]
pub enum WithdrawnHow {
    /// It is taken back and its submission ends unanswered; no
    /// entry holds it.
    #[serde(rename = "withdrawn")]
    Withdrawn,
    /// The conversation placed it first: its entry stays.
    #[serde(rename = "placed")]
    Placed,
    /// It had ended already.
    #[serde(rename = "ended")]
    Ended,
    /// The runtime does not know the submission.
    #[serde(rename = "unknown")]
    Unknown,
}

/// The answer to `withdraw`.
#[derive(
    Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema,
)]
#[serde(deny_unknown_fields)]
pub struct Withdrawn {
    pub how: WithdrawnHow,
    #[schemars(length(min = 1))]
    pub id: String,
    #[schemars(length(min = 1))]
    pub re: String,
    pub v: Version,
}

/// Asks for a page of a conversation's kept entries, newest last,
/// before the entry `before`.
#[derive(
    Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema,
)]
#[serde(deny_unknown_fields)]
pub struct History {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[serde(deserialize_with = "crate::runtime::present")]
    #[schemars(with = "String")]
    pub before: Option<String>,
    #[schemars(length(min = 1))]
    pub conversation: String,
    #[schemars(length(min = 1))]
    pub id: String,
    #[schemars(range(min = 1, max = 200))]
    pub limit: u64,
    pub v: Version,
}

/// A page of kept entries, and whether earlier ones remain.
#[derive(
    Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema,
)]
#[serde(deny_unknown_fields)]
pub struct Page {
    pub earlier: bool,
    #[schemars(length(min = 1))]
    pub id: String,
    pub items: Vec<Item>,
    #[schemars(length(min = 1))]
    pub re: String,
    pub v: Version,
}

/// Stops the runtime in order: its running work is signalled and
/// waited on, then it exits.
#[derive(
    Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema,
)]
#[serde(deny_unknown_fields)]
pub struct Close {
    #[schemars(length(min = 1))]
    pub id: String,
    pub v: Version,
}

/// Asks what each of the runtime's conversations is doing.
#[derive(
    Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema,
)]
#[serde(deny_unknown_fields)]
pub struct Status {
    #[schemars(length(min = 1))]
    pub id: String,
    pub v: Version,
}

/// Whether each of the runtime's conversations is running.
#[derive(
    Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema,
)]
#[serde(deny_unknown_fields)]
pub struct Statuses {
    pub conversations: Vec<StatusesConversations>,
    #[schemars(length(min = 1))]
    pub id: String,
    #[schemars(length(min = 1))]
    pub re: String,
    pub v: Version,
}

/// Whether one conversation is running.
#[derive(
    Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema,
)]
#[serde(deny_unknown_fields)]
pub struct StatusesConversations {
    #[schemars(length(min = 1))]
    pub conversation: String,
    pub running: bool,
}

/// A conversation's state, sent as it changes: whether it runs, its
/// queued inputs and the answer being written.
#[derive(
    Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema,
)]
#[serde(deny_unknown_fields)]
pub struct Live {
    /// Whether the earlier part of the conversation is being
    /// summarized.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub compacting: bool,
    /// The tokens the model's context holds now, as last measured;
    /// none while unknown.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[serde(deserialize_with = "crate::runtime::present")]
    #[schemars(with = "u64")]
    pub context: Option<u64>,
    #[schemars(length(min = 1))]
    pub conversation: String,
    #[schemars(length(min = 1))]
    pub id: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[serde(deserialize_with = "crate::runtime::present")]
    #[schemars(with = "Partial")]
    pub partial: Option<Partial>,
    pub pending: u64,
    pub running: bool,
    pub v: Version,
}

/// An input or write that ended, by its request id.
#[derive(
    Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema,
)]
#[serde(deny_unknown_fields)]
pub struct Settled {
    #[schemars(length(min = 1))]
    pub conversation: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[serde(deserialize_with = "crate::runtime::present")]
    #[schemars(with = "Value")]
    pub detail: Option<Value>,
    #[schemars(length(min = 1))]
    pub id: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[serde(deserialize_with = "crate::runtime::present")]
    #[schemars(with = "String")]
    pub reason: Option<String>,
    #[schemars(length(min = 1))]
    pub request: String,
    pub status: SettledStatus,
    pub v: Version,
}

#[derive(
    Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema,
)]
pub enum SettledStatus {
    #[serde(rename = "done")]
    Done,
    #[serde(rename = "unanswered")]
    Unanswered,
}

/// An entry the runtime kept.
#[derive(
    Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema,
)]
#[serde(deny_unknown_fields)]
pub struct Kept {
    #[schemars(length(min = 1))]
    pub conversation: String,
    #[schemars(length(min = 1))]
    pub id: String,
    pub item: Item,
    pub v: Version,
}

/// The call may not be made, in words of what ran out. With `notice`,
/// the runtime keeps it and ends the turn as stopped rather than
/// failed.
#[derive(
    Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema,
)]
#[serde(deny_unknown_fields)]
pub struct Stopped {
    #[schemars(length(min = 1))]
    pub id: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[serde(deserialize_with = "crate::runtime::present")]
    #[schemars(with = "Mark")]
    pub notice: Option<Mark>,
    #[schemars(length(min = 1))]
    pub re: String,
    pub v: Version,
    pub words: String,
}

/// Asks whether a final answer stands, before the run ends with it.
#[derive(
    Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema,
)]
#[serde(deny_unknown_fields)]
pub struct Yield {
    pub answer: Item,
    #[schemars(length(min = 1))]
    pub conversation: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[serde(deserialize_with = "crate::runtime::present")]
    #[schemars(with = "bool")]
    pub history: Option<bool>,
    #[schemars(length(min = 1))]
    pub id: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[serde(deserialize_with = "crate::runtime::present")]
    #[schemars(with = "String")]
    pub input: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[serde(deserialize_with = "crate::runtime::present")]
    #[schemars(with = "bool")]
    pub retried: Option<bool>,
    #[serde(rename = "summaryFailure")]
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[serde(deserialize_with = "crate::runtime::present")]
    #[schemars(with = "String")]
    pub summary_failure: Option<String>,
    pub v: Version,
}

/// The answer stands, or fails with `words`, after which the run
/// ends; `notice` is kept with the failure.
#[derive(
    Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema,
)]
#[serde(deny_unknown_fields)]
pub struct Verdict {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[serde(deserialize_with = "crate::runtime::present")]
    #[schemars(with = "bool")]
    pub compact: Option<bool>,
    #[schemars(length(min = 1))]
    pub id: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[serde(deserialize_with = "crate::runtime::present")]
    #[schemars(with = "Mark")]
    pub notice: Option<Mark>,
    #[schemars(length(min = 1))]
    pub re: String,
    pub v: Version,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[serde(deserialize_with = "crate::runtime::present")]
    #[schemars(with = "String")]
    pub words: Option<String>,
}
