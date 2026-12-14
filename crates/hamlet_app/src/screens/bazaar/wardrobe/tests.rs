//! The Outfits stall's catalogue, who wears what as the realm's
//! server says, wearing it, buying, a file come in parts and the
//! veil of a file viewed.

use bevy::app::App;
use hamlet_client::outbox::Outbox;
use hamlet_client::realm::{Wearing, named};
use hamlet_protocol::client::AgentId;
use hamlet_realm::dress::Outfits;
use hamlet_realm::wardrobe::{Category, Target};

use super::closet::{Closet, PART, came};
use super::viewing::unveil;
use super::*;
use crate::bazaar::market::client;
use crate::bazaar::market::deal::PAYMENT_POLL;
use crate::bazaar::market::lot::Paying;
use crate::bazaar::shelf::arranged_of;
use crate::testing::panel_app;

const CATALOGUE: &str = r#"{"items":[
    {"id":"agent-skin-sakura","target":"agent","category":"skin",
     "title":"Sakura","summary":"Soft pinks.","priceCents":99,
     "currency":"usd","version":"1.0.0",
     "owned":false,"updatedAt":"2026-10-01T00:00:00Z"},
    {"id":"agent-emote-wave","target":"agent","category":"emote",
     "title":"Wave","summary":"Waves.","priceCents":0,
     "currency":"usd","version":"1.2.0",
     "owned":true,"updatedAt":"2026-10-01T00:00:00Z"},
    {"id":"hamlet-mesh-well","target":"hamlet","category":"mesh",
     "title":"Well","summary":"A well for each house.",
     "priceCents":500,"currency":"usd","version":"2.0.0",
     "owned":false,"updatedAt":"2026-10-01T00:00:00Z"}]}"#;

fn catalogue() -> Vec<Asset> {
    assets::assets_of(CATALOGUE.as_bytes()).unwrap()
}

fn outfit(
    skin: Option<&str>,
    emote: Option<&str>,
) -> protocol::Outfit {
    protocol::Outfit {
        skin: skin.map(String::from),
        mesh: None,
        emote: emote.map(String::from),
    }
}

#[test]
fn the_catalogue_is_found_by_what_wears_it_and_its_kind() {
    let all = catalogue();
    let titles = |filter: (Option<Target>, Option<Category>),
                  words: &str,
                  order: Order| {
        arranged_of(&all, words, &filter, order)
            .iter()
            .map(|asset| asset.title.as_str())
            .collect::<Vec<_>>()
    };
    assert_eq!(
        titles((None, None), "", Order::Kind),
        ["Wave", "Sakura", "Well"]
    );
    assert_eq!(
        titles((None, None), "", Order::Dear),
        ["Well", "Sakura", "Wave"]
    );
    assert_eq!(
        titles((Some(Target::Agent), None), "", Order::Cheap),
        ["Wave", "Sakura"]
    );
    assert_eq!(
        titles((None, None), "skin pinks", Order::Kind),
        ["Sakura"]
    );
}

#[test]
fn who_wears_an_asset_is_found_by_its_id_whatever_its_version() {
    let agent = |id: u64, words: &str, outfit| Dresser {
        who: Who::Agent(AgentId(id)),
        words: words.into(),
        home: Some("home".into()),
        outfit,
    };
    let dressed = Dressed(vec![
        agent(
            2,
            "ada",
            outfit(
                Some("agent-skin-sakura@1.0.0"),
                Some("agent-emote-wave@1.2.0"),
            ),
        ),
        agent(3, "bo", outfit(Some("agent-skin-sakura@0.9.0"), None)),
        Dresser {
            who: Who::Hamlet("home".into()),
            words: "Pear Tree".into(),
            home: None,
            outfit: protocol::Outfit::default(),
        },
    ]);
    let wearers = dressed
        .wearers("agent-skin-sakura")
        .into_iter()
        .map(|(one, category)| (one.words.as_str(), category))
        .collect::<Vec<_>>();
    assert_eq!(
        wearers,
        [("ada", Category::Skin), ("bo", Category::Skin)]
    );
    assert_eq!(
        dressed.files(),
        [
            "agent-emote-wave@1.2.0",
            "agent-skin-sakura@0.9.0",
            "agent-skin-sakura@1.0.0"
        ]
    );
    assert_eq!(dressed.of(Target::Hamlet).count(), 1);
}

#[test]
fn an_agent_is_dressed_by_its_id_and_a_hamlet_by_its_own() {
    let mut app = panel_app();
    app.init_resource::<Dressed>();
    let world = app.world_mut();
    let ada = named(world, "agent#2").unwrap();
    world.entity_mut(ada).insert(Wearing(outfit(
        Some("agent-skin-sakura@1.0.0"),
        None,
    )));
    gather(world);
    let dressed = world.resource::<Dressed>();
    // The Hand wears nothing, and a name does not find the agent.
    let ids = dressed
        .0
        .iter()
        .map(|one| one.who.clone())
        .collect::<Vec<_>>();
    assert_eq!(
        ids,
        [Who::Agent(AgentId(2)), Who::Hamlet("home".into())]
    );
    let one = dressed.find(&Who::Agent(AgentId(2))).unwrap();
    assert_eq!(one.home.as_deref(), Some("home"));
    assert_eq!(
        one.outfit.skin.as_deref(),
        Some("agent-skin-sakura@1.0.0")
    );
    assert!(
        dressed
            .find(&Who::Hamlet("home".into()))
            .unwrap()
            .outfit
            .is_bare()
    );
}

/// An app with a wardrobe, a closet and the realm's outfits, signed
/// in to the bazaar, that answers nothing it asks.
fn closet_app() -> App {
    let mut app = App::new();
    app.init_resource::<Wardrobe>()
        .init_resource::<Dressed>()
        .init_resource::<Closet>()
        .init_resource::<AssetDeal>()
        .init_resource::<Outfits>()
        .init_resource::<Outbox>()
        .init_resource::<Stock<Asset>>()
        .insert_resource(Market::new(client::server()));
    app.world_mut().resource_mut::<Market>().token =
        Some("tk".into());
    app
}

#[test]
fn wearing_sends_the_edit_for_the_wearer_and_asks_to_own_it_first() {
    let mut app = closet_app();
    let world = app.world_mut();
    let wave = catalogue().remove(1);
    world
        .resource_mut::<Wardrobe>()
        .owned
        .insert(wave.id.clone(), wave);
    let ada = Who::Agent(AgentId(2));
    wear(
        world,
        &ada,
        Category::Emote,
        Some("agent-emote-wave".into()),
    );
    let sent =
        world.resource_mut::<Outbox>().drain().collect::<Vec<_>>();
    let [
        protocol::ClientMessage::Edit(protocol::Edit::Outfit {
            set,
            wearer,
            ..
        }),
    ] = sent.as_slice()
    else {
        panic!("one edit of an outfit");
    };
    assert_eq!(
        wearer,
        &protocol::Wearer::Agent { agent: AgentId(2) }
    );
    assert_eq!(
        set.emote,
        Some(Some("agent-emote-wave@1.2.0".to_string()))
    );
    assert_eq!((set.skin.clone(), set.mesh.clone()), (None, None));

    // Taking off says so with `null`; an asset not owned, or not for
    // the wearer, sends nothing.
    wear(world, &ada, Category::Emote, None);
    wear(
        world,
        &ada,
        Category::Skin,
        Some("agent-skin-sakura".into()),
    );
    wear(
        world,
        &Who::Hamlet("home".into()),
        Category::Emote,
        Some("agent-emote-wave".into()),
    );
    let sent =
        world.resource_mut::<Outbox>().drain().collect::<Vec<_>>();
    assert_eq!(sent.len(), 1);
    assert!(world.resource::<Wardrobe>().said.is_some());
}

#[test]
fn an_asset_is_owned_once_claimed_or_paid_and_its_file_kept() {
    let mut app = closet_app();
    let world = app.world_mut();
    let wave = catalogue().remove(1);
    let file = file_of(&wave);
    world.resource_mut::<Stock<Asset>>().stock(vec![Asset {
        owned: false,
        ..wave
    }]);
    world
        .resource_mut::<Outfits>()
        .files
        .insert(file, vec![1, 2]);

    // Asked of the server, paid for, and asked after until it is.
    world.resource_mut::<AssetDeal>().0 =
        Some(("agent-emote-wave".into(), Deal::Buying));
    let paid = Checkout {
        owned: false,
        purchase_id: Some("ap_1".into()),
        checkout_url: Some("stripe:pay".into()),
    };
    step(world, "agent-emote-wave", Event::Bought(Ok(paid)));
    let later = now() + PAYMENT_POLL;
    let Some((_, Deal::Paying { purchase, .. })) =
        world.resource::<AssetDeal>().0.clone()
    else {
        panic!("a page to pay on");
    };
    assert_eq!(purchase, "ap_1");
    step(world, "agent-emote-wave", Event::Tick(later));
    step(world, "agent-emote-wave", Event::Paid(Ok(Paying::Paid)));

    let deal = world.resource::<AssetDeal>().0.clone().unwrap().1;
    assert_eq!(deal, Deal::Done("It is yours.".into()));
    assert!(world.resource::<Wardrobe>().owns("agent-emote-wave"));

    // Owned already, it is only had.
    world.resource_mut::<AssetDeal>().0 =
        Some(("agent-emote-wave".into(), Deal::Buying));
    let owned = Refusal::new(Some(409), "conflict", "Owned.".into());
    step(world, "agent-emote-wave", Event::Bought(Err(owned)));
    assert!(matches!(
        world.resource::<AssetDeal>().0,
        Some((_, Deal::Done(_)))
    ));
}

#[test]
fn a_file_worn_comes_in_parts_and_is_put_in_the_realm_whole() {
    let file = "agent-skin-sakura@1.0.0".to_string();
    let bytes = (0..PART as usize * 2 + 10)
        .map(|at| (at % 251) as u8)
        .collect::<Vec<_>>();
    let mut download = closet::Download::of(file.clone());
    let mut parts = 0;
    while !download.took(
        bytes[download.from() as usize..]
            .iter()
            .take(PART as usize)
            .copied()
            .collect(),
    ) {
        parts += 1;
    }
    assert_eq!((parts, download.from()), (2, bytes.len() as u64));
    // A file of whole parts ends with an empty one.
    let mut whole = closet::Download::of(file.clone());
    assert!(!whole.took(vec![0; PART as usize]));
    assert!(whole.took(Vec::new()));

    // The last part puts it in the realm.
    let mut app = closet_app();
    let world = app.world_mut();
    world.resource_mut::<Closet>().download =
        Some(closet::Download::of(file.clone()));
    came(world, file.clone(), 0, Ok(vec![7; 10]));
    assert!(world.resource::<Closet>().download.is_none());
    assert_eq!(world.resource::<Outfits>().files[&file], vec![7; 10]);

    // A part that does not follow is let be; one that fails is
    // missed, and asked for again later.
    let down = Refusal::new(None, "unreachable", "Down.".into());
    world.resource_mut::<Closet>().download =
        Some(closet::Download::of("x@1".into()));
    came(world, "x@1".into(), 9, Ok(vec![1]));
    assert!(world.resource::<Closet>().download.is_some());
    came(world, "x@1".into(), 0, Err(down));
    assert!(world.resource::<Closet>().missed("x@1"));
}

#[test]
fn a_file_viewed_is_unveiled_as_the_bazaar_veils_it() {
    // The vector the bazaar's server checks too.
    let veiled = [
        b"HLV1".as_slice(),
        &(0..16).collect::<Vec<u8>>(),
        &[
            0x47, 0xaa, 0x5e, 0xcf, 0xa9, 0xb9, 0xfd, 0x38, 0xe1,
            0xd0, 0xac, 0xdd, 0xd4, 0x8e,
        ],
    ]
    .concat();
    assert_eq!(
        unveil(&veiled).as_deref(),
        Some(b"Hamlet's looks".as_slice())
    );
    assert_eq!(unveil(&veiled[..19]), None);
    assert_eq!(unveil(b"glTF and the rest of a file"), None);
}
