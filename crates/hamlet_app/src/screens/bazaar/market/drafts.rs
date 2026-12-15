//! What the chief does with a version of their listing: a draft's
//! details and cover saved, then published unverified or paid to be
//! verified and asked after until it is checked, or the draft thrown
//! away; and the files of a version and the tags in use asked for.

use std::collections::BTreeMap;

use bevy::app::{App, Update};
use bevy::ecs::resource::Resource;
use bevy::ecs::schedule::IntoScheduleConfigs;
use bevy::ecs::system::Res;
use bevy::ecs::world::World;

use crate::bazaar::market::account::{Asking, browse};
use crate::bazaar::market::client::{self, Refusal};
use crate::bazaar::market::deal::{PAYMENT_PATIENCE, PAYMENT_POLL};
use crate::bazaar::market::lot::{Paying, Shown, price_words};
use crate::bazaar::market::versions::{Fee, File, TagCount};
use crate::bazaar::market::{
    self, Market, account, ask_shelves, call, read_terms,
};
use crate::bazaar::shelf::now;

pub(super) fn plugin(app: &mut App) {
    app.init_resource::<Drafts>().add_systems(
        Update,
        watch.run_if(|drafts: Res<Drafts>| drafts.paying.is_some()),
    );
}

/// The chief's work on the versions of their listings.
#[derive(Resource, Clone, Debug, PartialEq, Default)]
pub(crate) struct Drafts {
    /// The files of versions, by listing and version.
    pub files: BTreeMap<(String, String), Files>,
    /// The tags in use that hold the words last asked about, and
    /// those words.
    pub tags: (String, Vec<TagCount>),
    /// What is being done, if anything.
    pub job: Option<Job>,
    /// What came of the last thing done, and whether it went wrong.
    pub said: Option<(String, bool)>,
    /// A version paid for on Stripe's page, asked after until it
    /// leaves its draft.
    pub paying: Option<Verification>,
}

/// The files of a version as they came.
#[derive(Clone, Debug, PartialEq)]
pub(crate) enum Files {
    Fetching,
    Got(Vec<File>),
    Failed(String),
}

/// A version of a listing.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Which {
    pub id: String,
    pub version: String,
}

/// What is done after a draft's details are saved.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Then {
    Stay,
    Publish,
    Verify,
}

/// A draft's details saved, with its new cover, then what follows.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Job {
    pub which: Which,
    pub details: Option<Shown>,
    /// A picture for its cover and its media type.
    pub cover: Option<(Vec<u8>, String)>,
    pub then: Then,
    pub step: Step,
    /// What the version is priced at, in cents.
    price_cents: u32,
}

/// A step of a [`Job`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Step {
    Saving,
    Covering,
    Publishing,
    Verifying,
    Discarding,
}

/// A version's verification paid for on Stripe's page, and the
/// asking after its payment.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Verification {
    pub which: Which,
    pub payment: String,
    pub asking: Asking,
}

/// What the bazaar's server answered about a version.
#[derive(Debug)]
pub(crate) enum Answer {
    /// The tags in use that hold these words.
    Tags(String, Result<Vec<TagCount>, Refusal>),
    Files(String, String, Result<Vec<File>, Refusal>),
    /// A step of the job going on.
    Step(Step, Result<(), Refusal>),
    Verifying(Result<Fee, Refusal>),
    /// Where the payment of a verification stands.
    Payment(Result<Paying, Refusal>),
}

/// Asks for the tags in use that hold `words`, unless they were last.
pub(crate) fn ask_tags(world: &mut World, words: &str) {
    let words = words.trim().to_lowercase();
    if words.is_empty() || world.resource::<Drafts>().tags.0 == words
    {
        return;
    }
    world.resource_mut::<Drafts>().tags.0.clone_from(&words);
    let asked = words.clone();
    call(
        world,
        async move { client::tags(&asked).await },
        move |tags| market::Answer::Drafts(Answer::Tags(words, tags)),
    );
}

/// Asks for the files of `version` of the listing `id` against the
/// version `against`, unless they were asked for.
pub(crate) fn ask_files(
    world: &mut World,
    id: &str,
    version: &str,
    against: Option<&str>,
) {
    let key = (id.to_string(), version.to_string());
    if world.resource::<Drafts>().files.contains_key(&key) {
        return;
    }
    let Some(token) = world.resource::<Market>().token() else {
        return;
    };
    world
        .resource_mut::<Drafts>()
        .files
        .insert(key.clone(), Files::Fetching);
    let against = against.map(str::to_string);
    let (id, version) = key;
    let asked = (id.clone(), version.clone());
    call(
        world,
        async move {
            let (id, version) = asked;
            client::files(&token, &id, &version, against.as_deref())
                .await
        },
        move |files| {
            market::Answer::Drafts(Answer::Files(id, version, files))
        },
    );
}

/// Lets the files that could not be had be asked for again.
pub(crate) fn forget_failed_files(world: &mut World) {
    world
        .resource_mut::<Drafts>()
        .files
        .retain(|_, files| !matches!(files, Files::Failed(_)));
}

/// Saves the details of a draft, and its new cover, then does what
/// `then` says.
pub(crate) fn save(
    world: &mut World,
    which: Which,
    details: Shown,
    cover: Option<(Vec<u8>, String)>,
    then: Then,
) {
    let price_cents = details.price_cents;
    start(
        world,
        Job {
            which,
            details: Some(details),
            cover,
            then,
            step: Step::Saving,
            price_cents,
        },
    );
}

/// Publishes a rejected version unverified, or pays for an
/// unverified one, at `price_cents`, to be verified.
pub(crate) fn go_on(
    world: &mut World,
    which: Which,
    then: Then,
    price_cents: u32,
) {
    let step = match then {
        Then::Verify => Step::Verifying,
        _ => Step::Publishing,
    };
    start(
        world,
        Job {
            which,
            details: None,
            cover: None,
            then,
            step,
            price_cents,
        },
    );
}

/// Throws a draft away.
pub(crate) fn discard(world: &mut World, which: Which) {
    start(
        world,
        Job {
            which,
            details: None,
            cover: None,
            then: Then::Stay,
            step: Step::Discarding,
            price_cents: 0,
        },
    );
}

/// Why a version priced at `price_cents` cannot be put on the shelves
/// or paid to be verified yet, if it cannot; the seller terms are
/// shown where they have not been agreed to.
fn blocked(world: &mut World, price_cents: u32) -> Option<String> {
    let market = world.resource::<Market>();
    if !market.signed_in() {
        return Some("Sign in to the bazaar first.".into());
    }
    let me = market.me.clone()?;
    if !me.has_terms {
        read_terms(world);
        return Some(
            "Agree to the seller terms, then do it again.".into(),
        );
    }
    (price_cents > 0 && !me.payouts.can_charge()).then(|| {
        "To sell for a price, set up payouts first, or make it free."
            .into()
    })
}

fn start(world: &mut World, job: Job) {
    if world.resource::<Drafts>().job.is_some() {
        return;
    }
    let publishing = job.then != Then::Stay
        || matches!(job.step, Step::Publishing | Step::Verifying);
    if publishing && let Some(why) = blocked(world, job.price_cents) {
        world.resource_mut::<Drafts>().said = Some((why, true));
        return;
    }
    let step = job.step;
    let mut drafts = world.resource_mut::<Drafts>();
    drafts.said = None;
    drafts.job = Some(job);
    ask(world, step);
}

fn ask(world: &mut World, step: Step) {
    let Some(token) = world.resource::<Market>().token() else {
        return finish(
            world,
            "Sign in to the bazaar first.".into(),
            true,
        );
    };
    let Some(job) = world.resource::<Drafts>().job.clone() else {
        return;
    };
    if let Some(job) = &mut world.resource_mut::<Drafts>().job {
        job.step = step;
    }
    let (id, version) = (job.which.id, job.which.version);
    let done =
        move |came| market::Answer::Drafts(Answer::Step(step, came));
    match step {
        Step::Saving => {
            let details = job.details.unwrap_or_default();
            call(
                world,
                async move {
                    client::change_version(
                        &token, &id, &version, &details,
                    )
                    .await
                    .map(drop)
                },
                done,
            );
        }
        Step::Covering => {
            let Some((bytes, mime)) = job.cover else {
                return after(world, step);
            };
            call(
                world,
                async move {
                    client::version_cover(
                        &token, &id, &version, bytes, &mime,
                    )
                    .await
                },
                done,
            );
        }
        Step::Publishing => call(
            world,
            async move {
                client::publish_version(&token, &id, &version)
                    .await
                    .map(drop)
            },
            done,
        ),
        Step::Verifying => call(
            world,
            async move {
                client::verify_version(&token, &id, &version).await
            },
            |came| market::Answer::Drafts(Answer::Verifying(came)),
        ),
        Step::Discarding => call(
            world,
            async move { client::discard(&token, &id, &version).await },
            done,
        ),
    }
}

/// Ends the job going on, saying `said`.
fn finish(world: &mut World, said: String, wrong: bool) {
    let mut drafts = world.resource_mut::<Drafts>();
    drafts.job = None;
    drafts.said = Some((said, wrong));
    account::ask_mine(world);
}

/// Goes on from `step`, which went through.
fn after(world: &mut World, step: Step) {
    let Some(job) = world.resource::<Drafts>().job.clone() else {
        return;
    };
    let version = &job.which.version;
    match (step, job.then) {
        (Step::Saving, _) if job.cover.is_some() => {
            ask(world, Step::Covering);
        }
        (Step::Saving | Step::Covering, Then::Stay) => {
            finish(world, "Draft saved.".into(), false);
        }
        (Step::Saving | Step::Covering, Then::Publish) => {
            ask(world, Step::Publishing);
        }
        (Step::Saving | Step::Covering, Then::Verify) => {
            ask(world, Step::Verifying);
        }
        (Step::Publishing, _) => {
            finish(
                world,
                format!("v{version} is live, unverified."),
                false,
            );
            ask_shelves(world);
        }
        (Step::Discarding, _) => {
            finish(world, "Draft discarded.".into(), false);
        }
        (Step::Verifying, _) => {}
    }
}

fn watch(world: &mut World) {
    let now = now();
    let Some(paying) = world.resource::<Drafts>().paying.clone()
    else {
        return;
    };
    let token = world.resource::<Market>().token();
    let (true, Some(token)) = (!paying.asking.over(now), token)
    else {
        world.resource_mut::<Drafts>().paying = None;
        return;
    };
    if !paying.asking.due(now) {
        return;
    }
    if let Some(paying) = &mut world.resource_mut::<Drafts>().paying {
        paying.asking.out = true;
    }
    call(
        world,
        async move { client::payment(&token, &paying.payment).await },
        |came| market::Answer::Drafts(Answer::Payment(came)),
    );
}

/// Takes in where the payment of a verification stands: once paid,
/// the version is checked, and the checks' own watch asks after it.
fn paid(world: &mut World, payment: Result<Paying, Refusal>) {
    let now = now();
    let status = match payment {
        Ok(status) => status,
        // Asked again in a while.
        Err(_) => Paying::Pending,
    };
    let mut drafts = world.resource_mut::<Drafts>();
    let said = match status {
        Paying::Pending => {
            if let Some(paying) = &mut drafts.paying {
                paying.asking.heard(now);
            }
            return;
        }
        Paying::Paid => ("Paid. Our agents are checking it.", false),
        Paying::Expired | Paying::Failed => (
            "The payment did not go through. Pay again to verify it.",
            true,
        ),
    };
    drafts.paying = None;
    drafts.said = Some((said.0.into(), said.1));
    account::ask_mine(world);
}

pub(super) fn answered(world: &mut World, answer: Answer) {
    match answer {
        Answer::Tags(words, tags) => {
            let mut drafts = world.resource_mut::<Drafts>();
            if drafts.tags.0 == words {
                drafts.tags.1 = tags.unwrap_or_default();
            }
        }
        Answer::Files(id, version, files) => {
            let files = match files {
                Ok(files) => Files::Got(files),
                Err(why) => Files::Failed(why.words()),
            };
            world
                .resource_mut::<Drafts>()
                .files
                .insert((id, version), files);
        }
        Answer::Step(step, Ok(())) => after(world, step),
        Answer::Step(_, Err(why)) | Answer::Verifying(Err(why)) => {
            finish(world, why.words(), true);
        }
        Answer::Verifying(Ok(fee)) => verified(world, &fee),
        Answer::Payment(came) => paid(world, came),
    }
}

/// Opens Stripe's page to pay for the verification, and asks after
/// the version until it is paid.
fn verified(world: &mut World, fee: &Fee) {
    browse(world, &fee.checkout_url);
    let which = world
        .resource::<Drafts>()
        .job
        .as_ref()
        .map(|job| job.which.clone());
    if let Some(which) = which {
        world.resource_mut::<Drafts>().paying = Some(Verification {
            which,
            payment: fee.payment_id.clone(),
            asking: Asking::new(
                now(),
                PAYMENT_POLL,
                PAYMENT_PATIENCE,
            ),
        });
    }
    finish(
        world,
        format!(
            "Pay {} on Stripe's page in your browser. The checks \
             start once it is paid.",
            price_words(fee.amount_cents)
        ),
        false,
    );
}
