//! The outfits agents and hamlets wear: the Outfits stall's
//! catalogue from the bazaar's server, what the chief owns there,
//! what each agent and hamlet wears as the realm's server keeps it,
//! putting an outfit on or taking it off, and buying an asset. The
//! [`closet`] downloads the files of what is worn for the realm, and
//! [`viewing`] the file of the asset whose page is open, to show it.

pub(crate) mod closet;
#[cfg(test)]
mod tests;
pub(crate) mod viewing;

use std::cmp::Ordering;
use std::collections::BTreeMap;
use std::future::Future;

use bevy::app::{App, PreUpdate, Update};
use bevy::ecs::entity::Entity;
use bevy::ecs::observer::On;
use bevy::ecs::query::{Changed, Without};
use bevy::ecs::resource::Resource;
use bevy::ecs::schedule::common_conditions::{
    any_component_removed, any_match_filter, resource_changed,
};
use bevy::ecs::schedule::{IntoScheduleConfigs, SystemCondition};
use bevy::ecs::system::{Commands, Res};
use bevy::ecs::world::World;
use hamlet_client::Tokio;
use hamlet_client::messages::Response;
use hamlet_client::outbox::Outbox;
use hamlet_client::realm::{
    HamletId, Identity, Kind, Left, LivesIn, Wearing, shown_of,
};
use hamlet_protocol::client as protocol;
use hamlet_realm::bazaar::Stall;
use hamlet_realm::dress::PlayEmote;
use hamlet_realm::wardrobe::{Category, Target};
use tokio::sync::mpsc::{
    UnboundedReceiver, UnboundedSender, unbounded_channel,
};

use crate::PanelSystems;
use crate::bazaar::market::assets::{self, Asset};
use crate::bazaar::market::client::Refusal;
use crate::bazaar::market::deal::{
    Act, Deal, Event, Order as Terms, Packed, hamlets_of,
};
use crate::bazaar::market::lot::{
    Checkout, Kind as Listed, Purchase,
};
use crate::bazaar::market::{Market, browse, rejection};
use crate::bazaar::shelf::{self, Listing, Stock, now};
use crate::bazaar::{show, traded};
use crate::roll::Roll;

pub(crate) fn plugin(app: &mut App) {
    app.add_plugins((
        shelf::plugin::<Asset>,
        closet::plugin,
        viewing::plugin,
    ))
    .init_resource::<Wardrobe>()
    .init_resource::<Dressed>()
    .init_resource::<AssetDeal>()
    .init_resource::<Fitting>()
    .init_resource::<Calls>()
    .add_observer(heard)
    .add_systems(
        PreUpdate,
        (
            hear.run_if(|calls: Res<Calls>| !calls.rx.is_empty())
                .in_set(PanelSystems::Follow),
            gather
                .run_if(
                    resource_changed::<Roll>
                        .or_eager(
                            any_match_filter::<Changed<Wearing>>,
                        )
                        .or_eager(any_component_removed::<Wearing>),
                )
                .after(crate::roll::turn_roll)
                .in_set(PanelSystems::Bind),
        ),
    )
    .add_systems(
        Update,
        (
            signed.run_if(resource_changed::<Market>),
            tick.run_if(|deal: Res<AssetDeal>| {
                matches!(deal.0, Some((_, Deal::Paying { .. })))
            }),
        ),
    );
}

/// One that wears an outfit: an agent of a hamlet by its id, which
/// its name does not change, or a hamlet by its id.
#[derive(Clone, PartialEq, Eq, Debug)]
pub(crate) enum Who {
    Agent(protocol::AgentId),
    Hamlet(String),
}

impl Who {
    pub fn target(&self) -> Target {
        match self {
            Who::Agent(_) => Target::Agent,
            Who::Hamlet(_) => Target::Hamlet,
        }
    }

    fn wearer(&self) -> protocol::Wearer {
        match self {
            Who::Agent(agent) => {
                protocol::Wearer::Agent { agent: *agent }
            }
            Who::Hamlet(id) => {
                protocol::Wearer::Hamlet { hamlet: id.clone() }
            }
        }
    }
}

/// An agent or a hamlet that may wear an outfit, the words it is
/// shown by, and what it wears.
#[derive(Clone, PartialEq, Debug)]
pub(crate) struct Dresser {
    pub who: Who,
    pub words: String,
    /// The hamlet an agent is of, by the name it is shown by.
    pub home: Option<String>,
    pub outfit: protocol::Outfit,
}

impl Dresser {
    /// The words it is told apart by in a choice.
    pub fn told(&self) -> String {
        match &self.home {
            Some(home) => format!("{} ({home})", self.words),
            None => self.words.clone(),
        }
    }
}

/// Every agent of a hamlet that lives, then every hamlet, as the
/// realm's server says each is dressed.
#[derive(Resource, Clone, PartialEq, Debug, Default)]
pub(crate) struct Dressed(pub Vec<Dresser>);

impl Dressed {
    /// Those of `target`.
    pub fn of(
        &self,
        target: Target,
    ) -> impl Iterator<Item = &Dresser> {
        self.0.iter().filter(move |one| one.who.target() == target)
    }

    pub fn find(&self, who: &Who) -> Option<&Dresser> {
        self.0.iter().find(|one| one.who == *who)
    }

    /// Who wears the asset `id`, and as what.
    pub fn wearers(&self, id: &str) -> Vec<(&Dresser, Category)> {
        self.0
            .iter()
            .flat_map(|one| {
                Category::ALL
                    .into_iter()
                    .filter(|category| {
                        worn_in(&one.outfit, *category)
                            .is_some_and(|worn| asset_of(worn) == id)
                    })
                    .map(move |category| (one, category))
            })
            .collect()
    }

    /// Every `id@version` worn, each once.
    pub fn files(&self) -> Vec<String> {
        let mut all = self
            .0
            .iter()
            .flat_map(|one| {
                Category::ALL.into_iter().filter_map(|category| {
                    worn_in(&one.outfit, category)
                })
            })
            .map(String::from)
            .collect::<Vec<_>>();
        all.sort_unstable();
        all.dedup();
        all
    }
}

/// The `id@version` worn in `category`.
pub(crate) fn worn_in(
    outfit: &protocol::Outfit,
    category: Category,
) -> Option<&str> {
    match category {
        Category::Emote => outfit.emote.as_deref(),
        Category::Skin => outfit.skin.as_deref(),
        Category::Mesh => outfit.mesh.as_deref(),
    }
}

/// The asset's id of an `id@version` worn.
pub(crate) fn asset_of(worn: &str) -> &str {
    worn.split_once('@').map_or(worn, |(id, _)| id)
}

/// The name a file worn is known by: its asset's id and version.
pub(crate) fn file_of(asset: &Asset) -> String {
    format!("{}@{}", asset.id, asset.version)
}

/// What the chief owns of the assets, and what came of the last
/// thing worn.
#[derive(Resource, Default)]
pub(crate) struct Wardrobe {
    /// The assets the chief owns, those taken off the shelves among
    /// them, by id, as the bazaar last said.
    pub owned: BTreeMap<String, Asset>,
    /// What came of the last thing worn, and whether it went wrong.
    pub said: Option<(String, bool)>,
    /// The chief whose assets were last asked for.
    asked_for: Option<String>,
    /// The edit of an outfit the realm's server is to answer.
    waiting: Option<protocol::RequestId>,
}

impl Wardrobe {
    pub fn owns(&self, id: &str) -> bool {
        self.owned.contains_key(id)
    }

    /// The assets the chief owns that `target` wears in `category`.
    pub fn wearable(
        &self,
        target: Target,
        category: Category,
    ) -> impl Iterator<Item = &Asset> {
        self.owned.values().filter(move |asset| {
            asset.target == target && asset.category == category
        })
    }

    /// The title of the `id@version` worn, or its id when it is not
    /// owned here.
    pub fn title(&self, worn: &str) -> String {
        let id = asset_of(worn);
        self.owned.get(id).map_or_else(
            || id.to_string(),
            |asset| asset.title.clone(),
        )
    }

    /// What `outfit` wears, by title, or that it wears its own.
    pub fn describe(&self, outfit: &protocol::Outfit) -> String {
        let titles = Category::ALL
            .into_iter()
            .filter_map(|category| worn_in(outfit, category))
            .map(|worn| self.title(worn))
            .collect::<Vec<_>>();
        match titles.is_empty() {
            true => "Wears its own.".into(),
            false => format!("Wears {}.", titles.join(", ")),
        }
    }
}

impl Listing for Asset {
    type Id = String;
    /// What wears it and its kind.
    type Filter = (Option<Target>, Option<Category>);
    type Order = Order;

    const ORDERS: &'static [(Order, &'static str)] = &[
        (Order::Kind, "By kind"),
        (Order::Cheap, "Price, lowest"),
        (Order::Dear, "Price, highest"),
    ];

    fn id(&self) -> String {
        self.id.clone()
    }

    fn told(&self) -> String {
        format!(
            "{} {} {} {}",
            self.title,
            self.summary,
            self.category.one(),
            self.target.name()
        )
    }

    fn admits(&self, (target, category): &Self::Filter) -> bool {
        target.is_none_or(|t| self.target == t)
            && category.is_none_or(|c| self.category == c)
    }

    fn order(&self, other: &Asset, order: Order) -> Ordering {
        let kind = |asset: &Asset| (asset.target, asset.category);
        match order {
            Order::Kind => kind(self).cmp(&kind(other)),
            Order::Cheap => self.price_cents.cmp(&other.price_cents),
            Order::Dear => other.price_cents.cmp(&self.price_cents),
        }
        .then_with(|| self.title.cmp(&other.title))
    }
}

/// The orders the Outfits stall is shown in.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub(crate) enum Order {
    /// What wears it, then its kind.
    #[default]
    Kind,
    Cheap,
    Dear,
}

/// What the Outfits stall shows: its shelf, or the fitting of
/// everyone or of one.
#[derive(Resource, Clone, PartialEq, Debug, Default)]
pub(crate) struct Fitting {
    pub on: bool,
    pub who: Option<Who>,
    /// The place of the one chosen to wear an asset on its page,
    /// among those that may.
    pub wearer: usize,
}

/// The asset being bought, or last so, by its id.
#[derive(Resource, Default)]
pub(crate) struct AssetDeal(pub Option<(String, Deal)>);

/// What the bazaar's server answered, on its way back to the frame.
#[derive(Debug)]
pub(crate) enum Answer {
    Catalogue(Result<Vec<Asset>, Refusal>),
    Owned(Result<Vec<Asset>, Refusal>),
    Purchase(String, Result<Checkout, Refusal>),
    /// Whether the purchase of the asset was paid: the asset's id.
    Paying(String, Result<Purchase, Refusal>),
    /// A part of a file worn: the file's name, and the byte the part
    /// begins at.
    Part(String, u64, Result<Vec<u8>, Refusal>),
    /// The veiled file of an asset viewed, by its name.
    View(String, Result<Vec<u8>, Refusal>),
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
/// the `answer` it makes. Where there is no runtime, it is answered
/// at once that the bazaar cannot be reached.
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
        Answer::Catalogue(items) => catalogued(world, items),
        Answer::Owned(items) => owned(world, items),
        Answer::Purchase(id, checkout) => {
            step(world, &id, Event::Bought(checkout));
        }
        Answer::Paying(id, purchase) => {
            let paid = purchase.map(|state| state.status);
            step(world, &id, Event::Paid(paid));
        }
        Answer::Part(file, from, part) => {
            closet::came(world, file, from, part);
        }
        Answer::View(file, veiled) => {
            viewing::came(world, file, veiled);
        }
    }
}

/// Asks for the catalogue, unless it is being asked for.
pub(crate) fn ask_catalogue(world: &mut World) {
    if world.resource::<Stock<Asset>>().asking {
        return;
    }
    world.resource_mut::<Stock<Asset>>().ask();
    let token = world.resource::<Market>().token();
    call(
        world,
        async move { assets::assets(token.as_deref(), None, None).await },
        Answer::Catalogue,
    );
}

/// Asks for the catalogue the first time the stall is shown.
pub(crate) fn stocked(world: &mut World) {
    if !world.resource::<Stock<Asset>>().asked {
        ask_catalogue(world);
    }
}

fn catalogued(world: &mut World, items: Result<Vec<Asset>, Refusal>) {
    let items = items.map_err(|why| why.words());
    if let Ok(items) = &items {
        // What the bazaar says is owned, signed in, is owned.
        let mut wardrobe = world.resource_mut::<Wardrobe>();
        for asset in items.iter().filter(|asset| asset.owned) {
            if !wardrobe.owns(&asset.id) {
                wardrobe
                    .owned
                    .insert(asset.id.clone(), asset.clone());
            }
        }
    }
    let items = items.map(|items| marked(world, items));
    world.resource_mut::<Stock<Asset>>().came(items, now());
}

/// `items` each marked owned when the chief owns it.
fn marked(world: &World, mut items: Vec<Asset>) -> Vec<Asset> {
    let wardrobe = world.resource::<Wardrobe>();
    for asset in &mut items {
        asset.owned = wardrobe.owns(&asset.id);
    }
    items
}

/// Marks the catalogue's assets owned as the wardrobe says.
fn remark(world: &mut World) {
    let items = world.resource::<Stock<Asset>>().items.clone();
    let items = marked(world, items);
    if items != world.resource::<Stock<Asset>>().items {
        world.resource_mut::<Stock<Asset>>().stock(items);
    }
}

/// Asks what the one signed in owns.
fn ask_owned(world: &mut World) {
    if let Some(token) = world.resource::<Market>().token() {
        call(
            world,
            async move { assets::my_assets(&token).await },
            Answer::Owned,
        );
    }
}

fn owned(world: &mut World, items: Result<Vec<Asset>, Refusal>) {
    match items {
        Ok(items) => {
            let owned = items
                .into_iter()
                .map(|asset| (asset.id.clone(), asset))
                .collect::<BTreeMap<_, _>>();
            if world.resource::<Wardrobe>().owned != owned {
                world.resource_mut::<Wardrobe>().owned = owned;
            }
            remark(world);
        }
        // Kept as last known: a token run out is the market's to
        // tell.
        Err(why) => bevy::log::warn!(
            "what is owned at the Outfits stall did not come: {}",
            why.words()
        ),
    }
}

/// Asks what is owned once a chief signs in, and forgets it once
/// they sign out.
fn signed(world: &mut World) {
    let market = world.resource::<Market>();
    let login = market.user().map(|user| user.id.clone());
    if !market.signed_in() {
        let wardrobe = world.resource::<Wardrobe>();
        if wardrobe.asked_for.is_some() || !wardrobe.owned.is_empty()
        {
            signed_out(world);
        }
        return;
    }
    if login.is_none()
        || login == world.resource::<Wardrobe>().asked_for
    {
        return;
    }
    world.resource_mut::<Wardrobe>().asked_for = login;
    ask_owned(world);
}

/// Forgets what the chief owned once they sign out, and stops a
/// payment waited on, which was theirs. What is worn stays worn; the
/// files of what the chief owns no more are let go of by the closet.
fn signed_out(world: &mut World) {
    let mut wardrobe = world.resource_mut::<Wardrobe>();
    wardrobe.asked_for = None;
    wardrobe.owned.clear();
    let mut deal = world.resource_mut::<AssetDeal>();
    if deal.0.as_ref().is_some_and(|(_, deal)| deal.is_going()) {
        deal.0 = None;
    }
    world.resource_mut::<closet::Closet>().forget();
    remark(world);
}

/// Buys the asset `id`, or claims it when it is free. A purchase
/// asked while another waits on Stripe takes its place; the one left
/// is still the chief's if it is paid after all, once what is owned
/// is asked again.
pub(crate) fn buy(world: &mut World, id: &str) {
    let going =
        world.resource::<AssetDeal>().0.as_ref().is_some_and(
            |(dealt, deal)| dealt == id && deal.is_going(),
        );
    if going {
        return;
    }
    let deal = match world.resource::<Market>().token() {
        None => {
            Deal::Failed("Sign in to the bazaar to buy.".to_string())
        }
        Some(token) => {
            let (kept, bought) = (id.to_string(), id.to_string());
            call(
                world,
                async move { assets::buy_asset(&token, &bought).await },
                move |checkout| Answer::Purchase(kept, checkout),
            );
            Deal::Buying
        }
    };
    world.resource_mut::<AssetDeal>().0 =
        Some((id.to_string(), deal));
}

/// The terms of the deal of the asset `id`, for the steps a listing
/// of the bazaar takes too; the asset has no package to check.
fn terms(id: &str) -> Terms {
    Terms {
        id: id.to_string(),
        kind: Listed::Agent,
        title: String::new(),
        version: String::new(),
        size: 0,
        sha256: String::new(),
        into: None,
    }
}

/// Moves the purchase of the asset `id` by `event`, if it is the one
/// going on, and does what it asks.
pub(crate) fn step(world: &mut World, id: &str, event: Event) {
    let Some((dealing, deal)) =
        world.resource::<AssetDeal>().0.clone()
    else {
        return;
    };
    if dealing != id || !deal.is_going() {
        return;
    }
    let (deal, act) = deal.next(&terms(id), event, now());
    let done = matches!(deal, Deal::Done(_));
    world.resource_mut::<AssetDeal>().0 =
        Some((id.to_string(), deal));
    match act {
        Some(Act::Open(url)) => browse(world, &url),
        Some(Act::Poll(purchase)) => {
            let token = world.resource::<Market>().token();
            let kept = id.to_string();
            match token {
                Some(token) => call(
                    world,
                    async move {
                        assets::asset_purchase(&token, &purchase)
                            .await
                    },
                    move |state| Answer::Paying(kept, state),
                ),
                None => signed_out(world),
            }
        }
        Some(Act::Download) => closet::keep(world, id),
        // The file is in the realm already: nothing more to hand
        // over.
        Some(Act::Settle) => {
            return step(
                world,
                id,
                Event::Settled(Ok("It is yours.".into())),
            );
        }
        None => {}
    }
    if done {
        bought(world, id);
    }
}

/// The file of the asset `id` is in the realm, `size` bytes.
pub(crate) fn file_came(world: &mut World, file: &str, size: u64) {
    if let Some(id) = fetching(world, file) {
        let packed = Packed {
            size,
            sha256: String::new(),
        };
        step(world, &id, Event::Package(Ok(packed)));
    }
}

/// The file of the asset `id` could not be downloaded.
pub(crate) fn file_missed(
    world: &mut World,
    file: &str,
    why: Refusal,
) {
    if let Some(id) = fetching(world, file) {
        step(world, &id, Event::Package(Err(why)));
    }
}

/// The id of the asset bought whose file `file` is, while it is
/// being downloaded.
fn fetching(world: &World, file: &str) -> Option<String> {
    let (id, deal) = world.resource::<AssetDeal>().0.as_ref()?;
    (*deal == Deal::Fetching && asset_of(file) == id.as_str())
        .then(|| id.clone())
}

/// The asset `id`, wherever it was seen.
pub(crate) fn asset(world: &World, id: &str) -> Option<Asset> {
    world
        .resource::<Wardrobe>()
        .owned
        .get(id)
        .or_else(|| {
            world.resource::<Stock<Asset>>().get(&id.to_string())
        })
        .cloned()
}

/// Takes the asset `id` as the chief's, cheers it in the realm, and
/// asks again what is owned.
fn bought(world: &mut World, id: &str) {
    if let Some(mut asset) = asset(world, id) {
        asset.owned = true;
        world
            .resource_mut::<Wardrobe>()
            .owned
            .insert(id.to_string(), asset);
        remark(world);
    }
    traded(world);
    ask_owned(world);
}

fn tick(world: &mut World) {
    let now = now();
    // Read first, so that the views are not looked at again for
    // nothing.
    let due = match &world.resource::<AssetDeal>().0 {
        Some((id, Deal::Paying { asking, .. }))
            if asking.over(now) || asking.due(now) =>
        {
            Some(id.clone())
        }
        _ => None,
    };
    if let Some(id) = due {
        step(world, &id, Event::Tick(now));
    }
}

/// Has the realm's server put the owned asset `id` on `who` as its
/// `category`, or take off what is there for `None`; an emote put on
/// an agent is played.
pub(crate) fn wear(
    world: &mut World,
    who: &Who,
    category: Category,
    id: Option<String>,
) {
    let target = who.target();
    let mut wardrobe = world.resource_mut::<Wardrobe>();
    let worn = match &id {
        None => None,
        Some(id) => match wardrobe.owned.get(id) {
            None => {
                wardrobe.said = Some((
                    "Buy it at the Outfits stall first.".into(),
                    true,
                ));
                return;
            }
            Some(asset)
                if asset.target != target
                    || asset.category != category =>
            {
                wardrobe.said = Some((
                    format!("{} is not worn there.", asset.title),
                    true,
                ));
                return;
            }
            Some(asset) => Some(file_of(asset)),
        },
    };
    let played = worn.is_some() && category == Category::Emote;
    let mut set = protocol::OutfitSet::default();
    *part(&mut set, category) = Some(worn);
    let wearer = who.wearer();
    let request = world.resource_mut::<Outbox>().send(|id| {
        protocol::ClientMessage::Edit(protocol::Edit::Outfit {
            id,
            set,
            wearer,
        })
    });
    let mut wardrobe = world.resource_mut::<Wardrobe>();
    wardrobe.waiting = Some(request);
    wardrobe.said = None;
    if played && let Who::Agent(agent) = who {
        play(world, *agent);
    }
}

/// The part of `set` of `category`.
fn part(
    set: &mut protocol::OutfitSet,
    category: Category,
) -> &mut Option<Option<String>> {
    match category {
        Category::Emote => &mut set.emote,
        Category::Skin => &mut set.skin,
        Category::Mesh => &mut set.mesh,
    }
}

/// Has the robot of `agent` play the emote it wears now, or as soon
/// as it wears one.
pub(crate) fn play(world: &mut World, agent: protocol::AgentId) {
    world.trigger(PlayEmote(agent));
}

/// Takes in what the realm's server said of the last edit of an
/// outfit.
fn heard(response: On<Response>, mut commands: Commands) {
    let response = response.event().clone();
    commands.queue(move |world: &mut World| {
        let mut wardrobe = world.resource_mut::<Wardrobe>();
        if wardrobe.waiting.as_ref() != Some(&response.to) {
            return;
        }
        wardrobe.waiting = None;
        if let Some(why) = rejection(&response.message) {
            wardrobe.said = Some((why, true));
        }
    });
}

/// Shows what `who` wears, at the Outfits stall.
pub(crate) fn fit(world: &mut World, who: Who) {
    *world.resource_mut::<Fitting>() = Fitting {
        on: true,
        who: Some(who),
        wearer: 0,
    };
    world.resource_mut::<Wardrobe>().said = None;
    show(world, Stall::Outfits);
}

/// Keeps [`Dressed`] as the client's entities say.
fn gather(world: &mut World) {
    let hamlets = hamlets_of(world);
    let outfits = {
        let mut query =
            world.query::<(&HamletId, Option<&Wearing>)>();
        query
            .iter(world)
            .map(|(id, outfit)| {
                (
                    id.0.clone(),
                    outfit.map(|o| o.0.clone()).unwrap_or_default(),
                )
            })
            .collect::<BTreeMap<_, _>>()
    };
    let title_of = |id: &str| {
        hamlets
            .iter()
            .find(|(own, _)| own == id)
            .map(|(_, title)| title.clone())
    };
    let lives = {
        let mut query = world.query_filtered::<(
            Entity,
            &Identity,
            &Kind,
            &LivesIn,
            Option<&Wearing>,
        ), Without<Left>>();
        query
            .iter(world)
            .filter(|(_, _, kind, _, _)| {
                kind.0 == protocol::AgentKind::Hamlet
            })
            .map(|(entity, id, _, lives, outfit)| {
                (
                    entity,
                    id.0,
                    lives.0,
                    outfit.map(|o| o.0.clone()).unwrap_or_default(),
                )
            })
            .collect::<Vec<_>>()
    };
    let mut agents = lives
        .into_iter()
        .map(|(entity, id, hamlet, outfit)| {
            let home = world
                .get::<HamletId>(hamlet)
                .and_then(|own| title_of(&own.0));
            Dresser {
                who: Who::Agent(id),
                words: shown_of(world, entity),
                home,
                outfit,
            }
        })
        .collect::<Vec<_>>();
    agents.sort_by(|a, b| {
        a.home
            .cmp(&b.home)
            .then_with(|| a.words.cmp(&b.words))
            .then_with(|| a.who_id().cmp(&b.who_id()))
    });
    agents.extend(hamlets.iter().map(|(id, title)| Dresser {
        who: Who::Hamlet(id.clone()),
        words: title.clone(),
        home: None,
        outfit: outfits.get(id).cloned().unwrap_or_default(),
    }));
    if world.resource::<Dressed>().0 != agents {
        world.resource_mut::<Dressed>().0 = agents;
    }
}

impl Dresser {
    /// What orders agents of one name.
    fn who_id(&self) -> u64 {
        match &self.who {
            Who::Agent(id) => id.0,
            Who::Hamlet(_) => 0,
        }
    }
}

/// Stocks the Outfits stall with `catalogue`, as `GET /v1/assets`
/// answers, the assets of `owned` the chief's, as if the bazaar had
/// just answered.
pub fn stage(
    world: &mut World,
    catalogue: &serde_json::Value,
    owned: &[String],
) {
    let items = assets::assets_of(catalogue.to_string().as_bytes())
        .unwrap_or_default();
    let login = world
        .resource::<Market>()
        .user()
        .map(|user| user.id.clone());
    let mut wardrobe = world.resource_mut::<Wardrobe>();
    wardrobe.asked_for = login;
    wardrobe.owned = items
        .iter()
        .filter(|asset| owned.contains(&asset.id))
        .map(|asset| (asset.id.clone(), asset.clone()))
        .collect();
    let items = marked(world, items);
    let mut stock = world.resource_mut::<Stock<Asset>>();
    stock.ask();
    stock.came(Ok(items), now());
}
