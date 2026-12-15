//! Selling at the bazaar: an agent, a hamlet or tools packed by the
//! realm's server and handed to the window in parts, then put up as
//! a new listing with it as its draft first version, or uploaded as
//! the next draft version of a listing of the chief's; and a listing
//! of the chief's put on the shelves or taken off. One sale goes at
//! a time.

use base64::Engine;
use base64::engine::general_purpose::STANDARD;
use bevy::app::App;
use bevy::ecs::resource::Resource;
use bevy::ecs::world::World;
use hamlet_client::messages::Response;
use hamlet_client::outbox::Outbox;
use hamlet_protocol::client as protocol;

use crate::bazaar::market::client::{self, Refusal};
use crate::bazaar::market::lot::{Kind, Lot, Release};
use crate::bazaar::market::{
    self, Market, ask_account, ask_shelves, call, rejection,
};

/// The version a new listing's first draft is uploaded as.
pub(crate) const FIRST_VERSION: &str = "0.0.1";

pub(super) fn plugin(app: &mut App) {
    app.init_resource::<Selling>().init_resource::<Housed>();
}

/// The tools added by hand that can be sold, as the realm's server
/// last told, or why it could not; and the read asking for them.
#[derive(Resource, Clone, PartialEq, Debug, Default)]
pub(crate) struct Housed {
    pub tools: Option<Result<Vec<protocol::PackableTool>, String>>,
    asked: Option<protocol::RequestId>,
}

/// Something packed and uploaded.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Offer {
    /// The listing it is a new version of; `None` for a new listing.
    pub id: Option<String>,
    pub kind: Kind,
    /// A new listing's first title.
    pub title: String,
    pub wares: protocol::Packing,
}

/// How putting something up for sale goes.
#[derive(Resource, Clone, Debug, PartialEq, Default)]
pub(crate) struct Selling(pub Option<Sale>);

/// A sale and the step it is on.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Sale {
    pub offer: Offer,
    pub step: Step,
    /// The package packed by the realm's server, as far as it came.
    package: Option<Vec<u8>>,
}

/// A step of a sale.
#[derive(Clone, Debug, PartialEq)]
pub(crate) enum Step {
    /// The realm's server packs it, answering this read.
    Packing(protocol::RequestId),
    /// The listing is made, with the package as its first draft.
    Creating,
    /// The package goes up as the next draft version.
    Uploading,
    /// Uploaded, as this version of the listing of this id.
    Done(String, String),
    Failed(String),
}

impl Step {
    pub fn is_going(&self) -> bool {
        !matches!(self, Step::Done(..) | Step::Failed(_))
    }
}

/// What the bazaar's server answered for a sale, or a listing put on
/// the shelves or taken off.
#[derive(Debug)]
pub(crate) enum Answer {
    Created(Result<Lot, Refusal>),
    Released(Result<Release, Refusal>),
    /// A listing put on the shelves, or taken off.
    Shelved(bool, Result<Lot, Refusal>),
}

/// Asks the realm's server for the tools that can be sold.
pub(crate) fn ask_tools(world: &mut World) {
    let request = world.resource_mut::<Outbox>().send(|id| {
        protocol::ClientMessage::Read(protocol::Read::Tools { id })
    });
    world.resource_mut::<Housed>().asked = Some(request);
}

fn is_going(world: &World) -> bool {
    world
        .resource::<Selling>()
        .0
        .as_ref()
        .is_some_and(|sale| sale.step.is_going())
}

/// Why the bazaar cannot be sold to now, if it cannot.
fn closed(market: &Market, offer: &Offer) -> Option<String> {
    if !market.signed_in() {
        return Some("Sign in to the bazaar first.".into());
    }
    let kind = market
        .rules
        .as_ref()
        .and_then(|rules| {
            rules.kinds.iter().find(|one| one.kind == offer.kind)
        })
        .filter(|one| !one.is_open);
    kind.map(|_| "The bazaar does not take this kind yet.".into())
}

/// Packs `offer`, then sends it to the bazaar.
pub(crate) fn sell(world: &mut World, offer: Offer) {
    if is_going(world) {
        return;
    }
    let step = match closed(world.resource::<Market>(), &offer) {
        Some(why) => Step::Failed(why),
        None => {
            let wares = offer.wares.clone();
            let request = world.resource_mut::<Outbox>().send(|id| {
                protocol::ClientMessage::Read(
                    protocol::Read::Package { id, of: wares },
                )
            });
            Step::Packing(request)
        }
    };
    world.resource_mut::<Selling>().0 = Some(Sale {
        offer,
        step,
        package: Some(Vec::new()),
    });
}

/// Puts the listing `id` of the chief's on the shelves, or takes it
/// off.
pub(crate) fn shelve(world: &mut World, id: &str, on: bool) {
    let Some(token) = world.resource::<Market>().token() else {
        return world
            .resource_mut::<Market>()
            .say("Sign in to the bazaar first.", true);
    };
    let id = id.to_string();
    call(
        world,
        async move {
            match on {
                true => client::publish(&token, &id).await,
                false => client::unlist(&token, &id).await,
            }
        },
        move |answer| {
            market::Answer::Sell(Answer::Shelved(on, answer))
        },
    );
}

/// Sends the package packed: the listing is made with it as its first
/// version when the offer names none, else it is uploaded as the
/// listing's next.
fn send(world: &mut World) {
    let Some(token) = world.resource::<Market>().token() else {
        return fail(
            world,
            &Refusal::new(
                Some(401),
                "unauthorized",
                "Sign in to the bazaar first.".into(),
            ),
        );
    };
    let Some(sale) = &mut world.resource_mut::<Selling>().0 else {
        return;
    };
    let package = sale.package.take().unwrap_or_default();
    let (id, kind, title) = (
        sale.offer.id.clone(),
        sale.offer.kind,
        sale.offer.title.clone(),
    );
    sale.step = match id {
        Some(_) => Step::Uploading,
        None => Step::Creating,
    };
    match id {
        Some(id) => call(
            world,
            async move {
                client::release(&token, &id, None, &package).await
            },
            |answer| market::Answer::Sell(Answer::Released(answer)),
        ),
        None => call(
            world,
            async move {
                client::create_with(&token, kind, &title, &package)
                    .await
            },
            |answer| market::Answer::Sell(Answer::Created(answer)),
        ),
    }
}

/// Ends the sale with the version `version` of the listing `id`
/// uploaded.
fn finish(world: &mut World, id: String, version: String) {
    let Some(sale) = &mut world.resource_mut::<Selling>().0 else {
        return;
    };
    sale.package = None;
    sale.step = Step::Done(id, version);
    ask_account(world);
}

fn fail(world: &mut World, why: &Refusal) {
    let Some(sale) = &world.resource::<Selling>().0 else {
        return;
    };
    // A listing takes one draft at a time.
    let words = match (why.code.as_str(), &sale.offer.id) {
        ("conflict", Some(_)) => "Finish the draft first: publish, \
                                  verify or discard it."
            .to_string(),
        _ => why.words(),
    };
    fail_with(world, words);
}

/// Ends the sale for `why`.
fn fail_with(world: &mut World, why: String) {
    let Some(sale) = &mut world.resource_mut::<Selling>().0 else {
        return;
    };
    sale.package = None;
    sale.step = Step::Failed(why);
    ask_account(world);
}

pub(super) fn answered(world: &mut World, answer: Answer) {
    if let Answer::Shelved(on, answer) = answer {
        let said = match answer {
            Ok(lot) if on => {
                (format!("{} is on the shelves.", lot.title), false)
            }
            Ok(lot) => (
                format!(
                    "{} is off the shelves. Those who own it keep \
                     it.",
                    lot.title
                ),
                false,
            ),
            Err(why) => (why.words(), true),
        };
        world.resource_mut::<Market>().said = Some(said);
        ask_account(world);
        return ask_shelves(world);
    }
    if !is_going(world) {
        return;
    }
    match answer {
        Answer::Created(Ok(lot)) => {
            finish(world, lot.id, FIRST_VERSION.into());
        }
        Answer::Released(Ok(release)) => {
            let id = world
                .resource::<Selling>()
                .0
                .as_ref()
                .and_then(|sale| sale.offer.id.clone());
            if let Some(id) = id {
                finish(world, id, release.version);
            }
        }
        Answer::Created(Err(why)) | Answer::Released(Err(why)) => {
            fail(world, &why);
        }
        Answer::Shelved(..) => {}
    }
}

/// Takes in the tools the realm's server told of, and the parts of
/// the package it packed.
pub(super) fn heard(world: &mut World, response: &Response) {
    let mut housed = world.resource_mut::<Housed>();
    if housed.asked.as_ref() == Some(&response.to) {
        housed.asked = None;
        housed.tools = Some(match &response.message {
            protocol::ServerMessage::Read(
                protocol::ReadResult::Tools { tools, .. },
            ) => Ok(tools.clone()),
            other => Err(rejection(other)
                .unwrap_or_else(|| "it answered oddly".into())),
        });
        return;
    }
    let packing = match &world.resource::<Selling>().0 {
        Some(Sale {
            step: Step::Packing(request),
            ..
        }) => *request == response.to,
        _ => false,
    };
    if !packing {
        return;
    }
    let part = match &response.message {
        protocol::ServerMessage::Read(
            protocol::ReadResult::Package { package, .. },
        ) => package.clone(),
        other => {
            let why = rejection(other)
                .unwrap_or_else(|| "it answered oddly".into());
            return fail_with(
                world,
                format!("It could not be packed: {why}"),
            );
        }
    };
    let most = most_bytes(world);
    let mut selling = world.resource_mut::<Selling>();
    let Some(sale) = &mut selling.0 else {
        return;
    };
    let Some(bytes) = &mut sale.package else {
        return;
    };
    let decoded = STANDARD.decode(&part.data).ok();
    match decoded {
        Some(data) if part.offset == bytes.len() as u64 => {
            bytes.extend(data);
        }
        _ => {
            return fail_with(
                world,
                "The package came wrong from the realm's server."
                    .into(),
            );
        }
    }
    if (bytes.len() as u64) < part.size {
        return;
    }
    if let Some(most) = most.filter(|most| part.size > *most) {
        return fail_with(
            world,
            format!(
                "The package is {} KB, over the {} KB the bazaar \
                 takes.",
                part.size.div_ceil(1024),
                most / 1024
            ),
        );
    }
    send(world);
}

/// The most bytes the bazaar takes of the package of the sale going
/// on, if it has said.
fn most_bytes(world: &World) -> Option<u64> {
    let kind = world.resource::<Selling>().0.as_ref()?.offer.kind;
    world
        .resource::<Market>()
        .rules
        .as_ref()?
        .kinds
        .iter()
        .find(|offered| offered.kind == kind)
        .map(|offered| offered.max_bytes)
}
