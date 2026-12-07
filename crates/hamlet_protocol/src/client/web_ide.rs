//! The web IDE a Web panel shows on a hamlet's folders.

use std::collections::BTreeMap;

use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

use crate::client::RequestId;

/// Asks for the address of a web IDE on `hamlet`'s folders, and
/// read-only on those it worked on before, started if it is not
/// running or anew if they changed. It is answered with a reply of
/// the kind `address` whose text is the address, or an error reply
/// that says why there is none. Asked again with another `theme`
/// alone, the IDE that runs takes it at once and the address stays.
#[derive(
    Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema,
)]
#[serde(deny_unknown_fields)]
pub struct WebIde {
    pub hamlet: String,
    pub id: RequestId,
    /// The colours to draw it in: the window's theme. Without one it
    /// keeps its own, light or dark as the computer is.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub theme: Option<WebIdeTheme>,
}

/// A web IDE's colours, by VS Code's names for them.
#[derive(
    Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema,
)]
#[serde(deny_unknown_fields)]
pub struct WebIdeTheme {
    /// Whether it is dark: what the colours leave out, VS Code draws
    /// from its own dark or light theme.
    pub dark: bool,
    /// Each colour of the workbench as `#rrggbb` or `#rrggbbaa`, by
    /// its name, such as `editor.background`.
    pub colors: BTreeMap<String, String>,
    /// The colours of code, by TextMate scope.
    pub tokens: Vec<TokenColor>,
}

/// How code of some TextMate scopes is drawn.
#[derive(
    Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema,
)]
#[serde(deny_unknown_fields)]
pub struct TokenColor {
    pub scope: Vec<String>,
    /// As `#rrggbb`; none keeps the colour.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub foreground: Option<String>,
    /// `italic`, `bold` or `underline`, space-separated; none keeps
    /// the style.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub font_style: Option<String>,
}
