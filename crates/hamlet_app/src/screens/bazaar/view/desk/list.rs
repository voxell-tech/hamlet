//! The chief's listings, a row each with New listing over them, what
//! they bought under them, and what a seller needs.

use bevy::ecs::world::World;
use bevy::ui::{AlignItems, UiRect, px};
use bevy_fynix::tokens::Tone;
use bevy_fynix::views::{
    BehaviorExt, FrameProps, button, column, label, row, scroll,
};
use bevy_fynix::{ScopedExt, ViewExt, derived, keyed};
use hamlet_ui::AnyView;
use hamlet_ui::styles::{
    Fills, bare, good_action, link_row, note, note_rules,
};
use hamlet_ui::widgets::effects::Variant;
use hamlet_ui::widgets::icons::Glyph;
use hamlet_ui::widgets::platform::{DisplayText, Wraps};

use super::look::{initial, plain_pill, state_pill};
use super::{close, open_listing, open_new};
use crate::bazaar::market::Market;
use crate::bazaar::market::lot::{
    Lot, Owned, Sold, price_words, semver,
};
use crate::bazaar::market::versions::{
    newest_first, shown, standing,
};
use crate::bazaar::view::parts::{
    Line, crumb, mark as accent, page_head, section, sections,
};
use crate::bazaar::view::wares::open_lot;
use crate::bazaar::view::{account, trade};
use crate::roll::moved;

/// The chief's listings and what they bought, under the way back to
/// the stall `back`.
pub(super) fn page(back: &'static str) -> AnyView {
    let now = derived(|world: &World| {
        let market = world.resource::<Market>();
        let bought = market
            .library
            .iter()
            .map(|owned| {
                (owned.clone(), kept_words(market, &owned.listing))
            })
            .collect::<Vec<_>>();
        (market.mine.clone(), bought, market.signed_in())
    })
    .when(moved::<Market>());
    let body = keyed(now, |(mine, bought, signed)| {
        let mut parts = vec![page_head(
            "Yours",
            note("What you sell and have bought.").boxed(),
            String::new(),
            None,
        )];
        if *signed {
            parts.push(match mine.is_empty() {
                true => empty(),
                false => column(
                    mine.iter().map(row_of).collect::<Vec<_>>(),
                )
                .gap(4.0)
                .boxed(),
            });
            if !bought.is_empty() {
                let owned = bought
                    .iter()
                    .map(|(owned, kept)| bought_row(owned, kept))
                    .collect::<Vec<_>>();
                parts.push(section(
                    "Bought by you",
                    column(owned).gap(2.0).boxed(),
                ));
            }
            parts.push(section("Seller", account::seller()));
        }
        parts.push(trade::account("to sell what you made."));
        sections(parts)
    })
    .within(bare());
    let head = row((
        column((crumb(back, close, "Yours".into()),)).fills_width(),
        good_action(Glyph::Plus, "New listing", |world| {
            open_new(world, None);
        }),
    ))
    .gap(12.0)
    .align(AlignItems::Center);
    column((head, scroll((body,)).fills_height()))
        .gap(14.0)
        .fills_height()
        .boxed()
}

/// What the page says with nothing for sale.
fn empty() -> AnyView {
    column((
        label("Nothing for sale yet")
            .size(15.0)
            .bold(true)
            .tone(Tone::Faint)
            .tagged(DisplayText),
        note("List an agent or a hamlet from your realm."),
        good_action(Glyph::Plus, "New listing", |world| {
            open_new(world, None);
        }),
    ))
    .gap(10.0)
    .align(AlignItems::Center)
    .padding(UiRect::vertical(px(48.0)))
    .boxed()
}

/// One listing of the chief's, which opens its page.
fn row_of(sold: &Sold) -> AnyView {
    let details = shown(sold);
    let newest = newest_first(&sold.versions)
        .first()
        .map_or(String::new(), |one| format!("v{}", one.version));
    let id = sold.listing.id.clone();
    let summary = match details.summary.is_empty() {
        true => "No summary yet".to_string(),
        false => details.summary.clone(),
    };
    let facts = row((
        plain_pill(sold.listing.kind.name().to_lowercase()),
        label(price_words(details.price_cents))
            .size(12.0)
            .bold(true)
            .tone(Tone::Faint)
            .wrap(false),
        label(newest).size(12.0).tone(Tone::Dim).wrap(false),
        state_pill(standing(sold)),
    ))
    .gap(10.0)
    .align(AlignItems::Center)
    .tagged(Wraps);
    button(
        row((
            initial(&details.title, 40.0),
            column((
                label(details.title.clone()).size(13.0).bold(true),
                label(summary).bold(false).rules(note_rules),
                facts,
            ))
            .gap(4.0)
            .fills_width(),
        ))
        .gap(12.0)
        .grow(1.0)
        .align(AlignItems::Center),
    )
    .padding(UiRect::axes(px(12.0), px(10.0)))
    .rules(link_row)
    .tagged(Variant::Default)
    .on_activate(move |world| open_listing(world, &id))
    .boxed()
}

/// How the bought `lot` stands in the realm, in a few words, if it
/// is installed.
fn kept_words(market: &Market, lot: &Lot) -> Option<String> {
    let kept = market.bought.get(&lot.id)?;
    let latest = lot.version();
    Some(match semver(latest) > semver(&kept.version) {
        true => format!("Version {latest} is out"),
        false => format!("Installed, version {}", kept.version),
    })
}

/// One listing the chief bought, which opens its page, where it is
/// installed; `kept` says how it stands in the realm.
fn bought_row(owned: &Owned, kept: &Option<String>) -> AnyView {
    let lot = &owned.listing;
    let opened = lot.clone();
    Line {
        name: lot.title.clone(),
        price: String::new(),
        purpose: lot.summary.clone(),
        meta: format!(
            "{}, by {}, owned since {}",
            lot.kind.name(),
            lot.seller.shown(),
            owned.since.get(..10).unwrap_or(&owned.since)
        ),
        mark: kept.as_deref().map(accent),
    }
    .view(move |world| open_lot(world, &opened))
}
