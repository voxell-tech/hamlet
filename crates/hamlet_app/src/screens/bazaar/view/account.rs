//! The sheets of the chief's account at the bazaar, each open in
//! place of a stall's page as Settings lays out a page: signing in
//! and up, the code sent to the email, a forgotten password, the
//! username and password, and the seller terms; and what a seller
//! needs, which the desk shows too.

use bevy::ecs::world::World;
use bevy_fynix::tokens::Tone;
use bevy_fynix::views::{FrameProps, column, label, text_field};
use bevy_fynix::{
    Binding, ScopedExt, ViewExt, derived, keyed, resource,
};
use hamlet_ui::styles::{
    action, bare, buttons, command, good_action, note, text_input,
};
use hamlet_ui::widgets::icons::Glyph;
use hamlet_ui::{AnyView, markdown};

use super::parts::{fact, outcome, problem, section, setting};
use crate::bazaar::market::lot::Me;
use crate::bazaar::market::{
    Account, Entry, Market, Sheet, Slot, agree, cancel,
    change_password, check_payouts, choose_username, enter, forgot,
    go, payout_words, read_terms, resend, reset, set_up_payouts,
    sign_in, sign_out, sign_up, verify,
};
use crate::roll::moved;
use crate::secret::secret_field;

/// The sheet `sheet`, as the stall shows it: what it asks, the
/// buttons that answer, and how asking goes.
pub(super) fn sheet(sheet: Sheet) -> AnyView {
    match sheet {
        Sheet::SignIn => sign_in_sheet(),
        Sheet::SignUp => sign_up_sheet(),
        Sheet::Code => code_sheet(),
        Sheet::Forgot => forgot_sheet(),
        Sheet::Reset => reset_sheet(),
        Sheet::Account => account_sheet(),
        Sheet::Rename => rename_sheet(),
        Sheet::Password => password_sheet(),
        Sheet::Terms => terms_sheet(),
    }
}

/// Words of a sheet that stand back, as Welcome says them.
fn said(words: impl Into<String>) -> AnyView {
    label(words.into()).size(13.0).tone(Tone::Dim).boxed()
}

/// A field of a sheet: its name, what is written in it, and what it
/// takes, dim, under it. A password is drawn as stars.
fn field(
    name: &'static str,
    slot: Slot,
    hint: Option<&'static str>,
) -> AnyView {
    let value = resource::<Entry, _>(move |entry| {
        entry.text(slot).to_string()
    });
    let write = move |world: &mut World, typed: String| {
        *world.resource_mut::<Entry>().slot(slot) = typed;
    };
    let control = match slot {
        Slot::Password | Slot::Again | Slot::Fresh => {
            secret_field(value, write).boxed()
        }
        _ => text_field(Binding::new(value, write))
            .rules(text_input)
            .boxed(),
    };
    setting(name, control, hint.map(str::to_string))
}

/// How asking goes, under the buttons: `going` while it does, what
/// the last try came to, and why it went wrong, if it did.
fn state(going: &'static str) -> AnyView {
    let now = resource::<Entry, _>(|entry| {
        (entry.asking, entry.said.clone(), entry.problem.clone())
    });
    keyed(now, move |(asking, said_now, problem_now)| {
        let mut parts = Vec::new();
        if *asking {
            parts.push(said(going));
        }
        parts.extend(said_now.clone().map(said));
        parts.extend(problem_now.clone().map(problem));
        column(parts).gap(6.0).boxed()
    })
    .within(bare())
    .boxed()
}

/// A way to another sheet, as a button.
fn to(words: &'static str, sheet: Sheet) -> AnyView {
    command(words, move |world| go(world, sheet)).boxed()
}

fn page(parts: Vec<AnyView>) -> AnyView {
    column(parts).gap(16.0).boxed()
}

fn sign_in_sheet() -> AnyView {
    page(vec![
        said(
            "Sign in with the email and the password of your \
             account at the bazaar.",
        ),
        field("Email", Slot::Email, None),
        field("Password", Slot::Password, None),
        buttons(vec![
            good_action(Glyph::Signpost, "Sign in", sign_in),
            command("Cancel", cancel).boxed(),
        ])
        .boxed(),
        state("Signing in..."),
        buttons(vec![
            to("Make an account", Sheet::SignUp),
            to("Forgot your password?", Sheet::Forgot),
        ])
        .boxed(),
    ])
}

fn sign_up_sheet() -> AnyView {
    page(vec![
        said(
            "Make an account to buy and sell at the bazaar. A code \
             is sent to the email, to check that it is yours.",
        ),
        field("Email", Slot::Email, None),
        field(
            "Username",
            Slot::Username,
            Some(
                "The name your listings show: 3 to 24 lowercase \
                 letters, digits, - or _.",
            ),
        ),
        field(
            "Password",
            Slot::Password,
            Some("At least 10 characters."),
        ),
        field("Password again", Slot::Again, None),
        buttons(vec![
            good_action(Glyph::Plus, "Make the account", sign_up),
            command("Cancel", cancel).boxed(),
        ])
        .boxed(),
        state("Making the account..."),
        buttons(vec![to("I have an account", Sheet::SignIn)]).boxed(),
    ])
}

fn code_sheet() -> AnyView {
    page(vec![
        said("Type the 6 digits of the code sent to the email."),
        field("Email", Slot::Email, None),
        field("Code", Slot::Code, Some("It runs out in 5 minutes.")),
        buttons(vec![
            good_action(Glyph::Check, "Verify", verify),
            command("Send a new code", resend).boxed(),
            command("Cancel", cancel).boxed(),
        ])
        .boxed(),
        state("Asking the bazaar..."),
    ])
}

fn forgot_sheet() -> AnyView {
    page(vec![
        said(
            "Type the email of your account. A code is sent to it, \
             to choose a new password with.",
        ),
        field("Email", Slot::Email, None),
        buttons(vec![
            good_action(Glyph::Send, "Send a code", forgot),
            command("Cancel", cancel).boxed(),
        ])
        .boxed(),
        state("Asking the bazaar..."),
        buttons(vec![to("Back to sign in", Sheet::SignIn)]).boxed(),
    ])
}

fn reset_sheet() -> AnyView {
    page(vec![
        said(
            "Type the code sent to the email, and the password to \
             sign in with from now on.",
        ),
        field("Email", Slot::Email, None),
        field("Code", Slot::Code, Some("It runs out in 5 minutes.")),
        field(
            "New password",
            Slot::Fresh,
            Some("At least 10 characters."),
        ),
        field("New password again", Slot::Again, None),
        buttons(vec![
            good_action(Glyph::Key, "Choose the password", reset),
            command("Send a new code", forgot).boxed(),
            command("Cancel", cancel).boxed(),
        ])
        .boxed(),
        state("Asking the bazaar..."),
        note(
            "Choosing it ends the sign-ins of the account elsewhere.",
        )
        .boxed(),
    ])
}

fn rename_sheet() -> AnyView {
    page(vec![
        said(
            "The username is the name your listings show to buyers.",
        ),
        field(
            "Username",
            Slot::Username,
            Some("3 to 24 lowercase letters, digits, - or _."),
        ),
        buttons(vec![
            good_action(Glyph::Check, "Save", choose_username),
            command("Cancel", cancel).boxed(),
        ])
        .boxed(),
        state("Saving it..."),
    ])
}

fn password_sheet() -> AnyView {
    page(vec![
        field("Password now", Slot::Password, None),
        field(
            "New password",
            Slot::Fresh,
            Some("At least 10 characters."),
        ),
        field("New password again", Slot::Again, None),
        buttons(vec![
            good_action(
                Glyph::Key,
                "Change the password",
                change_password,
            ),
            command("Cancel", cancel).boxed(),
        ])
        .boxed(),
        state("Changing it..."),
    ])
}

/// Who is signed in, the ways to change their account, and what a
/// seller needs.
fn account_sheet() -> AnyView {
    let now = derived(|world: &World| {
        world.resource::<Market>().user().map(|user| {
            (
                user.email.clone(),
                user.username.clone().unwrap_or_default(),
            )
        })
    })
    .when(moved::<Market>());
    let who = keyed(now, |now| {
        let Some((email, username)) = now else {
            return column((
                said("Sign in to see your account."),
                buttons(vec![action(
                    Glyph::Signpost,
                    "Sign in",
                    enter,
                )]),
            ))
            .gap(12.0)
            .boxed();
        };
        let name = match username.is_empty() {
            true => "none yet".to_string(),
            false => username.clone(),
        };
        page(vec![
            section(
                "Account",
                column((
                    fact("Email", email.clone()),
                    fact("Username", name),
                ))
                .gap(6.0)
                .boxed(),
            ),
            buttons(vec![
                action(Glyph::Rename, "Change username", |world| {
                    go(world, Sheet::Rename);
                }),
                action(Glyph::Key, "Change password", |world| {
                    go(world, Sheet::Password);
                }),
                action(Glyph::Power, "Sign out", sign_out),
            ])
            .boxed(),
            section("Seller", seller()),
        ])
    })
    .within(bare());
    who.boxed()
}

/// The seller terms, to read and to agree to.
fn terms_sheet() -> AnyView {
    let now = derived(|world: &World| {
        let market = world.resource::<Market>();
        let agreed = market.terms.as_ref().is_some_and(|terms| {
            market
                .me
                .as_ref()
                .is_some_and(|me| me.agreed_to(&terms.version))
        });
        (market.terms.clone(), agreed, market.paying)
    })
    .when(moved::<Market>());
    let terms = keyed(now, |(terms, agreed, paying)| {
        let Some(terms) = terms else {
            return said("Reading the seller terms...");
        };
        let mut parts = vec![
            markdown::fixed(&terms.text, Tone::Body).boxed(),
            said(format!("Version {}.", terms.version)),
        ];
        if *agreed {
            parts.push(note("You agreed to these terms.").boxed());
            parts.push(
                buttons(vec![command("Close", cancel).boxed()])
                    .boxed(),
            );
        } else {
            if *paying {
                parts.push(
                    note(
                        "Once you agree, Stripe opens, to set up \
                         how you are paid.",
                    )
                    .boxed(),
                );
            }
            parts.push(
                buttons(vec![
                    good_action(Glyph::Check, "I agree", agree),
                    command("Cancel", cancel).boxed(),
                ])
                .boxed(),
            );
        }
        column(parts).gap(16.0).boxed()
    })
    .within(bare());
    page(vec![terms.boxed(), state("Asking the bazaar...")])
}

/// What a seller needs, the seller terms agreed to and payouts set
/// up, each with the way to do it, and what came of the last thing
/// asked of the bazaar; or the way to sign in.
pub(super) fn seller() -> AnyView {
    let now = derived(|world: &World| {
        let market = world.resource::<Market>();
        (
            matches!(market.account, Account::In(_)),
            market.me.clone(),
            market.said.clone(),
        )
    })
    .when(moved::<Market>());
    keyed(now, |(signed, me, said_now)| {
        if !*signed {
            return column((
                note("Sign in to sell at the bazaar."),
                buttons(vec![action(
                    Glyph::Signpost,
                    "Sign in",
                    enter,
                )]),
            ))
            .gap(8.0)
            .boxed();
        }
        let Some(me) = me else {
            return note("Asking the bazaar...").boxed();
        };
        let mut parts = vec![terms_row(me), payouts_row(me)];
        parts.extend(
            said_now
                .clone()
                .map(|(words, wrong)| outcome(words, wrong)),
        );
        column(parts).gap(12.0).boxed()
    })
    .within(bare())
    .boxed()
}

/// Whether the seller terms are agreed to, and the way to read
/// them.
fn terms_row(me: &Me) -> AnyView {
    match me.has_terms {
        true => column((
            note("You agreed to the seller terms."),
            buttons(vec![action(
                Glyph::Book,
                "Read the seller terms",
                read_terms,
            )]),
        ))
        .gap(6.0)
        .boxed(),
        false => column((
            note(
                "Agree to the seller terms before you put anything \
                 up for sale.",
            ),
            buttons(vec![good_action(
                Glyph::Book,
                "Read the seller terms",
                read_terms,
            )]),
        ))
        .gap(6.0)
        .boxed(),
    }
}

/// Where payouts stand, and the way to set them up and to ask again.
fn payouts_row(me: &Me) -> AnyView {
    let mut pressed = Vec::new();
    if !me.payouts.can_charge() {
        pressed.push(good_action(
            Glyph::Coins,
            "Set up payouts",
            set_up_payouts,
        ));
    }
    pressed.push(action(
        Glyph::Restore,
        "Check payouts again",
        check_payouts,
    ));
    column((
        note(format!(
            "{} A listing with no price needs no payouts.",
            payout_words(me.payouts)
        )),
        buttons(pressed),
    ))
    .gap(6.0)
    .boxed()
}
