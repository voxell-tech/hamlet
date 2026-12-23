//! What an agent waits on a chief for, and the chief's answers.

use hamlet_protocol_macros::wire;

use crate::client::{AgentId, Change, ChatRef, ProfileId, RequestId};

#[wire]
pub struct Wait {
    pub about: String,
    #[serde(deserialize_with = "Option::deserialize")]
    pub agent: Option<AgentId>,
    pub answers: Vec<Choice>,
    pub asked: u64,
    pub by: String,
    #[serde(deserialize_with = "Option::deserialize")]
    pub change: Option<Change>,
    #[serde(deserialize_with = "Option::deserialize")]
    pub chat: Option<ChatRef>,
    pub detail: WaitDetail,
    pub id: String,
    pub since: u64,
    pub subject: String,
}

#[wire]
pub enum WaitDanger {
    Network,
    Unconfined,
    Destructive,
    Reserved,
    Edit,
    Command,
    /// Files an agent sends that are over what it may send alone.
    Send,
    /// A call of an MCP tool that may change something outside the
    /// realm.
    Act,
    /// A folder an agent proposes for its hamlet to work on.
    Folder,
}

#[wire]
#[serde(tag = "kind")]
pub enum WaitDetail {
    Approval {
        #[serde(deserialize_with = "Option::deserialize")]
        always: Option<Lasting>,
        danger: WaitDanger,
        /// The words after the agent's name.
        says: String,
        /// What the agent says the call is for.
        reason: Option<String>,
        /// What makes the call risky.
        risk: Option<String>,
        /// What allowing it lets happen.
        effect: Option<String>,
    },
    Fault {
        /// The cause, when a chief sets it up once for every agent.
        #[serde(deserialize_with = "Option::deserialize")]
        setup: Option<Setup>,
    },
    Question {
        questions: Questions,
    },
    Objection {},
    /// A profile an agent made, waiting at the harbor to be let into
    /// the Hall.
    Newcomer {
        profile: ProfileId,
    },
    /// An MCP server an agent asks a chief to add, as its entry would
    /// be; `allow` adds it.
    McpServer {
        name: String,
        entry: crate::client::McpEntry,
    },
}

/// A fault's cause a chief sets up once for every agent.
#[wire]
#[derive(Eq, Hash)]
pub struct Setup {
    pub cause: SetupCause,
    /// The model the agent runs, as `provider::id`; empty when none
    /// is chosen.
    pub model: String,
}

#[wire]
#[derive(Copy, Eq, Hash)]
pub enum SetupCause {
    /// No model is set up, or the one chosen is not available.
    Model,
    /// The model's provider refused the credentials, or has none.
    Credentials,
}

#[wire]
pub enum Lasting {
    /// The rest of the agent's conversation.
    Conversation,
    /// A grant, until a chief revokes it.
    Grant,
}

#[wire]
pub struct Answer {
    pub choice: Choice,
    pub id: RequestId,
    #[schemars(length(min = 1))]
    pub picks: Option<Vec<Pick>>,
    pub text: Option<String>,
    pub wait: String,
}

#[wire]
pub enum Choice {
    Allow,
    Always,
    Deny,
    Go,
    Withdraw,
    Reply,
    Dismiss,
    /// Lets a newcomer into the Hall.
    Welcome,
}

#[wire]
#[serde(tag = "kind")]
pub enum Pick {
    Offer { index: u64 },
    Words { text: String },
}

#[wire]
pub struct Offer {
    pub description: String,
    pub title: String,
}

#[wire]
#[serde(rename_all = "snake_case")]
pub struct Question {
    pub description: String,
    pub options: Vec<Offer>,
    pub question: String,
    pub text_input: bool,
}

#[wire]
pub struct Questions {
    pub message: String,
    #[schemars(length(min = 1))]
    pub questions: Vec<Question>,
}
