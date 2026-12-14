//! A Hamlet account's OpenRouter key and the home: sealed with the
//! account's data key for the bazaar's server to keep, and opened
//! when it comes back. The data key is held for the request alone,
//! and like every secret it is scrubbed from what is shown and kept.

use anyhow::Result;
use hamlet_protocol::client::{
    ReadResult, RequestId, ServerMessage, Unseal,
};
use hamlet_protocol::vault::DataKey;
use serde_json::json;

use crate::clients::check::reply;
use crate::core::Core;
use crate::realm::credentials::Credentials;
use crate::society::rejection::Rejection;

/// The provider whose key a Hamlet account keeps.
const OPENROUTER: &str = "openrouter";

/// When an OpenRouter key runs out, as pi keeps it: never.
const EVER: u64 = 9_007_199_254_740_991;

impl Credentials {
    /// Keeps the OpenRouter key sealed in `unseal` as the home's, in
    /// the form an OpenRouter sign-in keeps it.
    pub(crate) fn unseal(
        &mut self,
        unseal: &Unseal,
    ) -> Result<Result<(), Rejection>> {
        self.remember(&unseal.data_key);
        let Some(key) = DataKey::from_base64(&unseal.data_key)
            .ok()
            .and_then(|data| data.unseal(&unseal.sealed).ok())
            .filter(|key| !key.is_empty())
        else {
            return Ok(Err(Rejection::SealedKeyRefused));
        };
        self.save_model(
            OPENROUTER,
            Some(json!({
                "type": "oauth",
                "access": key,
                "refresh": "",
                "expires": EVER,
            })),
        )?;
        Ok(Ok(()))
    }

    /// The home's OpenRouter key sealed with `data_key`, if it has
    /// one.
    pub(crate) fn sealed(
        &mut self,
        data_key: &str,
    ) -> Result<Option<String>, Rejection> {
        self.remember(data_key);
        let data = DataKey::from_base64(data_key)
            .map_err(|_| Rejection::SealedKeyRefused)?;
        let stored = self.model(OPENROUTER, "");
        Ok(stored
            .as_ref()
            .and_then(|value| {
                value["access"].as_str().or(value["key"].as_str())
            })
            .filter(|key| !key.is_empty())
            .map(|key| data.seal(key)))
    }
}

impl Core<'_, '_> {
    /// Keeps a Hamlet account's OpenRouter key as the home's and
    /// answers `id`.
    pub(super) fn login_unseal(
        &mut self,
        client: u64,
        id: &RequestId,
        unseal: &Unseal,
    ) -> Result<()> {
        let kept = self.credentials.unseal(unseal)?;
        if kept.is_ok() {
            // Another key is another cap.
            self.providers.forget_limits(OPENROUTER);
            self.publish();
        }
        self.answer(
            client,
            reply(
                id,
                kept.map(|()| "OpenRouter is connected.".into()),
            ),
        )
    }

    /// The answer to a read of the home's OpenRouter key sealed with
    /// `data_key`.
    pub(crate) fn read_sealed(
        &mut self,
        id: &RequestId,
        data_key: &str,
    ) -> ServerMessage {
        match self.credentials.sealed(data_key) {
            Ok(sealed) => ServerMessage::Read(ReadResult::Sealed {
                sealed,
                to: id.clone(),
            }),
            Err(rejection) => reply(id, Err(rejection)),
        }
    }
}

#[cfg(test)]
mod tests {
    use hamlet_testing::Scratch;

    use super::*;

    #[test]
    fn an_account_key_is_kept_as_an_openrouter_sign_in_and_its_data_key_nowhere()
     {
        let scratch = Scratch::new("vault");
        let mut credentials = Credentials::open(&scratch).unwrap();
        assert_eq!(
            credentials.sealed(&DataKey::new().to_base64()),
            Ok(None)
        );

        let data = DataKey::new();
        credentials
            .unseal(&Unseal {
                data_key: data.to_base64(),
                sealed: data.seal("sk-or-v1-synced"),
            })
            .unwrap()
            .unwrap();
        assert_eq!(
            credentials.model(OPENROUTER, ""),
            Some(
                json!({"type": "oauth", "access": "sk-or-v1-synced",
                "refresh": "", "expires": EVER})
            )
        );
        let sealed =
            credentials.sealed(&data.to_base64()).unwrap().unwrap();
        assert_eq!(data.unseal(&sealed).unwrap(), "sk-or-v1-synced");

        let other = DataKey::new();
        assert_eq!(
            credentials
                .unseal(&Unseal {
                    data_key: other.to_base64(),
                    sealed,
                })
                .unwrap(),
            Err(Rejection::SealedKeyRefused)
        );
        assert_eq!(
            credentials.sealed("not a key"),
            Err(Rejection::SealedKeyRefused)
        );
        assert_eq!(
            credentials.scrub_text(&format!(
                "{} sk-or-v1-synced",
                data.to_base64()
            )),
            "[REDACTED] [REDACTED]"
        );

        credentials.save_model(OPENROUTER, None).unwrap();
        let disk =
            std::fs::read_to_string(scratch.join("credentials.json"))
                .unwrap();
        assert!(!disk.contains(&data.to_base64()));
        assert!(!disk.contains("sk-or-v1-synced"));
    }
}
