//! What the generated code uses of `oas3-gen-support`.

use std::fmt;

pub(crate) use better_default::Default;

#[derive(Debug)]
pub(crate) enum DiagnosticsError {
    Body(reqwest::Error),
    Json(serde_json::Error),
}

impl fmt::Display for DiagnosticsError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Body(why) => why.fmt(f),
            Self::Json(why) => {
                write!(f, "the answer could not be read: {why}")
            }
        }
    }
}

impl std::error::Error for DiagnosticsError {}

pub(crate) trait Diagnostics<T> {
    async fn json_with_diagnostics(
        self,
    ) -> Result<T, DiagnosticsError>;
}

impl<T: serde::de::DeserializeOwned> Diagnostics<T>
    for reqwest::Response
{
    async fn json_with_diagnostics(
        self,
    ) -> Result<T, DiagnosticsError> {
        let body =
            self.bytes().await.map_err(DiagnosticsError::Body)?;
        serde_json::from_slice(&body).map_err(DiagnosticsError::Json)
    }
}
