//! The level each kind of client message needs (S31): the one
//! table, checked where a message is taken in.

use hamlet_protocol::client::ClientMessage;

use crate::society::devices::Level;

/// The least level that may send `message`. Every kind is named, so a
/// new one does not compile until it has a level.
pub(crate) fn required(message: &ClientMessage) -> Level {
    match message {
        ClientMessage::Hello(_)
        | ClientMessage::Prove(_)
        | ClientMessage::Pair(_)
        | ClientMessage::Open(_)
        | ClientMessage::Close(_)
        | ClientMessage::Read(_)
        | ClientMessage::WebWindow(_)
        | ClientMessage::Web(_) => Level::View,
        ClientMessage::Say(say) => {
            if say.text.trim().starts_with('/') {
                Level::Full
            } else {
                Level::Chat
            }
        }
        ClientMessage::PutImage(_)
        | ClientMessage::PutImagePart(_)
        | ClientMessage::PutFile(_)
        | ClientMessage::PutFilePart(_)
        | ClientMessage::Stop(_)
        | ClientMessage::Resume(_)
        | ClientMessage::Rewind(_)
        | ClientMessage::Compact(_)
        | ClientMessage::Withdraw(_)
        | ClientMessage::SteerNow(_)
        | ClientMessage::Retry(_) => Level::Chat,
        ClientMessage::Answer(_)
        | ClientMessage::Edit(_)
        | ClientMessage::Login(_)
        | ClientMessage::Check(_)
        | ClientMessage::Mcp(_)
        | ClientMessage::MoveWorktrees(_)
        | ClientMessage::ImportProject(_)
        | ClientMessage::Terminal(_)
        | ClientMessage::WebIde(_)
        | ClientMessage::Device(_) => Level::Full,
    }
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    const ID: &str = "6f1d1a8e-4b0c-4a53-9e3e-0b9f2d6c7a11";

    fn level(message: serde_json::Value) -> Level {
        let message = serde_json::from_value(message)
            .unwrap_or_else(|error| panic!("{error}"));
        required(&message)
    }

    #[test]
    fn each_kind_of_message_has_its_level() {
        let chat = json!({"with": 1});
        let table = [
            (
                json!({"type": "hello", "v": "0.1.0", "token": "t"}),
                Level::View,
            ),
            (
                json!({"type": "pair", "v": "0.1.0", "code": "c", "name": "n", "key": "A".repeat(43)}),
                Level::View,
            ),
            (
                json!({"type": "prove", "signature": "A".repeat(86)}),
                Level::View,
            ),
            (
                json!({"type": "open", "id": ID, "chat": chat}),
                Level::View,
            ),
            (json!({"type": "close", "chat": chat}), Level::View),
            (
                json!({"type": "read", "id": ID, "what": "models"}),
                Level::View,
            ),
            (
                json!({"type": "say", "id": ID, "to": 1, "text": "hi"}),
                Level::Chat,
            ),
            (
                json!({"type": "say", "id": ID, "to": 1, "text": " /stop all"}),
                Level::Full,
            ),
            (json!({"type": "stop", "id": ID}), Level::Chat),
            (json!({"type": "resume", "id": ID}), Level::Chat),
            (
                json!({"type": "retry", "id": ID, "to": 1}),
                Level::Chat,
            ),
            (
                json!({"type": "compact", "id": ID, "to": 1}),
                Level::Chat,
            ),
            (
                json!({"type": "withdraw", "id": ID, "chat": chat, "item": "queued:x"}),
                Level::Chat,
            ),
            (
                json!({"type": "steer-now", "id": ID, "chat": chat, "item": "queued:x"}),
                Level::Chat,
            ),
            (
                json!({"type": "rewind", "id": ID, "chat": chat, "item": "x"}),
                Level::Chat,
            ),
            (
                json!({"type": "answer", "id": ID, "wait": "w", "choice": "allow"}),
                Level::Full,
            ),
            (
                json!({"type": "check", "id": ID, "what": "connection"}),
                Level::Full,
            ),
            (
                json!({"type": "move-worktrees", "id": ID}),
                Level::Full,
            ),
            (
                json!({"type": "device", "kind": "invite", "id": ID, "level": "view"}),
                Level::Full,
            ),
        ];
        for (message, expected) in table {
            assert_eq!(level(message.clone()), expected, "{message}");
        }
    }

    #[test]
    fn levels_run_from_view_to_full() {
        assert!(
            Level::View < Level::Chat && Level::Chat < Level::Full
        );
    }
}
