//! Trading at the stalls that sell what chiefs made: the sheets of
//! the account at the bazaar, the bazaar's shelves or,
//! where it cannot be reached, the samples, and the way a listing is
//! bought, installed or brought up to date on its page.

use bevy::ecs::world::World;
use bevy::ui::{AlignItems, percent};
use bevy_fynix::views::{
    FrameProps, column, dropdown, row, scroll, text_field,
};
use bevy_fynix::{
    Binding, ScopedExt, ViewExt, derived, keyed, resource,
};
use hamlet_ui::AnyView;
use hamlet_ui::styles::{
    Fills, ICON, action, bare, buttons, filling, note, text_input,
};
use hamlet_ui::widgets::effects::Variant;
use hamlet_ui::widgets::icons::Glyph;

use super::parts::{
    self, crumb, mark as accent, nothing, outcome, problem, wide,
    worded,
};
use super::shelf::{self, Shown};
use super::wares::price;
use super::{account as pages, desk};
use crate::bazaar::listings::{SELLERS_SHARE, Sells, Wares};
use crate::bazaar::market::check::REASON;
use crate::bazaar::market::deal::{Dealing, Places, targets};
use crate::bazaar::market::lot::{Kind, price_words, semver};
use crate::bazaar::market::{
    self, Account, Deal, Entry, Market, Reach, Reporting, Sheet,
    ask_shelves, buy, cancel, enter, install, sign_out, update,
};
use crate::roll::{either, hamlets_moved, moved};

/// The stall of `K`: the desk's page, or the bazaar's shelf when it
/// was reached, or else the samples `S`; or a sheet of the account
/// while one is open.
pub(super) fn stall<K: Sells, S: Shown>() -> AnyView
where
    Wares<K>: Shown,
{
    let shelf = || {
        let reached = derived(|world: &World| {
            world.resource::<Market>().reach == Reach::Reached
        })
        .when(moved::<Market>());
        keyed(reached, |reached| match reached {
            true => shelf::stall::<Wares<K>>(),
            false => shelf::stall::<S>(),
        })
        .within(filling())
        .boxed()
    };
    signing(K::BACK, move || desk::or(K::BACK, shelf))
}

/// The sheet of the account open, if one is, else what `rest` makes.
/// `back` names the stall on the way back to it, which shuts the
/// sheet.
pub(super) fn signing(
    back: &'static str,
    rest: impl Fn() -> AnyView + Send + Sync + 'static,
) -> AnyView {
    let sheet = resource::<Entry, _>(|entry| entry.sheet);
    keyed(sheet, move |sheet| match sheet {
        Some(sheet) => signing_in(back, *sheet),
        None => rest(),
    })
    .within(filling())
    .boxed()
}

/// A sheet of the chief's account, under the way back to the stall
/// `back`.
fn signing_in(back: &'static str, sheet: Sheet) -> AnyView {
    column((
        crumb(back, cancel, sheet.title().into()),
        scroll((pages::sheet(sheet),)).fills_height(),
    ))
    .gap(14.0)
    .fills_height()
    .boxed()
}

/// Under the head of the samples: that they are made up.
pub(super) fn samples_notice() -> AnyView {
    note(
        "Samples, made up to show the stall: nothing here is had or \
         paid.",
    )
    .boxed()
}

/// At the foot of the samples, as Look again is at the foot of a
/// shelf: how asking the bazaar goes, or why it could not be reached,
/// in red, over Ask again with what it does beside it.
pub(super) fn samples_foot() -> AnyView {
    let now = derived(|world: &World| {
        let market = world.resource::<Market>();
        (market.reach.clone(), market.server.clone())
    })
    .when(moved::<Market>());
    keyed(now, |(reach, server)| match reach {
        Reach::Unreached(why) => column((
            problem(why.clone()),
            row((
                action(Glyph::Restore, "Ask again", ask_shelves),
                column((note(format!(
                    "Asks the bazaar at {server} again, which \
                     HAMLET_BAZAAR_URL can change."
                )),))
                .fills_width(),
            ))
            .gap(12.0)
            .align(AlignItems::Center),
        ))
        .gap(8.0)
        .boxed(),
        _ => note(format!(
            "The bazaar at {server} is asked for what it sells."
        ))
        .boxed(),
    })
    .within(bare())
    .boxed()
}

/// Under the head of the bazaar's shelf of `kind`, while the chief is
/// signed in, as the Hub has the way to found a hamlet under its
/// head: the way to sell one, and to see what is theirs.
pub(super) fn selling(kind: Kind) -> AnyView {
    let signed = derived(|world: &World| {
        world.resource::<Market>().signed_in()
    })
    .when(moved::<Market>());
    keyed(signed, move |signed| {
        if !*signed {
            return nothing();
        }
        let sell = match kind {
            Kind::Agent => "Sell an agent",
            Kind::Hamlet => "Sell a hamlet",
            Kind::Tools => "Sell tools",
        };
        buttons(vec![
            action(Glyph::Plus, sell, move |world| {
                desk::open_new(world, Some(kind));
            }),
            action(Glyph::Book, "Yours", desk::open_list),
        ])
        .boxed()
    })
    .within(bare())
    .boxed()
}

/// At the foot of a shelf, as the Hub has its hearth at the foot of
/// its hamlets: Sign in with what it is `for` beside it, or Sign out
/// beside who is signed in; and what came of the last thing asked of
/// the bazaar over it.
pub(super) fn account(what_for: &'static str) -> AnyView {
    let now = derived(|world: &World| {
        let market = world.resource::<Market>();
        (market.account.clone(), market.said.clone())
    })
    .when(moved::<Market>());
    keyed(now, move |(account, said)| {
        let (button, beside) = match account {
            Account::In(user) => (
                buttons(vec![
                    action(
                        Glyph::Profile,
                        "Account",
                        market::open_account,
                    ),
                    action(Glyph::Power, "Sign out", sign_out),
                ])
                .boxed(),
                note(format!(
                    "Signed in to the bazaar as {}.",
                    user.username
                        .clone()
                        .filter(|name| !name.trim().is_empty())
                        .unwrap_or_else(|| user.email.clone())
                ))
                .boxed(),
            ),
            Account::Out => (
                action(Glyph::Signpost, "Sign in", enter),
                note(format!("With an email, {what_for}")).boxed(),
            ),
        };
        let mut parts = Vec::new();
        parts.extend(
            said.clone().map(|(words, wrong)| outcome(words, wrong)),
        );
        parts.push(
            row((button, column((beside,)).fills_width()))
                .gap(12.0)
                .align(AlignItems::Center)
                .boxed(),
        );
        column(parts).gap(8.0).boxed()
    })
    .within(bare())
    .boxed()
}

/// Where a listing stands with the chief.
#[derive(Clone, PartialEq, Debug)]
enum Stand {
    /// They sell it.
    Mine,
    /// Settled into the realm at `version`; `newer` is out.
    Kept {
        version: String,
        newer: Option<String>,
    },
    /// Bought and not settled into the realm.
    Owned,
    ForSale,
}

/// All the box of a listing is drawn from.
#[derive(Clone, PartialEq, Debug)]
struct Now {
    stand: Stand,
    signed_in: bool,
    /// The deal of this listing, if one is going or just went.
    deal: Option<Deal>,
    /// Its newest version, if it has one.
    latest: Option<String>,
    /// The places it can go, by name.
    places: Vec<String>,
}

impl Now {
    fn of(world: &World, kind: Kind, id: &str) -> Now {
        let market = world.resource::<Market>();
        let latest = market
            .lot(id)
            .map(|lot| lot.version().to_string())
            .filter(|latest| !latest.is_empty());
        let stand = match market.bought.get(id) {
            Some(bought) => Stand::Kept {
                version: bought.version.clone(),
                newer: latest.clone().filter(|latest| {
                    semver(latest) > semver(&bought.version)
                }),
            },
            None if market.is_sold(id) => Stand::Mine,
            None if market.is_owned(id) => Stand::Owned,
            None => Stand::ForSale,
        };
        let deal = world
            .resource::<Dealing>()
            .deal
            .as_ref()
            .filter(|(order, _)| order.id == id)
            .map(|(_, deal)| deal.clone());
        Now {
            stand,
            signed_in: market.signed_in(),
            deal,
            latest,
            places: targets(world, kind)
                .into_iter()
                .map(|(name, _)| name)
                .collect(),
        }
    }
}

/// Where the listing `id` stands with the chief, as its accent line.
pub(super) fn mark(id: String) -> AnyView {
    let mark = derived(move |world: &World| {
        let market = world.resource::<Market>();
        if market.bought.contains_key(&id) {
            Some("Installed")
        } else if market.is_owned(&id) {
            Some("You own this")
        } else if market.is_sold(&id) {
            Some("You sell this")
        } else {
            None
        }
    })
    .when(moved::<Market>());
    keyed(mark, |mark| match mark {
        Some(mark) => accent(mark),
        None => nothing(),
    })
    .within(bare())
    .boxed()
}

/// The way the listing `id` of `kind` is had, as the bazaar's other
/// pages have theirs: its price while it is for sale, where it goes,
/// the button that buys, installs or brings it up to its newest
/// version, and what that does.
pub(super) fn deal(
    kind: Kind,
    id: String,
    cents: u32,
    seller: String,
) -> AnyView {
    let read = id.clone();
    let now =
        derived(move |world: &World| Now::of(world, kind, &read))
            .when(either(
                either(moved::<Market>(), moved::<Dealing>()),
                hamlets_moved(),
            ));
    keyed(now, move |now| {
        let mut buttons = Vec::new();
        let mut notes = Vec::new();
        let place =
            get(kind, &id, cents, now, &mut buttons, &mut notes);
        told(
            now.deal.as_ref(),
            "It is set up as soon as Stripe says it is paid.",
            &mut buttons,
            &mut notes,
        );
        if cents > 0 && now.stand == Stand::ForSale {
            notes.push(
                note(format!(
                    "{seller} receives {SELLERS_SHARE}% of each \
                     sale."
                ))
                .boxed(),
            );
        }
        let price = match now.stand {
            Stand::ForSale => Some(price(cents)),
            _ => None,
        };
        let mut all = Vec::new();
        all.extend(place);
        all.push(parts::deal(None, buttons, notes));
        parts::deal(price, Vec::new(), all)
    })
    .within(bare())
    .boxed()
}

/// What came of `deal`, or the way to finish paying for it, into
/// `buttons` and `notes`, `paid` saying what follows the payment.
pub(super) fn told(
    deal: Option<&Deal>,
    paid: &str,
    buttons: &mut Vec<AnyView>,
    notes: &mut Vec<AnyView>,
) {
    match deal {
        Some(Deal::Done(words)) => {
            notes.push(outcome(words.clone(), false));
        }
        Some(Deal::Failed(why)) => notes.push(problem(why.clone())),
        Some(Deal::Paying { url, .. }) => {
            let url = url.clone();
            buttons.push(action(
                Glyph::Coins,
                "Open the payment page",
                move |world| market::browse(world, &url),
            ));
            notes.push(
                note(format!(
                    "Waiting for Stripe: finish paying on the page \
                     that opened in your browser. {paid}"
                ))
                .boxed(),
            );
        }
        _ => {}
    }
}

/// How `deal` goes while it does, as one dim line; paying says it
/// with the way to finish it, in [`told`].
pub(super) fn going(deal: Option<&Deal>) -> Option<AnyView> {
    let going = match deal {
        Some(Deal::Buying) => "Asking the bazaar...",
        Some(Deal::Fetching) => "Downloading it...",
        Some(Deal::Settling) => "Setting it up...",
        _ => return None,
    };
    Some(note(going).boxed())
}

/// The choice of where an agent goes, as the Hub has the choice of an
/// agent's model: its name over it.
fn place_choice(kind: Kind, places: &[String]) -> AnyView {
    let count = places.len();
    column((
        note("Goes"),
        wide(
            dropdown(
                places.to_vec(),
                Binding::new(
                    resource::<Places, _>(move |places| {
                        places.at(kind, count)
                    }),
                    |world: &mut World, at: usize| {
                        world.resource_mut::<Places>().hamlet = at;
                    },
                ),
                Glyph::Chevron.image(ICON),
            )
            .width(percent(100.0))
            .max_width(percent(100.0)),
        ),
    ))
    .gap(6.0)
    .boxed()
}

/// What updating a listing of `kind` keeps and replaces.
fn update_words(kind: Kind) -> &'static str {
    match kind {
        Kind::Agent => {
            "Updating replaces its character and skills; its notes \
             stay its own."
        }
        Kind::Hamlet => {
            "Updating replaces its agents' characters and skills and \
             moves in any new ones; their notes stay their own."
        }
        Kind::Tools => "Updating replaces its tools.",
    }
}

/// The way the listing `id` is had as it stands, or how its deal
/// goes, into `buttons` and `notes`; and the choice of where it goes,
/// if there is one to make.
fn get(
    kind: Kind,
    id: &str,
    cents: u32,
    now: &Now,
    buttons: &mut Vec<AnyView>,
    notes: &mut Vec<AnyView>,
) -> Option<AnyView> {
    if now.deal.as_ref().is_some_and(Deal::is_going) {
        notes.extend(going(now.deal.as_ref()));
        return None;
    }
    let id = id.to_string();
    let choice = (now.places.len() > 1)
        .then(|| place_choice(kind, &now.places));
    match &now.stand {
        Stand::Mine => {
            buttons.push(action(
                Glyph::Rename,
                "Change this listing",
                move |world| desk::open_listing(world, &id),
            ));
            None
        }
        Stand::Kept { version, newer } => {
            notes.push(
                note(format!("Version {version} is installed."))
                    .boxed(),
            );
            if let Some(newer) = newer {
                buttons.push(worded(
                    Glyph::Restore,
                    format!("Update to {newer}"),
                    Variant::Default,
                    move |world| update(world, &id),
                ));
                notes.push(
                    note(format!(
                        "Version {newer} is out, and updating is up \
                         to you. {}",
                        update_words(kind)
                    ))
                    .boxed(),
                );
            }
            None
        }
        Stand::Owned if now.places.is_empty() => {
            notes.push(note(nowhere(kind)).boxed());
            None
        }
        Stand::Owned => {
            buttons.push(action(
                Glyph::Plus,
                "Install",
                move |world| install(world, &id),
            ));
            choice
        }
        Stand::ForSale => {
            match (&now.latest, now.places.is_empty()) {
                (None, _) => {
                    notes.push(
                        note(
                            "Not ready yet: its seller has not \
                             uploaded a version.",
                        )
                        .boxed(),
                    );
                    None
                }
                (Some(_), true) => {
                    notes.push(note(nowhere(kind)).boxed());
                    None
                }
                (Some(_), false) if !now.signed_in => {
                    buttons.push(action(
                        Glyph::Signpost,
                        "Sign in",
                        enter,
                    ));
                    notes.push(
                        note("Sign in to the bazaar to get it.")
                            .boxed(),
                    );
                    None
                }
                (Some(_), false) => {
                    let (which, words) = match cents {
                        0 => (
                            Glyph::Plus,
                            "Get it for free".to_string(),
                        ),
                        _ => (
                            Glyph::Coins,
                            format!("Buy for {}", price_words(cents)),
                        ),
                    };
                    buttons.push(worded(
                        which,
                        words,
                        Variant::Primary,
                        move |world| buy(world, &id),
                    ));
                    choice
                }
            }
        }
    }
}

fn nowhere(kind: Kind) -> &'static str {
    match kind {
        Kind::Agent => "There is no hamlet for it to move into yet.",
        Kind::Tools => "There is nowhere for the tools to go.",
        Kind::Hamlet => "There is nowhere for it to go.",
    }
}

/// The way to report the listing `id`, which someone else sells, to
/// the bazaar: Report, then its reason typed and sent.
pub(super) fn report(id: String) -> AnyView {
    let read = id.clone();
    let now = derived(move |world: &World| {
        let market = world.resource::<Market>();
        let reporting = world.resource::<Reporting>();
        let shown = market.signed_in() && !market.is_sold(&read);
        let open = reporting.open.as_deref() == Some(read.as_str());
        let said = reporting
            .said
            .clone()
            .filter(|(of, ..)| *of == read)
            .map(|(_, words, wrong)| (words, wrong));
        (shown, open, reporting.sending, said)
    })
    .when(either(moved::<Market>(), moved::<Reporting>()));
    let body = keyed(now, move |(shown, open, sending, said)| {
        if !shown {
            return nothing();
        }
        let id = id.clone();
        let mut lines = Vec::new();
        if *open {
            let reason = resource::<Reporting, _>(|reporting| {
                reporting.reason.clone()
            });
            lines.push(
                note(
                    "What is wrong with it? A person at the bazaar \
                     reads it.",
                )
                .boxed(),
            );
            lines.push(wide(
                text_field(Binding::new(
                    reason,
                    |world: &mut World, typed: String| {
                        world.resource_mut::<Reporting>().reason =
                            typed.chars().take(REASON).collect();
                    },
                ))
                .rules(text_input),
            ));
            lines.push(match sending {
                true => note("Sending it...").boxed(),
                false => buttons(vec![
                    action(
                        Glyph::Shield,
                        "Send the report",
                        market::report,
                    ),
                    action(Glyph::Cross, "Cancel", |world| {
                        market::write_report(world, None);
                    }),
                ])
                .boxed(),
            });
        } else {
            lines.push(
                row((
                    action(Glyph::Shield, "Report", move |world| {
                        market::write_report(world, Some(&id));
                    }),
                    column((note(
                        "If it is harmful, dishonest or not what it \
                         says, tell the bazaar.",
                    ),))
                    .fills_width(),
                ))
                .gap(12.0)
                .align(AlignItems::Center)
                .boxed(),
            );
        }
        lines.extend(
            said.clone().map(|(words, wrong)| outcome(words, wrong)),
        );
        column(lines).gap(8.0).boxed()
    })
    .within(bare());
    parts::section("Report", body.boxed())
}
