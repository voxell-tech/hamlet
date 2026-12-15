//! The bazaar's checks of what the chief sells, and reports of what
//! others sell: the chief's listings asked after while one is being
//! checked, a version the checks rejected handed to a person at the
//! bazaar, and a listing reported with its reason.

use bevy::app::{App, Update};
use bevy::ecs::resource::Resource;
use bevy::ecs::schedule::IntoScheduleConfigs;
use bevy::ecs::system::Res;
use bevy::ecs::world::World;

use crate::bazaar::market::client::{self, Refusal};
use crate::bazaar::market::lot::{Check, Sold, Stage};
use crate::bazaar::market::{self, Market, account, call};
use crate::bazaar::shelf::now;

/// How often the chief's listings are asked after while one is
/// being checked, in milliseconds.
const EVERY: u64 = 5_000;

/// The most letters of a report's reason.
pub(crate) const REASON: usize = 1_000;

pub(super) fn plugin(app: &mut App) {
    app.init_resource::<Watch>()
        .init_resource::<Reporting>()
        .add_systems(Update, watch.run_if(checking));
}

/// What the bazaar's server answered about the checks or a report.
#[derive(Debug)]
pub(crate) enum Answer {
    /// The checks of the version of the listing of this id, after a
    /// person was asked to look at it.
    Asked(String, String, Result<Check, Refusal>),
    /// What reporting the listing of this id came to.
    Reported(String, Result<(), Refusal>),
}

/// When the chief's listings are next asked after, in milliseconds
/// since 1970.
#[derive(Resource, Default)]
pub(crate) struct Watch {
    next: u64,
}

/// A report of someone else's listing, as it is written and sent.
#[derive(Resource, Clone, PartialEq, Debug, Default)]
pub(crate) struct Reporting {
    /// The listing whose report is being written, if one is.
    pub open: Option<String>,
    pub reason: String,
    pub sending: bool,
    /// What came of the last report, of the listing of this id, and
    /// whether it went wrong.
    pub said: Option<(String, String, bool)>,
}

/// Whether a version of `sold` is being checked.
pub(crate) fn is_checked(sold: &Sold) -> bool {
    sold.check.as_ref().is_some_and(Check::is_running)
        || sold
            .versions
            .iter()
            .any(|one| one.stage == Stage::Checking)
}

fn checking(market: Res<Market>) -> bool {
    market.mine.iter().any(is_checked)
}

fn watch(world: &mut World) {
    let now = now();
    let mut watch = world.resource_mut::<Watch>();
    if now < watch.next {
        return;
    }
    watch.next = now + EVERY;
    account::ask_mine(world);
}

/// Asks a person at the bazaar to look again at `version` of the
/// chief's listing `id`, if the checks rejected it and nobody was
/// asked yet.
pub(crate) fn ask_human(world: &mut World, id: &str, version: &str) {
    let market = world.resource::<Market>();
    let (Some(token), Some(asked)) = (
        market.token(),
        market
            .sold(id)
            .and_then(|sold| {
                sold.versions
                    .iter()
                    .find(|one| one.version == version)
            })
            .filter(|one| {
                !one.reasons.is_empty() && !one.human_asked
            }),
    ) else {
        return;
    };
    let version = asked.version.clone();
    let id = id.to_string();
    let kept = id.clone();
    let sent = version.clone();
    call(
        world,
        async move { client::ask_human(&token, &kept, &sent).await },
        move |came| {
            market::Answer::Check(Answer::Asked(id, version, came))
        },
    );
}

/// Opens the report of the listing `id`, or shuts it.
pub(crate) fn write_report(world: &mut World, id: Option<&str>) {
    let mut reporting = world.resource_mut::<Reporting>();
    reporting.open = id.map(str::to_string);
    reporting.reason.clear();
    reporting.said = None;
}

/// Sends the report being written, unless it says nothing.
pub(crate) fn report(world: &mut World) {
    let reporting = world.resource::<Reporting>();
    let (Some(id), false) =
        (reporting.open.clone(), reporting.sending)
    else {
        return;
    };
    let reason = reporting.reason.trim().to_string();
    if reason.is_empty() {
        world.resource_mut::<Reporting>().said =
            Some((id, "Say what is wrong with it.".into(), true));
        return;
    }
    let Some(token) = world.resource::<Market>().token() else {
        world.resource_mut::<Reporting>().said =
            Some((id, "Sign in to the bazaar first.".into(), true));
        return;
    };
    world.resource_mut::<Reporting>().sending = true;
    let kept = id.clone();
    call(
        world,
        async move { client::report(&token, &kept, &reason).await },
        move |came| market::Answer::Check(Answer::Reported(id, came)),
    );
}

pub(super) fn answered(world: &mut World, answer: Answer) {
    match answer {
        Answer::Asked(id, version, Ok(check)) => {
            let mut market = world.resource_mut::<Market>();
            if let Some(sold) = market
                .mine
                .iter_mut()
                .find(|sold| sold.listing.id == id)
            {
                for one in sold
                    .versions
                    .iter_mut()
                    .filter(|one| one.version == version)
                {
                    one.human_asked = true;
                }
                if sold
                    .check
                    .as_ref()
                    .is_none_or(|was| was.version == check.version)
                {
                    sold.check = Some(check);
                }
            }
        }
        Answer::Asked(_, _, Err(why)) => {
            world.resource_mut::<Market>().say(why.words(), true);
            // Asked already, or decided on: the checks say which.
            if why.status == Some(409) {
                account::ask_mine(world);
            }
        }
        Answer::Reported(id, came) => {
            let said = match came {
                Ok(()) => (
                    "Thank you. A person at the bazaar will look at \
                     it."
                    .to_string(),
                    false,
                ),
                // Reported once already.
                Err(why) if why.status == Some(409) => (
                    "You reported it already. A person at the \
                     bazaar will look at it."
                        .to_string(),
                    false,
                ),
                Err(why) => (why.words(), true),
            };
            let mut reporting = world.resource_mut::<Reporting>();
            reporting.sending = false;
            if !said.1 {
                reporting.open = None;
                reporting.reason.clear();
            }
            reporting.said = Some((id, said.0, said.1));
        }
    }
}
