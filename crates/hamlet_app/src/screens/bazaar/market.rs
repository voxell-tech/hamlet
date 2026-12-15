//! The bazaar's server, where chiefs buy and sell agents, hamlets and
//! tools: who is signed in, what is on its shelves, what the chief
//! owns, sells and has settled into the realm. Where it cannot be
//! reached, the stalls show the samples.

mod account;
pub(crate) mod assets;
pub(crate) mod check;
pub(crate) mod client;
pub(crate) mod deal;
pub(crate) mod drafts;
#[cfg(test)]
mod live;
pub(crate) mod lot;
pub(crate) mod sell;
mod session;
#[cfg(test)]
mod tests;
pub(crate) mod vault;
pub(crate) mod versions;

use std::collections::BTreeMap;
use std::future::Future;

use bevy::app::{App, PreUpdate, Startup};
use bevy::ecs::observer::On;
use bevy::ecs::resource::Resource;
use bevy::ecs::schedule::IntoScheduleConfigs;
use bevy::ecs::system::{Commands, Res};
use bevy::ecs::world::World;
use hamlet_client::Tokio;
use hamlet_client::messages::Response;
use hamlet_client::outbox::Outbox;
use hamlet_protocol::client as protocol;
use hamlet_protocol::vault::DataKey;
use tokio::sync::mpsc::{
    UnboundedReceiver, UnboundedSender, unbounded_channel,
};

pub(crate) use self::account::{
    Account, Entry, Sheet, Slot, agree, ask_account, browse, cancel,
    change_password, check_payouts, choose_username, enter, forgot,
    go, open_account, payout_words, read_terms, resend, reset,
    set_up_payouts, sign_in, sign_out, sign_up, verify,
};
pub(crate) use self::check::{
    Reporting, ask_human, report, write_report,
};
use self::client::Refusal;
pub(crate) use self::deal::{Deal, buy, install, update};
use self::deal::{Dealing, Order};
use self::lot::{
    AgentMeta, Check, Detail, HamletMeta, Kind, Lot, Maker, Me, Meta,
    Owned, Page, Payouts, Release, Selling as Rules, Shown, Sold,
    Stage, Status, Terms, ToolMeta, ToolsMeta, User, semver,
};
pub(crate) use self::sell::{
    Housed, Offer, Selling, ask_tools, sell, shelve,
};
use crate::PanelSystems;
use crate::bazaar::Stall;
use crate::bazaar::listings::{Agents, Hamlets, Sells, Tools, Wares};
use crate::bazaar::shelf::{self, Stock, now};

/// The most pages of listings asked for.
const PAGES: u32 = 5;

pub(crate) fn plugin(app: &mut App) {
    app.add_plugins((
        shelf::plugin::<Wares<Agents>>,
        shelf::plugin::<Wares<Tools>>,
        shelf::plugin::<Wares<Hamlets>>,
        account::plugin,
        deal::plugin,
        sell::plugin,
        drafts::plugin,
        vault::plugin,
        check::plugin,
    ))
    .init_resource::<Calls>()
    .insert_resource(Market::new(client::server()))
    .add_systems(Startup, session::restore)
    .add_systems(
        PreUpdate,
        hear.run_if(heard).in_set(PanelSystems::Follow),
    )
    .add_observer(answered_by_realm);
}

/// The bazaar's server and all the chief does there.
#[derive(Resource)]
pub(crate) struct Market {
    /// The server the token belongs to.
    pub server: String,
    pub token: Option<String>,
    pub account: Account,
    /// The one signed in, and what they may do. Its `has_terms` is
    /// whether they agreed to the seller terms in force, as far as
    /// those are known.
    pub me: Option<Me>,
    /// The seller terms in force, once the bazaar said.
    pub terms: Option<Terms>,
    /// Setting up payouts waits for the seller terms to be agreed.
    pub paying: bool,
    /// The key that opens the account's vault, while it is open,
    /// kept for the next run beside the token.
    pub(crate) data_key: Option<DataKey>,
    /// What the bazaar lets be sold, once it said.
    pub rules: Option<Rules>,
    /// How asking for the shelves went.
    pub reach: Reach,
    /// Every listing on the shelves, as they last came.
    pub lots: Vec<Lot>,
    /// The listings on their own pages, by id.
    pub details: BTreeMap<String, Detail>,
    /// What the one signed in owns.
    pub library: Vec<Owned>,
    /// What the one signed in sells, in every state.
    pub mine: Vec<Sold>,
    /// What was bought and settled into the realm, by listing.
    pub bought: BTreeMap<String, protocol::Bought>,
    /// What came of the last thing done with the account or the
    /// listings sold, and whether it went wrong.
    pub said: Option<(String, bool)>,
    /// The listings are being asked for.
    asking: bool,
    /// The pages of listings come so far, while more are asked for.
    paging: Vec<Lot>,
    /// The read of what was bought, while it is asked.
    reading: Option<protocol::RequestId>,
}

/// How asking the bazaar's server for its shelves went. Once its
/// listings came, the stalls show them, and asking again, or failing
/// to, is said over them.
#[derive(Clone, PartialEq, Debug, Default)]
pub(crate) enum Reach {
    #[default]
    Unasked,
    /// Asked for the first time, or again after it failed.
    Asking,
    /// Its listings came.
    Reached,
    /// It could not be asked, for this reason.
    Unreached(String),
}

impl Market {
    pub(crate) fn new(server: String) -> Self {
        Market {
            server,
            token: None,
            account: Account::Out,
            me: None,
            terms: None,
            paying: false,
            data_key: None,
            rules: None,
            reach: Reach::Unasked,
            lots: Vec::new(),
            details: BTreeMap::new(),
            library: Vec::new(),
            mine: Vec::new(),
            bought: BTreeMap::new(),
            said: None,
            asking: false,
            paging: Vec::new(),
            reading: None,
        }
    }

    /// The token, for the server it came from alone.
    pub fn token(&self) -> Option<String> {
        self.token
            .clone()
            .filter(|_| client::server() == self.server)
    }

    /// The one signed in, if anyone is.
    pub fn user(&self) -> Option<&User> {
        match &self.account {
            Account::In(user) => Some(user),
            _ => None,
        }
    }

    pub fn signed_in(&self) -> bool {
        self.token().is_some()
    }

    /// The listing `id`, wherever it was seen.
    pub fn lot(&self, id: &str) -> Option<&Lot> {
        self.details
            .get(id)
            .map(|detail| &detail.listing)
            .into_iter()
            .chain(&self.lots)
            .chain(self.library.iter().map(|owned| &owned.listing))
            .chain(self.mine.iter().map(|sold| &sold.listing))
            .find(|lot| lot.id == id)
    }

    /// The listing `id` of the chief's own, as they see it.
    pub fn sold(&self, id: &str) -> Option<&Sold> {
        self.mine.iter().find(|sold| sold.listing.id == id)
    }

    /// Makes `has_terms` of the one signed in say whether they agreed
    /// to the seller terms in force, once both are known.
    pub(crate) fn settle_terms(&mut self) {
        if let (Some(me), Some(terms)) = (&mut self.me, &self.terms) {
            me.has_terms = me.agreed_to(&terms.version);
        }
    }

    pub fn is_owned(&self, id: &str) -> bool {
        self.library.iter().any(|owned| owned.listing.id == id)
            || self.details.get(id).is_some_and(|detail| detail.owned)
    }

    pub fn is_sold(&self, id: &str) -> bool {
        self.sold(id).is_some()
            || self.details.get(id).is_some_and(|detail| detail.mine)
    }

    pub(crate) fn say(
        &mut self,
        words: impl Into<String>,
        wrong: bool,
    ) {
        self.said = Some((words.into(), wrong));
    }
}

/// What the bazaar's server answered, from the task that asked on its
/// way back to the frame.
pub(crate) enum Answer {
    /// The listings on the shelves from this place on.
    Shelves(u32, Result<Page<Lot>, Refusal>),
    Detail(String, Result<Detail, Refusal>),
    Rules(Result<Rules, Refusal>),
    /// A listing's cover, at its address on the server.
    Picture(String, Result<Vec<u8>, Refusal>),
    Account(account::Answer),
    Deal(deal::Answer),
    Sell(sell::Answer),
    Drafts(drafts::Answer),
    Vault(vault::Answer),
    Check(check::Answer),
}

/// The answers on their way back to the frame.
#[derive(Resource)]
struct Calls {
    tx: UnboundedSender<Answer>,
    rx: UnboundedReceiver<Answer>,
}

impl Default for Calls {
    fn default() -> Self {
        let (tx, rx) = unbounded_channel();
        Calls { tx, rx }
    }
}

/// Runs `ask` on the window's Tokio, and takes in what it came to as
/// the `answer` it makes. Where the window has no runtime to ask on,
/// it is answered at once that the bazaar cannot be reached.
pub(crate) fn call<T: Send + 'static>(
    world: &mut World,
    ask: impl Future<Output = Result<T, Refusal>> + Send + 'static,
    answer: impl FnOnce(Result<T, Refusal>) -> Answer + Send + 'static,
) {
    let Some(tokio) = world.get_resource::<Tokio>().cloned() else {
        let none = Refusal::new(
            None,
            "unreachable",
            "The bazaar could not be reached: nothing here can \
             reach it."
                .into(),
        );
        return answered(world, answer(Err(none)));
    };
    let tx = world.resource::<Calls>().tx.clone();
    tokio.0.spawn(async move {
        let _ = tx.send(answer(ask.await));
    });
}

fn heard(calls: Res<Calls>) -> bool {
    !calls.rx.is_empty()
}

/// Hands each answer that came to what asked.
fn hear(world: &mut World) {
    while let Ok(answer) = world.resource_mut::<Calls>().rx.try_recv()
    {
        answered(world, answer);
    }
}

/// Takes in `answer`.
pub(crate) fn answered(world: &mut World, answer: Answer) {
    match answer {
        Answer::Shelves(offset, page) => shelved(world, offset, page),
        Answer::Detail(id, detail) => detailed(world, id, detail),
        Answer::Rules(rules) => {
            if let Ok(rules) = rules {
                world.resource_mut::<Market>().rules = Some(rules);
            }
        }
        Answer::Picture(url, picture) => {
            crate::bazaar::covers::came(world, &url, picture);
        }
        Answer::Account(answer) => account::answered(world, answer),
        Answer::Deal(answer) => deal::answered(world, answer),
        Answer::Sell(answer) => sell::answered(world, answer),
        Answer::Drafts(answer) => drafts::answered(world, answer),
        Answer::Vault(answer) => vault::answered(world, answer),
        Answer::Check(answer) => check::answered(world, answer),
    }
}

/// Asks for the listings on the shelves, unless they are being asked
/// for.
pub(crate) fn ask_shelves(world: &mut World) {
    let mut market = world.resource_mut::<Market>();
    if market.asking {
        return;
    }
    market.asking = true;
    if market.reach != Reach::Reached {
        market.reach = Reach::Asking;
    }
    market.paging.clear();
    asking::<Agents>(world);
    asking::<Tools>(world);
    asking::<Hamlets>(world);
    ask_page(world, 0);
}

/// Asks for the page of listings from `offset` on.
fn ask_page(world: &mut World, offset: u32) {
    call(world, client::listings(offset), move |page| {
        Answer::Shelves(offset, page)
    });
}

/// Asks for the shelves, and what was bought, the first time a stall
/// of the bazaar's is shown.
pub(crate) fn stocked(world: &mut World) {
    if world.resource::<Market>().reach == Reach::Unasked {
        ask_shelves(world);
        ask_bought(world);
    }
}

/// Asks what the bazaar lets be sold, unless it said.
pub(crate) fn ask_rules(world: &mut World) {
    if world.resource::<Market>().rules.is_none() {
        call(world, client::selling(), Answer::Rules);
    }
}

fn asking<K: Sells>(world: &mut World) {
    world.resource_mut::<Stock<Wares<K>>>().ask();
}

fn shelved(
    world: &mut World,
    offset: u32,
    page: Result<Page<Lot>, Refusal>,
) {
    let mut market = world.resource_mut::<Market>();
    let page = match page {
        Ok(page) => page,
        Err(why) => {
            market.asking = false;
            if market.reach != Reach::Reached {
                market.reach = Reach::Unreached(why.words());
            }
            market.paging.clear();
            return restock(world, Err(why.words()));
        }
    };
    let last = page.items.len() < client::PAGE as usize;
    market.paging.extend(page.items);
    let next = offset + client::PAGE;
    let total = page.total as usize;
    if !last
        && market.paging.len() < total
        && next / client::PAGE < PAGES
    {
        return ask_page(world, next);
    }
    market.lots = std::mem::take(&mut market.paging);
    market.reach = Reach::Reached;
    market.asking = false;
    restock(world, Ok(()));
}

/// Puts what is on the market's shelves on each stall's, or tells
/// each why nothing came.
pub(crate) fn restock(world: &mut World, came: Result<(), String>) {
    restock_of::<Agents>(world, &came);
    restock_of::<Tools>(world, &came);
    restock_of::<Hamlets>(world, &came);
}

fn restock_of<K: Sells>(
    world: &mut World,
    came: &Result<(), String>,
) {
    let items = came.clone().map(|()| {
        world
            .resource::<Market>()
            .lots
            .iter()
            .filter(|lot| lot.kind == K::KIND)
            .cloned()
            .map(Wares::new)
            .collect()
    });
    world.resource_mut::<Stock<Wares<K>>>().came(items, now());
}

/// Asks for all of the listing `id`, for its own page.
pub(crate) fn ask_detail(world: &mut World, id: &str) {
    let token = world.resource::<Market>().token();
    let id = id.to_string();
    let kept = id.clone();
    call(
        world,
        async move { client::detail(token.as_deref(), &kept).await },
        move |detail| Answer::Detail(id, detail),
    );
}

fn detailed(
    world: &mut World,
    id: String,
    detail: Result<Detail, Refusal>,
) {
    // Without it, the page shows what the shelves said.
    if let Ok(detail) = detail {
        world.resource_mut::<Market>().details.insert(id, detail);
    }
}

/// Asks the realm's server what was bought and settled into it.
pub(crate) fn ask_bought(world: &mut World) {
    let request = world.resource_mut::<Outbox>().send(|id| {
        protocol::ClientMessage::Read(protocol::Read::Bought { id })
    });
    world.resource_mut::<Market>().reading = Some(request);
}

/// Takes in what the realm's server says of what was bought, of a
/// package settled and of one packed.
fn answered_by_realm(response: On<Response>, mut commands: Commands) {
    let response = response.event().clone();
    commands.queue(move |world: &mut World| {
        if let protocol::ServerMessage::Read(
            protocol::ReadResult::Bought { bought, to },
        ) = &response.message
            && world.resource::<Market>().reading.as_ref() == Some(to)
        {
            let bought = bought
                .iter()
                .map(|one| (one.listing.clone(), one.clone()))
                .collect::<BTreeMap<_, _>>();
            let mut market = world.resource_mut::<Market>();
            market.reading = None;
            if market.bought != bought {
                market.bought = bought;
            }
            return deal::bought_heard(world);
        }
        deal::heard(world, &response);
        sell::heard(world, &response);
        vault::heard(world, &response);
    });
}

/// The stall that sells listings of `kind`.
pub(crate) fn stall_of(kind: Kind) -> Stall {
    match kind {
        Kind::Agent => Stall::Agents,
        Kind::Tools => Stall::Tools,
        Kind::Hamlet => Stall::Hamlets,
    }
}

/// The words of a rejection of the realm's server, if `message` is
/// one.
pub(crate) fn rejection(
    message: &protocol::ServerMessage,
) -> Option<String> {
    match message {
        protocol::ServerMessage::Fault(fault) => {
            Some(fault.text.clone())
        }
        protocol::ServerMessage::Reply(reply)
            if reply.kind == protocol::ReplyKind::Error =>
        {
            Some(reply.text.clone())
        }
        _ => None,
    }
}

/// A deal held at one of its steps, for a still.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Dealt {
    /// Waiting for Stripe to say it was paid.
    Paying,
    /// Its package is set up in the realm.
    Installing,
}

/// A listing for a still to show: what the server says of one, as
/// much as the stalls draw.
#[derive(Clone, Debug)]
pub struct StagedLot {
    pub id: String,
    pub kind: protocol::PackageKind,
    pub title: String,
    pub summary: String,
    pub description: String,
    pub tags: Vec<String>,
    pub price_cents: u32,
    /// The name its seller is shown by.
    pub seller: String,
    pub owners: u32,
    pub reviews: u32,
    pub stars: f32,
    pub version: String,
    /// The agents it holds with what each is for: an agent's own, a
    /// hamlet's lead first.
    pub agents: Vec<(String, String)>,
    /// How its first agent thinks and speaks.
    pub character: String,
    pub skills: Vec<String>,
    /// The kind of hamlet, in a few words.
    pub hamlet_kind: String,
    /// The tools it holds, each with what it does.
    pub tools: Vec<(String, String)>,
}

impl StagedLot {
    pub fn new(
        id: &str,
        kind: protocol::PackageKind,
        title: &str,
    ) -> Self {
        StagedLot {
            id: id.into(),
            kind,
            title: title.into(),
            summary: String::new(),
            description: String::new(),
            tags: Vec::new(),
            price_cents: 0,
            seller: "Ada Okafor".into(),
            owners: 0,
            reviews: 0,
            stars: 0.0,
            version: "1.0.0".into(),
            agents: Vec::new(),
            character: String::new(),
            skills: Vec::new(),
            hamlet_kind: String::new(),
            tools: Vec::new(),
        }
    }

    /// Where its cover is on the server.
    pub fn cover(&self) -> String {
        cover_of(&self.id)
    }

    fn lot(&self) -> Lot {
        let agent = |at: usize| {
            let (name, purpose) =
                self.agents.get(at).cloned().unwrap_or_default();
            AgentMeta {
                name,
                purpose,
                model: None,
                character: self.character.clone(),
                skills: self.skills.clone(),
                notes: true,
            }
        };
        let meta = match self.kind {
            protocol::PackageKind::Agent => Meta::Agent(agent(0)),
            protocol::PackageKind::Hamlet => {
                Meta::Hamlet(HamletMeta {
                    name: self.id.clone(),
                    title: self.title.clone(),
                    kind: self.hamlet_kind.clone(),
                    purpose: String::new(),
                    seed: "42".into(),
                    lead: agent(0),
                    agents: (1..self.agents.len())
                        .map(agent)
                        .collect(),
                })
            }
            protocol::PackageKind::Tools => Meta::Tools(ToolsMeta {
                tools: self
                    .tools
                    .iter()
                    .map(|(name, description)| ToolMeta {
                        name: name.clone(),
                        description: description.clone(),
                        permissions: vec![
                            "run_program".into(),
                            "network".into(),
                        ],
                    })
                    .collect(),
            }),
        };
        Lot {
            id: self.id.clone(),
            kind: match self.kind {
                protocol::PackageKind::Agent => Kind::Agent,
                protocol::PackageKind::Hamlet => Kind::Hamlet,
                protocol::PackageKind::Tools => Kind::Tools,
            },
            title: self.title.clone(),
            summary: self.summary.clone(),
            description: self.description.clone(),
            tags: self.tags.clone(),
            price_cents: self.price_cents,
            status: Status::Listed,
            verified: true,
            seller: Maker {
                id: "u_1".into(),
                username: Some(self.seller.clone()),
            },
            cover_url: Some(self.cover()),
            latest: Some(Release {
                version: self.version.clone(),
                stage: Stage::Verified,
                size: 18_234,
                files: 4,
                created_at: "2026-10-20T00:00:00+00:00".into(),
                published_at: Some(
                    "2026-10-20T00:00:00+00:00".into(),
                ),
                meta: Some(meta),
                shown: Shown {
                    title: self.title.clone(),
                    summary: self.summary.clone(),
                    description: self.description.clone(),
                    price_cents: self.price_cents,
                    tags: self.tags.clone(),
                    cover_url: Some(self.cover()),
                },
                live: true,
                ..Release::default()
            }),
            owners: self.owners,
            stars: self.stars,
            reviews: self.reviews,
            updated_at: "2026-10-20T00:00:00+00:00".into(),
            ..Lot::default()
        }
    }
}

/// The seller terms a still shows: made up, not the bazaar's.
const STILL_TERMS: &str =
    "## Seller terms\n\nYou agree that:\n\n- what you sell is yours \
     to sell, and does what its listing says;\n- a sale is final, \
     and you are paid your share through Stripe;\n- the bazaar may \
     check, and take down, what it finds unsafe.\n";

/// The address of the cover of the listing `id` on the server.
fn cover_of(id: &str) -> String {
    format!("/v1/listings/{id}/cover?v=1")
}

/// The bazaar's server as a still shows it, its answers given by
/// hand, so nothing is asked of the network.
#[derive(Clone, Default)]
pub struct Staged {
    /// The listings on the shelves.
    pub lots: Vec<StagedLot>,
    /// The email of the one signed in; none when nobody is.
    pub user: Option<String>,
    /// The listings the one signed in sells and owns, by id.
    pub mine: Vec<String>,
    pub owned: Vec<String>,
    /// What was settled into the realm.
    pub bought: Vec<protocol::Bought>,
    /// Covers, by the id of their listing, as the bytes of a
    /// picture.
    pub covers: Vec<(String, Vec<u8>)>,
    /// A deal held at a step, of the listing of this id.
    pub deal: Option<(String, Dealt)>,
    /// The bazaar could not be reached, for this reason, and the
    /// stalls show the samples.
    pub unreached: Option<String>,
    /// The one signed in has agreed to no seller terms and set up no
    /// payouts.
    pub new_seller: bool,
    /// The newest version of a listing the one signed in sells, by
    /// its id, was rejected by the checks, for these reasons.
    pub rejected: Option<(String, Vec<String>)>,
    /// What the one signed in sells, as `GET /v1/me/listings`
    /// answers, in place of `mine`.
    pub selling: Option<serde_json::Value>,
    /// The terms for selling, as `GET /v1/sell/config` answers.
    pub fees: Option<serde_json::Value>,
    /// The files of versions, by listing and version, as
    /// `GET /v1/listings/{id}/versions/{version}/files` answers.
    pub files: Vec<(String, String, serde_json::Value)>,
    /// The tags in use that hold some words, and those words, as
    /// `GET /v1/tags` answers.
    pub tags: Option<(String, serde_json::Value)>,
}

/// The version after `version`, as the bazaar numbers the next.
fn after(version: &str) -> String {
    semver(version).map_or_else(
        || "0.0.1".to_string(),
        |(major, minor, patch)| {
            format!("{major}.{minor}.{}", patch + 1)
        },
    )
}

/// Puts the bazaar's server in the state `staged` gives.
pub fn stage(world: &mut World, staged: Staged) {
    let lots =
        staged.lots.iter().map(StagedLot::lot).collect::<Vec<_>>();
    let pick = |ids: &[String]| {
        lots.iter()
            .filter(|lot| ids.contains(&lot.id))
            .cloned()
            .collect::<Vec<_>>()
    };
    let owned = pick(&staged.owned)
        .into_iter()
        .map(|listing| Owned {
            versions: listing.latest.iter().cloned().collect(),
            since: "2026-10-22T00:00:00+00:00".into(),
            listing,
        })
        .collect::<Vec<_>>();
    let mut mine = pick(&staged.mine)
        .into_iter()
        .map(|listing| {
            let shown = listing
                .latest
                .as_ref()
                .map(|latest| latest.shown.clone())
                .unwrap_or_default();
            let mut versions =
                listing.latest.iter().cloned().collect::<Vec<_>>();
            let rejected = staged
                .rejected
                .iter()
                .find(|(id, _)| *id == listing.id)
                .map(|(_, reasons)| Release {
                    version: after(listing.version()),
                    stage: Stage::Rejected,
                    size: 19_480,
                    files: 4,
                    created_at: "2026-10-24T00:00:00+00:00".into(),
                    shown: shown.clone(),
                    reasons: reasons.clone(),
                    ..Release::default()
                });
            let check = rejected.as_ref().map(|rejected| Check {
                version: rejected.version.clone(),
                stage: Stage::Rejected,
                reasons: rejected.reasons.clone(),
                human_review: None,
            });
            versions.splice(0..0, rejected);
            Sold {
                shown,
                versions,
                check,
                listing,
            }
        })
        .collect::<Vec<_>>();
    if let Some(selling) = &staged.selling {
        let body = serde_json::to_vec(selling).unwrap_or_default();
        mine = client::mine_of(&body).unwrap_or_default();
    }
    let user = staged.user.map(|email| User {
        id: "u_2".into(),
        email,
        username: Some("mira".into()),
        email_verified: true,
    });
    let deal = staged.deal.and_then(|(id, dealt)| {
        let lot = lots.iter().find(|lot| lot.id == id)?;
        let order = Order {
            id,
            kind: lot.kind,
            title: lot.title.clone(),
            version: lot.version().to_string(),
            size: lot.latest.as_ref().map_or(0, |latest| latest.size),
            sha256: String::new(),
            into: None,
        };
        let step = match dealt {
            Dealt::Paying => Deal::Paying {
                url: "https://checkout.stripe.com".into(),
                purchase: "p_still".into(),
                asking: account::Asking::new(
                    now(),
                    u64::MAX / 4,
                    u64::MAX / 4,
                ),
            },
            Dealt::Installing => Deal::Settling,
        };
        Some((order, step))
    });
    {
        let mut market = world.resource_mut::<Market>();
        market.reach = match &staged.unreached {
            Some(why) => Reach::Unreached(why.clone()),
            None => Reach::Reached,
        };
        market.lots = lots;
        market.mine = mine;
        market.library = owned;
        market.bought = staged
            .bought
            .into_iter()
            .map(|one| (one.listing.clone(), one))
            .collect();
        market.server = client::server();
        market.token = user.as_ref().map(|_| "hms_still".into());
        market.me = user.as_ref().map(|user| Me {
            user: user.clone(),
            is_admin: false,
            has_terms: !staged.new_seller,
            terms: (!staged.new_seller).then(|| "1".into()),
            payouts: Payouts {
                connected: !staged.new_seller,
                charges_enabled: !staged.new_seller,
                payouts_enabled: !staged.new_seller,
            },
        });
        market.terms = Some(Terms {
            version: "1".into(),
            text: STILL_TERMS.into(),
        });
        market.account = match user {
            Some(user) => Account::In(user),
            None => Account::Out,
        };
    }
    if let Some(deal) = deal {
        world.resource_mut::<Dealing>().deal = Some(deal);
    }
    if let Some(fees) = &staged.fees {
        let body = serde_json::to_vec(fees).unwrap_or_default();
        if let Ok(rules) = client::selling_of(&body) {
            world.resource_mut::<Market>().rules = Some(rules);
        }
    }
    {
        let mut drafts = world.resource_mut::<drafts::Drafts>();
        for (id, version, files) in &staged.files {
            let body = serde_json::to_vec(files).unwrap_or_default();
            let files = client::files_of(&body).unwrap_or_default();
            drafts.files.insert(
                (id.clone(), version.clone()),
                drafts::Files::Got(files),
            );
        }
        if let Some((words, tags)) = staged.tags {
            let tags =
                serde_json::from_value(tags).unwrap_or_default();
            drafts.tags = (words, tags);
        }
    }
    for (id, bytes) in staged.covers {
        crate::bazaar::covers::came(world, &cover_of(&id), Ok(bytes));
    }
    restock(world, staged.unreached.map_or(Ok(()), Err));
}
