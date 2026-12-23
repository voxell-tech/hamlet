//! Settings, model providers, checks and sign-in.

use hamlet_protocol_macros::wire;

use crate::client::RequestId;

#[wire]
pub struct SettingsView {
    /// The model a new agent under a parent runs; empty for `model`.
    pub agent_model: String,
    pub allow_net: bool,
    /// The character a profile made blank starts from.
    pub character: String,
    /// The tokens a conversation holds before it is compacted, at
    /// most; 0 for the model's window alone (C28).
    pub context_cap: i64,
    #[serde(deserialize_with = "Option::deserialize")]
    pub effort: Option<crate::Effort>,
    pub endpoints: Vec<SettingsViewEndpoints>,
    pub link: Link,
    /// The MCP servers the realm lists (C36).
    pub mcp: crate::client::McpView,
    /// The realm's model, which the Hand and new leads run.
    pub model: String,
    pub newcomers: Newcomers,
    pub unset: bool,
    /// The model a worker runs unless it is given one; empty for its
    /// starter's.
    pub worker_model: String,
    pub workspace: SettingsViewWorkspace,
}

/// Who lets a profile an agent made into the Hall. One a chief makes
/// is always let in.
#[wire]
#[derive(Copy, Default, Eq)]
pub enum Newcomers {
    /// Nobody: it moves in at once.
    Open,
    /// A chief: it waits at the harbor until a chief welcomes it.
    #[default]
    Chief,
    /// The Hand, for the chiefs, who can undo its verdict.
    Hand,
}

#[wire]
pub struct SettingsViewEndpoints {
    pub base_url: String,
    pub key: bool,
    pub name: String,
}

#[wire]
pub struct SettingsViewWorkspace {
    #[serde(rename = "move")]
    pub moving: Option<SettingsViewWorkspaceMove>,
    #[serde(deserialize_with = "Option::deserialize")]
    pub running: Option<String>,
    #[serde(deserialize_with = "Option::deserialize")]
    pub url: Option<String>,
}

#[wire]
pub struct SettingsViewWorkspaceMove {
    pub done: i64,
    pub of: i64,
    pub state: SettingsViewWorkspaceMoveState,
    pub text: String,
}

#[wire]
pub enum SettingsViewWorkspaceMoveState {
    Moving,
    Moved,
    Failed,
}

#[wire]
pub struct Endpoint {
    pub base_url: String,
    pub name: String,
}

#[wire]
pub struct Link {
    #[serde(deserialize_with = "Option::deserialize")]
    pub models: Option<i64>,
    pub state: LinkState,
    #[serde(deserialize_with = "Option::deserialize")]
    pub words: Option<String>,
}

#[wire]
pub enum LinkState {
    Untested,
    Testing,
    Connected,
    Failed,
}

#[wire]
pub struct ProviderView {
    pub configured: bool,
    pub id: String,
    pub label: String,
    /// What the provider last reported of its limits; none before it
    /// was asked, and for a provider that keeps none.
    pub limits: Option<ProviderLimits>,
    pub methods: Vec<LoginMethod>,
    pub name: String,
}

/// How much of a provider's plan or key is used, as it last reported
/// it.
#[wire]
pub struct ProviderLimits {
    /// When the provider reported it, in milliseconds since the
    /// epoch.
    pub checked: i64,
    /// The plan's name, where the provider tells it.
    pub plan: Option<String>,
    pub state: LimitsState,
    pub windows: Vec<LimitWindow>,
}

/// Whether the provider lets the plan or key be used.
#[wire]
#[derive(Copy, Eq)]
pub enum LimitsState {
    /// It answers.
    Ok,
    /// It answers and says a limit is near.
    Warning,
    /// It refused, for a limit, when the limits were reported.
    Refused,
    /// It tells nothing of its limits.
    Unknown,
}

/// One limit a provider keeps over a span of time, or over money.
#[wire]
pub struct LimitWindow {
    /// The same window across reads, such as `five_hour`.
    pub id: String,
    /// How long the window lasts, in minutes, where it is a span of
    /// time.
    pub length: Option<i64>,
    /// What is left and what the cap is, where it is money.
    pub money: Option<LimitMoney>,
    /// Its name, such as "Session" or "Weekly · Fable".
    pub name: String,
    /// When it resets, in milliseconds since the epoch.
    pub resets: Option<i64>,
    /// How much of it is used, from 0 to 100.
    #[schemars(range(min = 0.0, max = 100.0))]
    pub used: Option<f64>,
}

/// Money left under a cap, in US dollars.
#[wire]
pub struct LimitMoney {
    pub cap: f64,
    pub left: f64,
}

#[wire]
pub struct Listed {
    #[serde(deserialize_with = "Option::deserialize")]
    pub context: Option<i64>,
    /// The effort the model thinks at unless asked otherwise; none
    /// while unknown.
    #[serde(deserialize_with = "Option::deserialize")]
    pub default_effort: Option<crate::Effort>,
    /// The efforts the model can be asked for, weakest first; none
    /// are listed while they are unknown.
    pub efforts: Vec<crate::Effort>,
    /// Whether the model's provider has a fast tier it can be asked
    /// for.
    pub fast: bool,
    /// What the model takes of images; none when it takes no images.
    pub images: Option<crate::client::ImageInput>,
    pub name: String,
    pub note: String,
    #[serde(deserialize_with = "Option::deserialize")]
    pub price: Option<Price>,
    pub priced: ListedPriced,
    /// What its provider calls it, such as `Claude Opus 4.8`; empty
    /// when the provider reports no name.
    pub title: String,
}

#[wire]
pub enum ListedPriced {
    Unknown,
    Listed,
    Assigned,
    Yours,
}

impl ListedPriced {
    /// Whether a chief can set the model's price and images: unless
    /// its provider lists its price (S30).
    pub fn settable(&self) -> bool {
        *self != Self::Listed
    }
}

#[wire]
pub struct Price {
    pub input: f64,
    pub output: f64,
}

#[wire]
#[serde(tag = "what")]
pub enum Check {
    Model {
        id: RequestId,
        model: Option<String>,
    },
    Connection {
        id: RequestId,
    },
    /// Asks each signed-in provider how much of its limits is used,
    /// unless it told so in the last minute.
    Limits {
        id: RequestId,
    },
}

#[wire]
pub struct MoveWorktrees {
    pub id: RequestId,
}

#[wire]
#[serde(untagged)]
pub enum Login {
    Start {
        id: RequestId,
        start: LoginStart,
    },
    Reply {
        id: RequestId,
        reply: LoginReply,
    },
    Cancel {
        cancel: String,
        id: RequestId,
    },
    /// Signs out of the provider `forget` names, or removes its key.
    Forget {
        forget: String,
        id: RequestId,
    },
}

#[wire]
pub struct LoginStart {
    pub method: LoginMethod,
    pub provider: String,
}

#[wire]
pub struct LoginReply {
    pub login: String,
    pub value: String,
}

#[wire]
pub enum LoginMethod {
    Key,
    Subscription,
}

#[wire]
pub struct LoginProgress {
    pub login: String,
    pub step: LoginStep,
    pub to: Option<RequestId>,
}

#[wire]
#[serde(untagged)]
pub enum LoginStep {
    Url {
        instructions: Option<String>,
        url: String,
    },
    Code {
        code: String,
    },
    Prompt {
        prompt: String,
        secret: bool,
    },
    Progress {
        progress: String,
    },
    Done {
        done: String,
    },
    Failed {
        failed: String,
    },
}
