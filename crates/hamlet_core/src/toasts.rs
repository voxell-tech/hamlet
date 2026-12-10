//! What a part says to the chief in a toast over the world: something
//! that happened, an offer that stays until it is taken, or how a
//! request it sent was answered.

use bevy::clipboard::Clipboard;
use bevy::ecs::event::Event;
use bevy::ecs::world::World;
use hamlet_client::outbox::RequestId;
use hamlet_ui::theme::StatusKind;
use hamlet_ui::widgets::icons::Glyph;

/// A toast that says something happened, which nothing answers.
#[derive(Event, Clone, Debug, PartialEq)]
pub struct Toast {
    pub kind: StatusKind,
    pub head: String,
    pub line: String,
}

/// A toast that stays until the chief takes it or closes it. One
/// raised under the `key` of one on show replaces it.
#[derive(Event, Clone, Debug)]
pub struct Offer {
    pub key: &'static str,
    pub glyph: Glyph,
    pub head: String,
    pub line: String,
    /// The button that takes it.
    pub take: Take,
    /// What closing it does.
    pub closed: fn(&mut World),
}

/// Offers are the same when they say the same under the same key.
impl PartialEq for Offer {
    fn eq(&self, other: &Self) -> bool {
        (self.key, self.glyph, &self.head, &self.line, self.take.word)
            == (
                other.key,
                other.glyph,
                &other.head,
                &other.line,
                other.take.word,
            )
    }
}

/// The button that takes an [`Offer`].
#[derive(Clone, Copy, Debug)]
pub struct Take {
    pub glyph: Glyph,
    pub word: &'static str,
    pub run: fn(&mut World),
}

/// Takes away the [`Offer`] under this key, as when what it offers is
/// gone.
#[derive(Event, Clone, Copy, Debug, PartialEq)]
pub struct Withdraw(pub &'static str);

/// Watches a request, so that its rejection is toasted, and its
/// response too under `head` when there is one.
#[derive(Event, Clone, Debug, PartialEq)]
pub struct WatchRequest {
    pub request: RequestId,
    pub head: Option<String>,
}

/// Says that the page at `address` did not open, with its address
/// copied where there is a clipboard.
pub fn unopened(world: &mut World, address: &str) {
    let copied = world.get_resource_mut::<Clipboard>().is_some_and(
        |mut clipboard| {
            clipboard.set_text(address.to_owned()).is_ok()
        },
    );
    let line = if copied {
        format!("Its address is copied: {address}")
    } else {
        format!("Open {address} in a browser.")
    };
    world.trigger(Toast {
        kind: StatusKind::Danger,
        head: "The page did not open".into(),
        line,
    });
}
