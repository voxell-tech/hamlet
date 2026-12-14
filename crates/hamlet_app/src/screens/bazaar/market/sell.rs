//! Selling at the bazaar: an agent, a hamlet or tools packed by the
//! realm's server and handed to the window in parts, the listing put
//! up or changed with its words and price, the package uploaded as
//! its new version, its cover sent, and the listing put on the
//! shelves; and a listing of the chief's put on the shelves or taken
//! off. One sale goes at a time.

use base64::Engine;
use base64::engine::general_purpose::STANDARD;
use bevy::app::App;
use bevy::ecs::resource::Resource;
use bevy::ecs::world::World;
use hamlet_client::messages::Response;
use hamlet_client::outbox::Outbox;
use hamlet_protocol::client as protocol;

use crate::bazaar::market::client::{self, Refusal};
use crate::bazaar::market::lot::{
    Draft, Lot, Release, Stage, Status,
};
use crate::bazaar::market::{
    self, Market, ask_account, ask_shelves, call, rejection,
};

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

/// Something put up for sale, or a listing of the chief's changed.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Offer {
    /// The listing changed; `None` for a new one.
    pub id: Option<String>,
    pub draft: Draft,
    /// What is packed as its new version, if one is uploaded.
    pub wares: Option<protocol::Packing>,
    /// The number of the new version; empty for the bazaar's next.
    pub version: String,
    /// A picture for its cover and its media type.
    pub cover: Option<(Vec<u8>, String)>,
    /// Put on the shelves once done.
    pub publish: bool,
}

/// How putting something up for sale goes.
#[derive(Resource, Clone, Debug, PartialEq, Default)]
pub(crate) struct Selling(pub Option<Sale>);

/// A sale and the step it is on.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Sale {
    pub offer: Offer,
    pub step: Step,
    /// What is left to do, the next first.
    todo: Vec<Part>,
    /// The newest version of the listing is out: its words change
    /// only with a new version.
    locked: bool,
    /// The package packed by the realm's server, as far as it came.
    package: Option<Vec<u8>>,
    /// The listing, once it is put up or changed.
    listing: Option<Lot>,
    /// The version uploaded.
    version: Option<String>,
}

/// A step of a sale.
#[derive(Clone, Debug, PartialEq)]
pub(crate) enum Step {
    /// The realm's server packs it, answering this read.
    Packing(protocol::RequestId),
    /// The listing is put up or changed.
    Saving,
    /// The package goes up as its new version.
    Uploading,
    Covering,
    Publishing,
    /// Saved, as the listing of this title, now in this state.
    Done(String, Status),
    Failed(String),
}

impl Step {
    pub fn is_going(&self) -> bool {
        !matches!(self, Step::Done(..) | Step::Failed(_))
    }
}

/// A call of the bazaar's server a sale makes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Part {
    /// Put the listing up, or change it.
    Save,
    /// Upload the package as a version.
    Release,
    Cover,
    /// Put the newest version, and the listing, on the shelves.
    Publish,
}

/// What the bazaar's server answered for a sale, or a listing put on
/// the shelves or taken off.
#[derive(Debug)]
pub(crate) enum Answer {
    Saved(Result<Lot, Refusal>),
    Released(Result<Release, Refusal>),
    Covered(Result<(), Refusal>),
    /// The listing, when the whole of it was put on the shelves.
    Published(Result<Option<Lot>, Refusal>),
    /// A listing put on the shelves, or taken off.
    Shelved(bool, Result<Lot, Refusal>),
}

/// The parts of selling `offer` in order, `locked` saying that the
/// newest version of its listing is out, or why it cannot be sold.
pub(crate) fn plan(
    offer: &Offer,
    locked: bool,
) -> Result<Vec<Part>, String> {
    if offer.id.is_none() && offer.wares.is_none() {
        return Err("Choose what you sell.".into());
    }
    if locked && offer.wares.is_none() {
        return Err("What is out changes only with a new version. \
                    Pack it again to put one up with the new \
                    words."
            .into());
    }
    let mut parts = Vec::new();
    if !locked {
        parts.push(Part::Save);
    }
    if offer.wares.is_some() {
        parts.push(Part::Release);
    }
    if offer.cover.is_some() {
        parts.push(Part::Cover);
    }
    if offer.publish {
        parts.push(Part::Publish);
    }
    Ok(parts)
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
            rules
                .kinds
                .iter()
                .find(|offered| offered.kind == offer.draft.kind)
        })
        .filter(|offered| !offered.is_open);
    kind.map(|_| "The bazaar does not take this kind yet.".into())
}

/// Packs `offer`, then sends it to the bazaar.
pub(crate) fn sell(world: &mut World, offer: Offer) {
    if is_going(world) {
        return;
    }
    let market = world.resource::<Market>();
    let sold = offer.id.as_deref().and_then(|id| market.sold(id));
    let locked = sold.is_some_and(|sold| {
        sold.versions
            .first()
            .is_some_and(|newest| newest.stage != Stage::Draft)
    });
    let listing = sold.map(|sold| sold.listing.clone());
    let planned = match closed(market, &offer) {
        Some(why) => Err(why),
        None => plan(&offer, locked),
    };
    let mut sale = Sale {
        offer,
        step: Step::Saving,
        todo: Vec::new(),
        locked,
        package: None,
        listing,
        version: None,
    };
    match planned {
        Err(why) => sale.step = Step::Failed(why),
        Ok(mut parts) => {
            parts.reverse();
            sale.todo = parts;
        }
    }
    let wares = sale.offer.wares.clone();
    if sale.step == Step::Saving
        && let Some(wares) = wares
    {
        let request = world.resource_mut::<Outbox>().send(|id| {
            protocol::ClientMessage::Read(protocol::Read::Package {
                id,
                of: wares,
            })
        });
        sale.package = Some(Vec::new());
        sale.step = Step::Packing(request);
    }
    let go = sale.step == Step::Saving;
    world.resource_mut::<Selling>().0 = Some(sale);
    if go {
        proceed(world);
    }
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

/// Sets the step of the sale going on.
fn now_on(world: &mut World, step: Step) {
    if let Some(sale) = &mut world.resource_mut::<Selling>().0 {
        sale.step = step;
    }
}

/// Does the next part of the sale, or ends it.
fn proceed(world: &mut World) {
    let Some(sale) = &mut world.resource_mut::<Selling>().0 else {
        return;
    };
    let Some(part) = sale.todo.pop() else {
        return finish(world);
    };
    sale.step = match part {
        Part::Save => Step::Saving,
        Part::Release => Step::Uploading,
        Part::Cover => Step::Covering,
        Part::Publish => Step::Publishing,
    };
    ask(world, part);
}

/// Asks the bazaar's server to do `part` of the sale going on.
fn ask(world: &mut World, part: Part) {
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
    let own = sale.listing.as_ref().map(|lot| lot.id.clone());
    let id = own.or_else(|| sale.offer.id.clone());
    let draft = sale.offer.draft.clone();
    match part {
        Part::Save => {
            let changed = sale.offer.id.clone();
            call(
                world,
                async move {
                    match changed {
                        Some(id) => {
                            client::change(&token, &id, &draft).await
                        }
                        None => client::create(&token, &draft).await,
                    }
                },
                |answer| market::Answer::Sell(Answer::Saved(answer)),
            );
        }
        Part::Release => {
            let package = sale.package.take().unwrap_or_default();
            let version = Some(sale.offer.version.trim().to_string())
                .filter(|version| !version.is_empty());
            // The words of a version that is out ride with the next.
            let words = sale.locked.then_some(draft);
            let id = id.unwrap_or_default();
            call(
                world,
                async move {
                    client::release(
                        &token,
                        &id,
                        version.as_deref(),
                        words.as_ref(),
                        &package,
                    )
                    .await
                },
                |answer| {
                    market::Answer::Sell(Answer::Released(answer))
                },
            );
        }
        Part::Cover => {
            let Some((bytes, media)) = sale.offer.cover.clone()
            else {
                return proceed(world);
            };
            let id = id.unwrap_or_default();
            call(
                world,
                async move {
                    client::cover(&token, &id, bytes, &media).await
                },
                |answer| {
                    market::Answer::Sell(Answer::Covered(answer))
                },
            );
        }
        Part::Publish => {
            let listed = sale
                .listing
                .as_ref()
                .is_some_and(|lot| lot.status == Status::Listed);
            let version = sale.version.clone();
            let id = id.unwrap_or_default();
            call(
                world,
                async move {
                    match version {
                        // A listing on the shelves takes its new
                        // version.
                        Some(version) if listed => {
                            client::publish_version(
                                &token, &id, &version,
                            )
                            .await
                            .map(|_| None)
                        }
                        _ => client::publish(&token, &id)
                            .await
                            .map(Some),
                    }
                },
                |answer| {
                    market::Answer::Sell(Answer::Published(answer))
                },
            );
        }
    }
}

/// Ends the sale with the listing as it is now.
fn finish(world: &mut World) {
    let Some(sale) = &mut world.resource_mut::<Selling>().0 else {
        return;
    };
    sale.package = None;
    let step = match &sale.listing {
        Some(lot) => {
            Step::Done(sale.offer.draft.title.clone(), lot.status)
        }
        None => Step::Failed("The bazaar said nothing of it.".into()),
    };
    sale.step = step;
    ask_account(world);
    ask_shelves(world);
}

fn fail(world: &mut World, why: &Refusal) {
    fail_with(world, why.words());
}

/// Ends the sale for `why`; a listing already put up is said to be
/// kept as a draft.
fn fail_with(world: &mut World, why: String) {
    let Some(sale) = &mut world.resource_mut::<Selling>().0 else {
        return;
    };
    sale.package = None;
    let kept = sale.offer.id.is_none() && sale.listing.is_some();
    sale.step = Step::Failed(match kept {
        true => format!(
            "{why} The listing is kept as a draft: change it from \
             Yours."
        ),
        false => why,
    });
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
    let mut selling = world.resource_mut::<Selling>();
    let Some(sale) = &mut selling.0 else {
        return;
    };
    match answer {
        Answer::Saved(Ok(lot)) => sale.listing = Some(lot),
        Answer::Released(Ok(release)) => {
            sale.version = Some(release.version);
        }
        Answer::Covered(Ok(())) => {}
        Answer::Published(Ok(lot)) => match lot {
            Some(lot) => sale.listing = Some(lot),
            None => {
                if let Some(lot) = &mut sale.listing {
                    lot.status = Status::Listed;
                }
            }
        },
        Answer::Saved(Err(why))
        | Answer::Released(Err(why))
        | Answer::Covered(Err(why))
        | Answer::Published(Err(why)) => return fail(world, &why),
        Answer::Shelved(..) => return,
    }
    proceed(world);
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
    now_on(world, Step::Saving);
    proceed(world);
}

/// The most bytes the bazaar takes of the package of the sale going
/// on, if it has said.
fn most_bytes(world: &World) -> Option<u64> {
    let kind =
        world.resource::<Selling>().0.as_ref()?.offer.draft.kind;
    world
        .resource::<Market>()
        .rules
        .as_ref()?
        .kinds
        .iter()
        .find(|offered| offered.kind == kind)
        .map(|offered| offered.max_bytes)
}
