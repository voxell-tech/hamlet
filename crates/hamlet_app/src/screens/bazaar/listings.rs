//! What chiefs sell one another at the bazaar's server, each a
//! listing on the shelf of its stall: agents at Agents, tools at
//! Tools, and whole hamlets at Hamlets.

use std::cmp::Ordering;
use std::marker::PhantomData;

use crate::bazaar::market::lot::{Kind, Lot};
use crate::bazaar::samples::{ORDERS, Order};
use crate::bazaar::shelf::Listing;

/// The part of each sale that goes to its seller, in percent: the
/// bazaar's fee is ten.
pub(crate) const SELLERS_SHARE: u32 = 90;

/// A kind of listing the bazaar's server sells, and how its stall
/// names it.
pub(crate) trait Sells: Send + Sync + 'static {
    const KIND: Kind;
    /// The stall's name on the way back to it.
    const BACK: &'static str;
    /// What the stall sells, beside its name.
    const ABOUT: &'static str;
    /// What the stall lists, for the words of how many there are.
    const NOUN: &'static str;
    const FIND: &'static str;
}

pub(crate) struct Agents;
pub(crate) struct Tools;
pub(crate) struct Hamlets;

impl Sells for Agents {
    const KIND: Kind = Kind::Agent;
    const BACK: &'static str = "Agents";
    const ABOUT: &'static str =
        "Agents other chiefs made, to join a hamlet.";
    const NOUN: &'static str = "agents";
    const FIND: &'static str =
        "Search by an agent's name or what it does.";
}

impl Sells for Tools {
    const KIND: Kind = Kind::Tools;
    const BACK: &'static str = "Tools";
    const ABOUT: &'static str = "What others made to add to Hamlet.";
    const NOUN: &'static str = "tools";
    const FIND: &'static str =
        "Search by a tool's name or what it adds.";
}

impl Sells for Hamlets {
    const KIND: Kind = Kind::Hamlet;
    const BACK: &'static str = "Hamlets";
    const ABOUT: &'static str = "Whole hamlets, to found at once.";
    const NOUN: &'static str = "hamlets";
    const FIND: &'static str =
        "Search by a hamlet's name or what it is for.";
}

/// A listing of the server's on the shelf of the stall of `K`.
pub(crate) struct Wares<K>(pub Lot, PhantomData<fn() -> K>);

impl<K> Wares<K> {
    pub fn new(lot: Lot) -> Self {
        Wares(lot, PhantomData)
    }
}

impl<K> Clone for Wares<K> {
    fn clone(&self) -> Self {
        Wares::new(self.0.clone())
    }
}

impl<K> PartialEq for Wares<K> {
    fn eq(&self, other: &Self) -> bool {
        self.0 == other.0
    }
}

impl<K: Sells> Listing for Wares<K> {
    type Id = String;
    type Filter = ();
    type Order = Order;

    const ORDERS: &'static [(Order, &'static str)] = ORDERS;

    fn id(&self) -> String {
        self.0.id.clone()
    }

    fn told(&self) -> String {
        let lot = &self.0;
        format!(
            "{} {} {} {} {}",
            lot.title,
            lot.summary,
            lot.tags.join(" "),
            lot.seller.shown(),
            lot.description,
        )
    }

    fn order(&self, other: &Self, order: Order) -> Ordering {
        rank(&self.0, &other.0, order)
            .then_with(|| self.0.title.cmp(&other.0.title))
    }
}

/// The place of `one` against `other` in `order`, as the server puts
/// them.
pub(crate) fn rank(one: &Lot, other: &Lot, order: Order) -> Ordering {
    match order {
        Order::Popular => other.owners.cmp(&one.owners),
        Order::Rated => other
            .stars
            .total_cmp(&one.stars)
            .then(other.reviews.cmp(&one.reviews)),
        Order::Cheapest => one.price_cents.cmp(&other.price_cents),
        Order::Newest => other.updated_at.cmp(&one.updated_at),
    }
}
