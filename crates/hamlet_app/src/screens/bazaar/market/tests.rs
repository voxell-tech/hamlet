use super::account::Asking;
use super::client::Refusal;
use super::deal::{Act, Deal, Event, Order, Packed};
use super::lot::{Checkout, Draft, Kind, Paying};
use super::sell::{Offer, Part, plan};
use super::*;

fn order() -> Order {
    Order {
        id: "l_1".into(),
        kind: Kind::Agent,
        title: "Scribe".into(),
        version: "1.0.0".into(),
        size: 10,
        sha256: "ab".into(),
        into: Some("home".into()),
    }
}

fn packed(size: u64, sha256: &str) -> Packed {
    Packed {
        size,
        sha256: sha256.into(),
    }
}

#[test]
fn a_paid_deal_waits_for_stripe_then_downloads_and_settles() {
    let order = order();
    let checkout = Checkout {
        owned: false,
        purchase_id: Some("p_1".into()),
        checkout_url: Some("https://checkout".into()),
    };
    let (deal, act) =
        Deal::Buying.next(&order, Event::Bought(Ok(checkout)), 0);
    assert_eq!(act, Some(Act::Open("https://checkout".into())));
    assert!(matches!(deal, Deal::Paying { .. }));
    // Not due yet; then due, and asked once.
    let (deal, act) = deal.next(&order, Event::Tick(1), 1);
    assert_eq!(act, None);
    let (deal, act) = deal.next(&order, Event::Tick(10_000), 10_000);
    assert_eq!(act, Some(Act::Poll("p_1".into())));
    let (deal, act) = deal.next(&order, Event::Tick(20_000), 20_000);
    assert_eq!(act, None, "an ask is already out");
    let (deal, act) =
        deal.next(&order, Event::Paid(Ok(Paying::Paid)), 21_000);
    assert_eq!((&deal, act), (&Deal::Fetching, Some(Act::Download)));
    // A package of another size or sum than the bazaar said is
    // rejected.
    let wrong = deal.clone().next(
        &order,
        Event::Package(Ok(packed(9, "ab"))),
        0,
    );
    assert!(matches!(wrong.0, Deal::Failed(_)));
    let wrong = deal.clone().next(
        &order,
        Event::Package(Ok(packed(10, "cd"))),
        0,
    );
    assert!(matches!(wrong.0, Deal::Failed(_)));
    let (deal, act) =
        deal.next(&order, Event::Package(Ok(packed(10, "AB"))), 0);
    assert_eq!((&deal, act), (&Deal::Settling, Some(Act::Settle)));
    let (deal, _) = deal.next(
        &order,
        Event::Settled(Ok("scribe moved into home.".into())),
        0,
    );
    assert_eq!(deal, Deal::Done("scribe moved into home.".into()));
}

#[test]
fn a_payment_is_asked_again_for_a_blip_and_ends_for_a_no() {
    let order = order();
    let paying = Deal::Paying {
        url: "https://checkout".into(),
        purchase: "p_1".into(),
        asking: deal_asking(),
    };
    let blip = Refusal::new(None, "unreachable", "Out.".into());
    let (deal, act) =
        paying.clone().next(&order, Event::Paid(Err(blip)), 7);
    assert!(matches!(deal, Deal::Paying { .. }));
    assert_eq!(act, None);
    let no = Refusal::new(Some(404), "not_found", "Gone.".into());
    let (deal, _) = paying.next(&order, Event::Paid(Err(no)), 7);
    assert_eq!(deal, Deal::Failed("Gone.".into()));
}

fn deal_asking() -> Asking {
    Asking::new(0, 5_000, 1_800_000)
}

#[test]
fn a_free_or_owned_listing_goes_straight_to_its_download() {
    let order = order();
    let free = Checkout {
        owned: true,
        purchase_id: None,
        checkout_url: None,
    };
    let (deal, act) =
        Deal::Buying.next(&order, Event::Bought(Ok(free)), 0);
    assert_eq!((deal, act), (Deal::Fetching, Some(Act::Download)));
    let owned = Refusal::new(Some(409), "conflict", "Owned.".into());
    let (deal, _) =
        Deal::Buying.next(&order, Event::Bought(Err(owned)), 0);
    assert_eq!(deal, Deal::Fetching);
    let (deal, _) = Deal::Settling.next(
        &order,
        Event::Settled(Err("taken".into())),
        0,
    );
    assert!(
        matches!(deal, Deal::Failed(why) if why.contains("taken"))
    );
}

#[test]
fn a_token_is_used_only_with_the_server_it_came_from() {
    let mut market = Market::new(client::server());
    market.token = Some("hms_1".into());
    assert_eq!(market.token().as_deref(), Some("hms_1"));
    market.server = "https://elsewhere.example".into();
    assert_eq!(market.token(), None);
    assert!(!market.signed_in());
}

fn offer(id: Option<&str>, wares: bool) -> Offer {
    Offer {
        id: id.map(String::from),
        draft: Draft::default(),
        wares: wares.then(|| protocol::Packing::Tools {
            tools: vec!["cal".into()],
        }),
        version: String::new(),
        cover: Some((vec![1], "image/png".into())),
        publish: true,
    }
}

#[test]
fn a_sale_saves_then_uploads_then_covers_then_lists() {
    assert_eq!(
        plan(&offer(None, true), false),
        Ok(vec![
            Part::Save,
            Part::Release,
            Part::Cover,
            Part::Publish
        ])
    );
    assert!(plan(&offer(None, false), false).is_err());
}

#[test]
fn a_version_that_is_out_changes_only_with_a_new_one() {
    assert_eq!(
        plan(&offer(Some("l_1"), true), true),
        Ok(vec![Part::Release, Part::Cover, Part::Publish])
    );
    assert!(plan(&offer(Some("l_1"), false), true).is_err());
}
