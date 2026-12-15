use super::account::Asking;
use super::client::Refusal;
use super::deal::{Act, Deal, Event, Order, Packed};
use super::drafts::{Drafts, Then, Which, go_on};
use super::lot::{Checkout, Kind, Paying};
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

fn rules() -> Rules {
    let kind = |kind, verify_cents| lot::Offer {
        kind,
        is_open: true,
        max_bytes: 1_000,
        verify_cents,
    };
    Rules {
        min_price_cents: 99,
        update_verify_cents: 99,
        kinds: vec![kind(Kind::Agent, 150), kind(Kind::Hamlet, 400)],
    }
}

fn version(version: &str, stage: Stage) -> Release {
    Release {
        version: version.into(),
        stage,
        ..Release::default()
    }
}

#[test]
fn the_update_fee_is_asked_once_a_version_was_verified() {
    let rules = rules();
    let first = [
        version("0.0.1", Stage::Draft),
        version("0.0.2", Stage::Rejected),
    ];
    assert_eq!(rules.to_verify(Kind::Hamlet, &first), 400);
    let later = [
        version("0.0.1", Stage::Verified),
        version("0.0.2", Stage::Draft),
    ];
    assert_eq!(rules.to_verify(Kind::Hamlet, &later), 99);
    assert_eq!(rules.to_verify(Kind::Tools, &first), 0);
}

#[test]
fn a_version_from_before_files_were_counted_still_reads() {
    let at = "2026-12-01T10:00:00.000Z";
    let shown = serde_json::json!({
        "title": "Scribe", "summary": "", "description": "",
        "priceCents": 199, "tags": [], "coverUrl": null,
    });
    let mine = serde_json::json!({"items": [{
        "id": "l_1", "kind": "agent", "title": "Scribe",
        "summary": "", "description": "", "tags": [],
        "priceCents": 199, "currency": "usd", "status": "draft",
        "statusReason": null, "verified": false,
        "seller": {"id": "u1", "username": null}, "coverUrl": null,
        "latest": null, "owners": 0, "stars": 0, "reviews": 0,
        "createdAt": at, "updatedAt": at, "shown": shown,
        "versions": [{"version": "0.0.1", "state": "draft",
            "createdAt": at, "size": null, "fileCount": null,
            "details": null, "reasons": null}],
        "check": null,
    }]});
    let sold = client::mine_of(mine.to_string().as_bytes())
        .expect("the listings of a seller with an old draft");
    let old = &sold[0].versions[0];
    assert_eq!((old.size, old.files), (0, 0));
    assert_eq!(old.shown.title, "Scribe");
}

#[test]
fn a_version_waits_for_the_seller_terms_before_it_is_sent() {
    let mut world = World::new();
    let mut market = Market::new(client::server());
    market.token = Some("hms_1".into());
    market.me = Some(Me {
        has_terms: false,
        ..Me::default()
    });
    world.insert_resource(market);
    world.init_resource::<Drafts>();
    world.init_resource::<Entry>();
    let which = Which {
        id: "l_1".into(),
        version: "0.0.1".into(),
    };
    go_on(&mut world, which, Then::Publish, 0);
    assert_eq!(world.resource::<Entry>().sheet, Some(Sheet::Terms));
    let drafts = world.resource::<Drafts>();
    assert!(drafts.job.is_none());
    assert!(matches!(&drafts.said, Some((_, true))));
}

fn rejected() -> Sold {
    let reasons =
        vec!["Automatic check: it holds an API key.".to_string()];
    Sold {
        listing: Lot {
            id: "l_1".into(),
            ..Lot::default()
        },
        shown: Shown::default(),
        versions: vec![Release {
            reasons: reasons.clone(),
            ..version("1.0.0", Stage::Rejected)
        }],
        check: Some(Check {
            version: "1.0.0".into(),
            stage: Stage::Rejected,
            reasons,
            human_review: None,
        }),
    }
}

#[test]
fn a_rejected_version_waits_for_a_person_once_one_is_asked() {
    let mut world = World::new();
    world.insert_resource(Market::new(client::server()));
    let sold = rejected();
    assert!(!check::is_checked(&sold));
    let asked = Check {
        human_review: Some(lot::HumanReview { decided: false }),
        ..sold.check.clone().unwrap()
    };
    world.resource_mut::<Market>().mine = vec![sold];
    check::answered(
        &mut world,
        check::Answer::Asked("l_1".into(), "1.0.0".into(), Ok(asked)),
    );
    let sold = &world.resource::<Market>().mine[0];
    assert!(sold.versions[0].human_asked);
    let review =
        sold.check.as_ref().and_then(|check| check.human_review);
    assert_eq!(review, Some(lot::HumanReview { decided: false }));
}

#[test]
fn a_report_is_sent_once_and_its_form_shut() {
    let mut world = World::new();
    world.init_resource::<Reporting>();
    write_report(&mut world, Some("l_1"));
    world.resource_mut::<Reporting>().reason = "Spam.".into();
    check::answered(
        &mut world,
        check::Answer::Reported("l_1".into(), Ok(())),
    );
    let reporting = world.resource::<Reporting>();
    assert_eq!(reporting.open, None);
    assert!(
        matches!(&reporting.said, Some((id, _, false)) if id == "l_1")
    );
    write_report(&mut world, Some("l_1"));
    let again = Refusal::new(
        Some(409),
        "conflict",
        "Already reported.".into(),
    );
    check::answered(
        &mut world,
        check::Answer::Reported("l_1".into(), Err(again)),
    );
    let said = world.resource::<Reporting>().said.clone().unwrap();
    assert!(said.1.contains("already") && !said.2);
}
