//! Provider work and the credentials the server supplies for it.

use std::collections::BTreeMap;

use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::Version;

/// Provider work requested by the server, with no provider state
/// written by the runtime.
#[derive(
    Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema,
)]
#[serde(deny_unknown_fields)]
pub struct ProviderRequest {
    pub action: ProviderRequestAction,
    #[serde(rename = "baseUrl")]
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[serde(deserialize_with = "crate::runtime::present")]
    #[schemars(with = "String")]
    pub base_url: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[serde(deserialize_with = "crate::runtime::present")]
    #[schemars(with = "Credential")]
    pub credential: Option<Credential>,
    #[schemars(length(min = 1))]
    pub id: String,
    #[serde(rename = "installationId")]
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[serde(deserialize_with = "crate::runtime::present")]
    #[schemars(with = "String")]
    pub installation_id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[serde(deserialize_with = "crate::runtime::present")]
    #[schemars(with = "ProviderRequestMethod")]
    pub method: Option<ProviderRequestMethod>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[serde(deserialize_with = "crate::runtime::present")]
    #[schemars(with = "String")]
    pub model: Option<String>,
    pub models: Vec<BTreeMap<String, Value>>,
    pub provider: String,
    pub v: Version,
}

#[derive(
    Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema,
)]
pub enum ProviderRequestAction {
    #[serde(rename = "describe")]
    Describe,
    #[serde(rename = "refresh")]
    Refresh,
    #[serde(rename = "hello")]
    Hello,
    #[serde(rename = "login")]
    Login,
    /// Reads how much of the provider's plan or key is used.
    #[serde(rename = "limits")]
    Limits,
    /// Signs out of the provider where its runtime keeps a login of
    /// its own, as Claude's program does.
    #[serde(rename = "logout")]
    Logout,
}

#[derive(
    Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema,
)]
pub enum ProviderRequestMethod {
    #[serde(rename = "key")]
    Key,
    #[serde(rename = "subscription")]
    Subscription,
}

/// A connection-owned sign-in's reply or cancellation.
#[derive(
    Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema,
)]
#[serde(deny_unknown_fields)]
pub struct ProviderControl {
    pub cancel: bool,
    #[schemars(length(min = 1))]
    pub id: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[serde(deserialize_with = "crate::runtime::present")]
    #[schemars(with = "String")]
    pub prompt: Option<String>,
    pub scope: String,
    pub v: Version,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[serde(deserialize_with = "crate::runtime::present")]
    #[schemars(with = "String")]
    pub value: Option<String>,
}

/// A transient sign-in step, never a conversation entry.
#[derive(
    Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema,
)]
#[serde(deny_unknown_fields)]
pub struct ProviderEvent {
    #[schemars(length(min = 1))]
    pub id: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[serde(deserialize_with = "crate::runtime::present")]
    #[schemars(with = "String")]
    pub prompt: Option<String>,
    pub scope: String,
    pub step: BTreeMap<String, Value>,
    pub v: Version,
}

/// The result of provider work, for the server alone; the runtime
/// never records a returned credential.
#[derive(
    Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema,
)]
#[serde(deny_unknown_fields)]
pub struct ProviderResult {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[serde(deserialize_with = "crate::runtime::present")]
    #[schemars(with = "Credential")]
    pub credential: Option<Credential>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[serde(deserialize_with = "crate::runtime::present")]
    #[schemars(with = "String")]
    pub error: Option<String>,
    #[schemars(length(min = 1))]
    pub id: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[serde(deserialize_with = "crate::runtime::present")]
    #[schemars(with = "Limits")]
    pub limits: Option<Limits>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[serde(deserialize_with = "crate::runtime::present")]
    #[schemars(with = "Vec<BTreeMap<String, Value>>")]
    pub models: Option<Vec<BTreeMap<String, Value>>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[serde(deserialize_with = "crate::runtime::present")]
    #[schemars(with = "Vec<ProviderResultProviders>")]
    pub providers: Option<Vec<ProviderResultProviders>>,
    #[schemars(length(min = 1))]
    pub re: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[serde(deserialize_with = "crate::runtime::present")]
    #[schemars(with = "String")]
    pub text: Option<String>,
    pub v: Version,
}

/// A provider and whether it signs in with a key or a subscription.
#[derive(
    Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema,
)]
#[serde(deny_unknown_fields)]
pub struct ProviderResultProviders {
    pub id: String,
    pub key: bool,
    pub name: String,
    pub subscription: bool,
}

/// A secret the server supplies for one model call, held in memory
/// alone.
#[derive(
    Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema,
)]
#[serde(tag = "type", deny_unknown_fields)]
pub enum Credential {
    #[serde(rename = "api_key")]
    ApiKey {
        #[serde(default, skip_serializing_if = "Option::is_none")]
        #[serde(deserialize_with = "crate::runtime::present")]
        #[schemars(with = "BTreeMap<String, String>")]
        env: Option<BTreeMap<String, String>>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        #[serde(deserialize_with = "crate::runtime::present")]
        #[schemars(with = "String")]
        key: Option<String>,
    },
    #[serde(rename = "oauth")]
    Oauth {
        access: String,
        expires: f64,
        extra: BTreeMap<String, Value>,
        refresh: String,
    },
}

/// A credential read or change, restricted to an authorized provider
/// scope.
#[derive(
    Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema,
)]
#[serde(deny_unknown_fields)]
pub struct CredentialRequest {
    pub action: CredentialRequestAction,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[serde(deserialize_with = "crate::runtime::present")]
    #[schemars(with = "Credential")]
    pub credential: Option<Credential>,
    #[schemars(length(min = 1))]
    pub id: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[serde(deserialize_with = "crate::runtime::present")]
    #[schemars(with = "String")]
    pub lease: Option<String>,
    pub scope: String,
    pub v: Version,
}

#[derive(
    Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema,
)]
pub enum CredentialRequestAction {
    #[serde(rename = "read")]
    Read,
    #[serde(rename = "acquire")]
    Acquire,
    #[serde(rename = "commit")]
    Commit,
    #[serde(rename = "release")]
    Release,
    #[serde(rename = "end")]
    End,
}

/// The latest credential under the host's provider lease, or a
/// rejection.
#[derive(
    Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema,
)]
#[serde(deny_unknown_fields)]
pub struct CredentialResult {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[serde(deserialize_with = "crate::runtime::present")]
    #[schemars(with = "Credential")]
    pub credential: Option<Credential>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[serde(deserialize_with = "crate::runtime::present")]
    #[schemars(with = "String")]
    pub error: Option<String>,
    #[schemars(length(min = 1))]
    pub id: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[serde(deserialize_with = "crate::runtime::present")]
    #[schemars(with = "String")]
    pub lease: Option<String>,
    #[schemars(length(min = 1))]
    pub re: String,
    pub v: Version,
}

/// How much of a provider's plan or key is used, as the provider
/// tells it.
#[derive(
    Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema,
)]
#[serde(deny_unknown_fields)]
pub struct Limits {
    /// When the provider reported it, in milliseconds since the
    /// epoch.
    pub checked: f64,
    /// The plan's name, where the provider tells it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[serde(deserialize_with = "crate::runtime::present")]
    #[schemars(with = "String")]
    pub plan: Option<String>,
    pub state: LimitsState,
    /// The windows the provider keeps. In a `limits` message, only
    /// those the turn learnt about.
    pub windows: Vec<LimitWindow>,
}

/// Whether the provider lets the plan or key be used.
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
pub enum LimitsState {
    /// It answers.
    #[serde(rename = "ok")]
    Ok,
    /// It answers and says a limit is near.
    #[serde(rename = "warning")]
    Warning,
    /// It refused, for a limit.
    #[serde(rename = "refused")]
    Refused,
    /// It tells nothing of its limits.
    #[serde(rename = "unknown")]
    Unknown,
}

/// One limit a provider keeps over a span of time, or over money.
#[derive(
    Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema,
)]
#[serde(deny_unknown_fields)]
pub struct LimitWindow {
    /// The same window across reads, such as `five_hour`.
    #[schemars(length(min = 1))]
    pub id: String,
    /// How long the window lasts, in minutes, where it is a span of
    /// time.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[serde(deserialize_with = "crate::runtime::present")]
    #[schemars(with = "f64")]
    pub length: Option<f64>,
    /// What is left and what the cap is, in US dollars, where it is
    /// money.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[serde(deserialize_with = "crate::runtime::present")]
    #[schemars(with = "LimitMoney")]
    pub money: Option<LimitMoney>,
    /// Its name for a chief, such as "Session" or "Weekly · Fable".
    #[schemars(length(min = 1))]
    pub name: String,
    /// When it resets, in milliseconds since the epoch.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[serde(deserialize_with = "crate::runtime::present")]
    #[schemars(with = "f64")]
    pub resets: Option<f64>,
    /// How much of it is used, from 0 to 100.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[serde(deserialize_with = "crate::runtime::present")]
    #[schemars(with = "f64", range(min = 0.0, max = 100.0))]
    pub used: Option<f64>,
}

/// Money left under a cap, in US dollars.
#[derive(
    Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema,
)]
#[serde(deny_unknown_fields)]
pub struct LimitMoney {
    pub cap: f64,
    pub left: f64,
}

/// What a turn learnt about a provider's limits, sent as it learns
/// it.
#[derive(
    Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema,
)]
#[serde(deny_unknown_fields)]
pub struct LimitsSeen {
    #[schemars(length(min = 1))]
    pub id: String,
    pub limits: Limits,
    #[schemars(length(min = 1))]
    pub provider: String,
    pub v: Version,
}
