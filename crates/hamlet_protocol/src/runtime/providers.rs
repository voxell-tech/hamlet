//! Provider work and the credentials the server supplies for it.

use std::collections::BTreeMap;

use hamlet_protocol_macros::wire;
use serde_json::Value;

use crate::Version;

/// Provider work requested by the server, with no provider state
/// written by the runtime.
#[wire]
pub struct ProviderRequest {
    pub action: ProviderRequestAction,
    pub base_url: Option<String>,
    pub credential: Option<Credential>,
    #[schemars(length(min = 1))]
    pub id: String,
    pub installation_id: Option<String>,
    pub method: Option<ProviderRequestMethod>,
    pub model: Option<String>,
    pub models: Vec<BTreeMap<String, Value>>,
    pub provider: String,
    pub v: Version,
}

#[wire]
pub enum ProviderRequestAction {
    Describe,
    Refresh,
    Hello,
    Login,
    /// Reads how much of the provider's plan or key is used.
    Limits,
    /// Signs out of the provider where its runtime keeps a login of
    /// its own, as Claude's program does.
    Logout,
}

#[wire]
pub enum ProviderRequestMethod {
    Key,
    Subscription,
}

/// A connection-owned sign-in's reply or cancellation.
#[wire]
pub struct ProviderControl {
    pub cancel: bool,
    #[schemars(length(min = 1))]
    pub id: String,
    pub prompt: Option<String>,
    pub scope: String,
    pub v: Version,
    pub value: Option<String>,
}

/// A transient sign-in step, never a conversation entry.
#[wire]
pub struct ProviderEvent {
    #[schemars(length(min = 1))]
    pub id: String,
    pub prompt: Option<String>,
    pub scope: String,
    pub step: BTreeMap<String, Value>,
    pub v: Version,
}

/// The result of provider work, for the server alone; the runtime
/// never records a returned credential.
#[wire]
pub struct ProviderResult {
    pub credential: Option<Credential>,
    pub error: Option<String>,
    #[schemars(length(min = 1))]
    pub id: String,
    pub limits: Option<Limits>,
    pub models: Option<Vec<BTreeMap<String, Value>>>,
    pub providers: Option<Vec<ProviderResultProviders>>,
    #[schemars(length(min = 1))]
    pub re: String,
    pub text: Option<String>,
    pub v: Version,
}

/// A provider and whether it signs in with a key or a subscription.
#[wire]
pub struct ProviderResultProviders {
    pub id: String,
    pub key: bool,
    pub name: String,
    pub subscription: bool,
}

/// A secret the server supplies for one model call, held in memory
/// alone.
#[wire]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum Credential {
    ApiKey {
        env: Option<BTreeMap<String, String>>,
        key: Option<String>,
    },
    Oauth {
        access: String,
        expires: f64,
        extra: BTreeMap<String, Value>,
        refresh: String,
    },
}

/// A credential read or change, restricted to an authorized provider
/// scope.
#[wire]
pub struct CredentialRequest {
    pub action: CredentialRequestAction,
    pub credential: Option<Credential>,
    #[schemars(length(min = 1))]
    pub id: String,
    pub lease: Option<String>,
    pub scope: String,
    pub v: Version,
}

#[wire]
pub enum CredentialRequestAction {
    Read,
    Acquire,
    Commit,
    Release,
    End,
}

/// The latest credential under the host's provider lease, or a
/// rejection.
#[wire]
pub struct CredentialResult {
    pub credential: Option<Credential>,
    pub error: Option<String>,
    #[schemars(length(min = 1))]
    pub id: String,
    pub lease: Option<String>,
    #[schemars(length(min = 1))]
    pub re: String,
    pub v: Version,
}

/// How much of a provider's plan or key is used, as the provider
/// tells it.
#[wire]
pub struct Limits {
    /// When the provider reported it, in milliseconds since the
    /// epoch.
    pub checked: f64,
    /// The plan's name, where the provider tells it.
    pub plan: Option<String>,
    pub state: LimitsState,
    /// The windows the provider keeps. In a `limits` message, only
    /// those the turn learnt about.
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
    /// It refused, for a limit.
    Refused,
    /// It tells nothing of its limits.
    Unknown,
}

/// One limit a provider keeps over a span of time, or over money.
#[wire]
pub struct LimitWindow {
    /// The same window across reads, such as `five_hour`.
    #[schemars(length(min = 1))]
    pub id: String,
    /// How long the window lasts, in minutes, where it is a span of
    /// time.
    pub length: Option<f64>,
    /// What is left and what the cap is, in US dollars, where it is
    /// money.
    pub money: Option<LimitMoney>,
    /// Its name for a chief, such as "Session" or "Weekly · Fable".
    #[schemars(length(min = 1))]
    pub name: String,
    /// When it resets, in milliseconds since the epoch.
    pub resets: Option<f64>,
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

/// What a turn learnt about a provider's limits, sent as it learns
/// it.
#[wire]
pub struct LimitsSeen {
    #[schemars(length(min = 1))]
    pub id: String,
    pub limits: Limits,
    #[schemars(length(min = 1))]
    pub provider: String,
    pub v: Version,
}
