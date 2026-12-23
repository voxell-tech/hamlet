//! Model calls: the model chosen, its price, and the usage charged.

use hamlet_protocol_macros::wire;

use crate::Version;
use crate::runtime::Credential;

/// A model by its provider and id, and the address it is served at
/// when that is not the provider's own.
#[wire]
pub struct ModelRef {
    #[schemars(length(min = 1))]
    pub base_url: Option<String>,
    #[schemars(length(min = 1))]
    pub id: String,
    #[schemars(length(min = 1))]
    pub provider: String,
}

/// A model's price in dollars per million tokens.
#[wire]
pub struct Price {
    #[schemars(range(min = 0))]
    pub cache_read: f64,
    #[schemars(range(min = 0))]
    pub cache_write: f64,
    #[schemars(range(min = 0))]
    pub input: f64,
    #[schemars(range(min = 0))]
    pub output: f64,
}

/// The model one call is made with, as the server chose it; a size it
/// does not know is the model's own.
#[wire]
pub struct Selection {
    #[schemars(range(min = 1))]
    pub context_window: Option<u64>,
    /// How hard the model thinks; its own default when absent.
    pub effort: Option<crate::Effort>,
    /// Whether the call requests the provider's fast tier.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub fast: bool,
    /// Whether the model takes images, which the server says of it
    /// whatever its provider lists.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub images: bool,
    #[schemars(range(min = 1))]
    pub max_tokens: Option<u64>,
    pub model: ModelRef,
    pub price: Price,
}

/// Tokens of one model call and its cost in dollars.
#[wire]
pub struct Usage {
    #[schemars(range(min = 0))]
    pub billed: Option<f64>,
    pub cache_read: u64,
    pub cache_write: u64,
    #[schemars(range(min = 0))]
    pub cost: f64,
    pub estimated_tokens: Option<u64>,
    pub first_token_ms: Option<u64>,
    pub input: u64,
    pub ms: Option<u64>,
    pub output: u64,
    pub reasoning: Option<u64>,
    pub stop: Option<String>,
}

/// Asks before each model call.
#[wire]
pub struct Attempt {
    #[schemars(length(min = 1))]
    pub conversation: String,
    #[schemars(length(min = 1))]
    pub id: String,
    #[schemars(length(min = 1))]
    pub key: String,
    pub model: ModelRef,
    /// The runtime's id of the input the conversation is answering.
    pub submission: Option<String>,
    pub v: Version,
}

/// The call may be made with the model the server chose, and the
/// credential it needs.
#[wire]
pub struct Allowance {
    pub credential: Option<Credential>,
    #[schemars(length(min = 1))]
    pub id: String,
    #[schemars(length(min = 1))]
    pub re: String,
    pub selection: Selection,
    pub v: Version,
}

/// The usage of an allowed attempt, before its answer is kept.
#[wire]
pub struct UsageReport {
    #[schemars(length(min = 1))]
    pub id: String,
    #[schemars(length(min = 1))]
    pub key: String,
    pub usage: Usage,
    pub v: Version,
}

/// The usage is charged, once however often it was reported.
#[wire]
pub struct Charged {
    #[schemars(length(min = 1))]
    pub id: String,
    #[schemars(length(min = 1))]
    pub re: String,
    pub v: Version,
}
