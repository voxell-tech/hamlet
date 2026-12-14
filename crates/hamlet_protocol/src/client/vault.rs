//! The home's OpenRouter key and a Hamlet account's vault: the home
//! seals its key with the account's data key for the bazaar's server
//! to keep (`Read::Sealed`), or opens the one the server kept
//! (`Login::Unseal`). The window never sees the key itself.

use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

/// An OpenRouter key sealed in a Hamlet account's vault, and the data
/// key that opens it.
#[derive(
    Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema,
)]
#[serde(deny_unknown_fields)]
pub struct Unseal {
    /// The data key, as [`crate::vault::DataKey::to_base64`] writes
    /// it.
    #[serde(rename = "dataKey")]
    pub data_key: String,
    /// The key, as [`crate::vault::DataKey::seal`] seals it.
    pub sealed: String,
}
