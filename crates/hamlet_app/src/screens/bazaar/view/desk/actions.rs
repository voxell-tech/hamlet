//! A version's facts, and what can be done with it as it stands: a
//! draft published unverified, paid to be verified or thrown away; an
//! unverified one paid to be verified; a rejected one published or
//! handed to a person; and where the listing stands on the shelves.

use bevy::ecs::world::World;
use bevy::ui::{AlignItems, UiRect, px};
use bevy_fynix::tokens::Tone;
use bevy_fynix::views::{
    BehaviorExt, FrameProps, column, label, row,
};
use bevy_fynix::{ViewExt, derived, keyed};
use hamlet_ui::AnyView;
use hamlet_ui::styles::{
    Fills, action, bad_action, bare, buttons, note,
};
use hamlet_ui::widgets::effects::Variant;
use hamlet_ui::widgets::icons::Glyph;
use hamlet_ui::widgets::platform::Wraps;

use super::form::save_form;
use super::look::{boxed, line, lines, plain_box, state_pill, value};
use crate::bazaar::market::drafts::{
    Drafts, Step, Then, Which, discard, go_on,
};
use crate::bazaar::market::lot::{
    Lot, Release, Sold, Stage, Status, price_words,
};
use crate::bazaar::market::versions::size_words;
use crate::bazaar::market::{Market, ask_human, shelve};
use crate::bazaar::view::parts::{outcome, problem, worded};
use crate::roll::{either, moved};

/// The box of `version`'s facts: when it was uploaded, its size and
/// how many files it has.
pub(super) fn facts(version: &Release) -> AnyView {
    boxed(
        format!("V{}", version.version),
        state_pill(version.stage),
        lines(vec![
            line("uploaded", value(version.uploaded())),
            line("size", value(size_words(version.size))),
            line("files", value(version.files.to_string())),
        ]),
    )
}

/// What can be done with `version` of `sold`, and how the last thing
/// done went.
pub(super) fn actions(sold: &Sold, version: &Release) -> AnyView {
    let (kind, versions) = (sold.listing.kind, sold.versions.clone());
    let at = version.version.clone();
    let now = derived(move |world: &World| {
        let fee = world
            .resource::<Market>()
            .rules
            .as_ref()
            .map(|rules| rules.to_verify(kind, &versions));
        let drafts = world.resource::<Drafts>();
        let paying = drafts
            .paying
            .as_ref()
            .is_some_and(|paying| paying.which.version == at);
        (
            fee,
            drafts.job.as_ref().map(|job| job.step),
            drafts.said.clone(),
            paying,
        )
    })
    .when(either(moved::<Drafts>(), moved::<Market>()));
    let which = Which {
        id: sold.listing.id.clone(),
        version: version.version.clone(),
    };
    let shown = version.clone();
    let body = keyed(now, move |(fee, job, said, paying)| {
        let mut parts = by_state(&shown, &which, *fee);
        if let Some(step) = job {
            parts.push(note(going(*step)).boxed());
        }
        if *paying {
            parts.push(
                note("Waiting for Stripe to say it is paid...")
                    .boxed(),
            );
        }
        if let Some((said, wrong)) = said {
            parts.push(outcome(said.clone(), *wrong));
        }
        column(parts).gap(8.0).boxed()
    })
    .within(bare());
    plain_box(column((body,)).padding(UiRect::all(px(12.0))).boxed())
}

/// The words for `step` while it goes.
fn going(step: Step) -> &'static str {
    match step {
        Step::Saving => "Saving the draft...",
        Step::Covering => "Sending its cover...",
        Step::Publishing => "Publishing it...",
        Step::Verifying => "Opening Stripe...",
        Step::Discarding => "Discarding the draft...",
    }
}

/// The lamp-lit button to pay for `which` to be verified, for `fee`;
/// of a draft, saved first.
fn pay(
    which: &Which,
    fee: Option<u32>,
    price_cents: u32,
    draft: bool,
) -> AnyView {
    let words = match fee {
        Some(cents) => {
            format!("Pay to verify \u{b7} {}", price_words(cents))
        }
        None => "Pay to verify".to_string(),
    };
    let which = which.clone();
    worded(Glyph::Shield, words, Variant::Primary, move |world| {
        match draft {
            true => {
                save_form(world, Then::Verify);
            }
            false => {
                go_on(
                    world,
                    which.clone(),
                    Then::Verify,
                    price_cents,
                );
            }
        }
    })
}

/// Ask a human about `which`, or that one was asked.
fn ask(which: &Which, asked: bool) -> AnyView {
    let which = which.clone();
    match asked {
        true => note("A person will look at it.").boxed(),
        false => action(Glyph::Talk, "Ask a human", move |world| {
            ask_human(world, &which.id, &which.version);
        }),
    }
}

fn by_state(
    version: &Release,
    which: &Which,
    fee: Option<u32>,
) -> Vec<AnyView> {
    let line_of = |words: &'static str| {
        label(words).size(13.0).tone(Tone::Dim).boxed()
    };
    let price = version.shown.price_cents;
    let (reasons, asked) = (&version.reasons, version.human_asked);
    // Reasons on a live version are those of a verification that
    // failed; a person can look.
    let failed = |parts: &mut Vec<AnyView>| {
        if !reasons.is_empty() {
            parts.extend(
                reasons.iter().map(|why| problem(why.clone())),
            );
            parts.push(buttons(vec![ask(which, asked)]).boxed());
        }
    };
    match version.stage {
        Stage::Draft => {
            let thrown = which.clone();
            vec![
                buttons(vec![
                    action(
                        Glyph::Globe,
                        "Publish unverified",
                        |world| {
                            save_form(world, Then::Publish);
                        },
                    ),
                    pay(which, fee, price, true),
                    bad_action(
                        Glyph::Delete,
                        "Discard draft",
                        move |world| {
                            discard(world, thrown.clone());
                        },
                    ),
                ])
                .boxed(),
                note(
                    "Verifying is optional \u{b7} it locks this \
                     version \u{b7} no refunds.",
                )
                .boxed(),
            ]
        }
        Stage::Unverified => {
            let mut parts = vec![
                row((
                    column((line_of("Live, without a badge."),))
                        .fills_width(),
                    pay(which, fee, price, false),
                ))
                .gap(12.0)
                .align(AlignItems::Center)
                .tagged(Wraps)
                .boxed(),
            ];
            failed(&mut parts);
            parts
        }
        Stage::Checking => {
            let live = version
                .live
                .then(|| line_of("Live, without a badge."));
            let words = match live.is_some() {
                true => {
                    "Our agents are checking it. It gets a badge if \
                     all of them agree."
                }
                false => {
                    "Our agents are checking it. It goes live with a \
                     badge if all of them agree."
                }
            };
            vec![
                row(live
                    .into_iter()
                    .chain([state_pill(Stage::Checking)])
                    .collect::<Vec<_>>())
                .gap(10.0)
                .align(AlignItems::Center)
                .tagged(Wraps)
                .boxed(),
                note(words).boxed(),
            ]
        }
        Stage::Verified => vec![
            row((
                state_pill(Stage::Verified),
                line_of("Live with a badge."),
            ))
            .gap(10.0)
            .align(AlignItems::Center)
            .boxed(),
        ],
        Stage::Rejected => {
            let mut parts = reasons
                .iter()
                .map(|why| problem(why.clone()))
                .collect::<Vec<_>>();
            let published = which.clone();
            let mut pressed = vec![action(
                Glyph::Globe,
                "Publish unverified",
                move |world| {
                    go_on(
                        world,
                        published.clone(),
                        Then::Publish,
                        price,
                    );
                },
            )];
            pressed.push(ask(which, asked));
            parts.push(buttons(pressed).boxed());
            parts.push(
                note(
                    "Fix it in a new version, publish it without a \
                     badge, or ask a person to look again.",
                )
                .boxed(),
            );
            parts
        }
    }
}

/// Where the listing `sold` stands on the shelves, and the way to
/// take it off or put it back.
pub(super) fn shelf(sold: &Sold) -> AnyView {
    let lot = &sold.listing;
    let mut parts = vec![note(status_words(lot)).boxed()];
    // What went wrong with it, as the bazaar says.
    parts.extend(
        lot.status_reason
            .as_ref()
            .filter(|why| !why.is_empty())
            .map(|why| problem(format!("The bazaar says: {why}"))),
    );
    let id = lot.id.clone();
    match lot.status {
        Status::Listed => parts.push(
            buttons(vec![action(
                Glyph::Cross,
                "Take it off the shelves",
                move |world| shelve(world, &id, false),
            )])
            .boxed(),
        ),
        Status::Unlisted => parts.push(
            buttons(vec![action(
                Glyph::Plus,
                "Put it back on the shelves",
                move |world| shelve(world, &id, true),
            )])
            .boxed(),
        ),
        Status::Draft | Status::Removed => {}
    }
    let said = derived(|world: &World| {
        world.resource::<Market>().said.clone()
    })
    .when(moved::<Market>());
    parts.push(
        keyed(said, |said| match said {
            Some((words, wrong)) => outcome(words.clone(), *wrong),
            None => bare().boxed(),
        })
        .within(bare())
        .boxed(),
    );
    plain_box(
        column(parts)
            .gap(6.0)
            .padding(UiRect::all(px(12.0)))
            .boxed(),
    )
}

/// Where `lot` the chief sells stands, in a few words.
pub(super) fn status_words(lot: &Lot) -> String {
    let version = match lot.version() {
        "" => "no live version yet".to_string(),
        version => format!("version {version} is live"),
    };
    format!(
        "{}, {version}, {} own it.",
        lot.status.words(),
        lot.owners
    )
}
