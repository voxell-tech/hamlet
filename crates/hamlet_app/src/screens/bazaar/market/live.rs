//! The bazaar end to end against a local bazaar server, driven as the
//! window drives it, with the home's server played by hand: two
//! accounts, the vault, the seller terms, an agent sold, published
//! unverified, bought, downloaded and reported, and the official
//! assets, a free one and a paid one. Nothing is paid out: payouts
//! and verifying a version need Stripe.
//!
//! The bazaar's server is a separate service. Start it locally with
//! its official assets published and its log written to a file, then
//! name its checkout, where the test makes an account old enough to
//! sell, and the log, where it reads the codes emailed:
//! `HAMLET_SERVER_DIR=<checkout> HAMLET_E2E_LOG=<server.log> cargo
//! test -p hamlet_app --lib live -- --ignored`
//! The server is `HAMLET_BAZAAR_URL`, or `http://localhost:8787`.
//! Without `HAMLET_SERVER_DIR` the test says so and passes.

use std::path::PathBuf;
use std::time::{Duration, Instant};

use base64::Engine;
use base64::engine::general_purpose::STANDARD;
use bevy::app::App;
use bevy::ecs::world::World;
use hamlet_client::messages::Response;
use hamlet_client::outbox::Outbox;
use hamlet_client::realm::{HamletId, Providers};
use hamlet_client::{Tokio, ViewFolder};
use hamlet_protocol::client as protocol;
use hamlet_protocol::vault::DataKey;

use super::lot::{Draft, Kind, Stage};
use super::sell::Step;
use super::*;
use crate::bazaar::listings::{Agents, Hamlets, Tools, Wares};
use crate::bazaar::shelf::Stock;

/// The longest anything is waited for.
const PATIENCE: Duration = Duration::from_secs(90);

const PASSWORD: &str = "a long password";

/// The OpenRouter key the first home has.
const KEY: &str = "sk-or-v1-e2e";

#[test]
#[ignore = "needs the bazaar's server on localhost:8787"]
#[expect(clippy::print_stderr, reason = "it says why it is skipped")]
fn the_bazaar_works_end_to_end_against_a_local_server() {
    if server_checkout().is_none() {
        eprintln!(
            "skipped: set HAMLET_SERVER_DIR to the bazaar server's \
             checkout to run this test"
        );
        return;
    }
    let runtime = tokio::runtime::Runtime::new().unwrap();
    let run = now();
    let seller_email = format!("seller-{run}@e2e.example.com");
    let buyer_email = format!("buyer-{run}@e2e.example.com");

    // A seller makes an account, and their home seals its OpenRouter
    // key into the vault.
    let mut seller = chief(&runtime, "seller", true);
    make_account(&mut seller, &seller_email, &format!("s{run}"));
    let data = data_key(&seller);
    let sealed = play_home_sealing(&mut seller);
    assert_eq!(data.unseal(&sealed).unwrap(), KEY);
    pump(&mut seller, "the key in the vault", |world| {
        vault_keeps_key(&runtime, world)
    });
    log_out(&mut seller);
    log_in(&mut seller, &seller_email);

    // On another machine with no key, the vault opens with the
    // password and the home is handed the key, unsealed as it does.
    let mut other = chief(&runtime, "other", false);
    log_in(&mut other, &seller_email);
    let unseal = outgoing(&mut other, |message| match message {
        protocol::ClientMessage::Login(protocol::Login::Unseal {
            unseal,
            ..
        }) => Some(unseal),
        _ => None,
    });
    let opened = DataKey::from_base64(&unseal.data_key).unwrap();
    assert_eq!(opened.unseal(&unseal.sealed).unwrap(), KEY);
    // The window's next run signs in with the session it kept.
    let mut again = chief(&runtime, "other", false);
    session::restore(again.world_mut());
    assert!(again.world().resource::<Market>().signed_in());
    assert!(again.world().resource::<Market>().data_key.is_some());

    // The seller agrees to the seller terms.
    read_terms(seller.world_mut());
    pump(&mut seller, "the seller terms", |world| {
        world.resource::<Market>().terms.is_some()
    });
    agree(seller.world_mut());
    pump(&mut seller, "the terms agreed to", |world| {
        world
            .resource::<Market>()
            .me
            .as_ref()
            .is_some_and(|me| me.has_terms)
    });

    // Too new an account cannot sell, and is told from when it can.
    let title = format!("Clock {run}");
    sell_agent(&mut seller, &title, "Tells the time.", None);
    let Step::Failed(why) = finished_sale(&mut seller) else {
        panic!("a new account sold");
    };
    assert!(why.contains("7 days old") && why.contains("sell from"));
    let id = mine(&mut seller, &title).listing.id;

    // Made long ago, it sends the draft kept and is on the shelves,
    // published unverified.
    backdate(&seller_email);
    sell_agent(&mut seller, &title, "Tells the time.", Some(&id));
    let done = finished_sale(&mut seller);
    assert!(
        matches!(done, Step::Done(_, Status::Listed)),
        "{done:?}"
    );
    account::ask_mine(seller.world_mut());
    pump(&mut seller, "the listing on the shelves", |world| {
        world
            .resource::<Market>()
            .sold(&id)
            .is_some_and(|sold| sold.listing.status == Status::Listed)
    });
    let sold = mine(&mut seller, &title);
    assert_eq!(sold.versions[0].stage, Stage::Unverified);
    let version = sold.versions[0].version.clone();
    assert!(sold.check.is_some_and(|check| !check.has_failed()));

    // Nobody can be asked to look again at a version no check
    // rejected.
    let token = seller.world().resource::<Market>().token().unwrap();
    let refused = runtime
        .block_on(client::ask_human(&token, &id, &version))
        .unwrap_err();
    assert_eq!(refused.status, Some(409));

    // A buyer gets the free listing, downloads it and has it set up,
    // then reports it.
    let mut buyer = chief(&runtime, "buyer", false);
    make_account(&mut buyer, &buyer_email, &format!("b{run}"));
    pump_shelves(&mut buyer, &id);
    let version = buyer
        .world()
        .resource::<Market>()
        .lot(&id)
        .and_then(|lot| lot.latest.clone())
        .expect("the listing's newest version");
    buyer.world_mut().spawn(HamletId("home".into()));
    buy(buyer.world_mut(), &id);
    pump(&mut buyer, "the package", |world| {
        match &world.resource::<Dealing>().deal {
            Some((_, Deal::Settling)) => true,
            Some((_, Deal::Failed(why))) => {
                panic!("the deal failed: {why}")
            }
            _ => false,
        }
    });
    let settle = outgoing(&mut buyer, |message| match message {
        protocol::ClientMessage::Settle(settle) => Some(settle),
        _ => None,
    });
    assert_eq!(settle.listing, id);
    assert_eq!(settle.size, version.size);
    deal::heard(
        buyer.world_mut(),
        &Response {
            to: settle.id.clone(),
            message: protocol::ServerMessage::Reply(
                protocol::Reply {
                    kind: protocol::ReplyKind::Notice,
                    text: "clock moved into home.".into(),
                    to: settle.id,
                    upload: None,
                    image: None,
                    images: Vec::new(),
                    file: None,
                    files: Vec::new(),
                },
            ),
        },
    );
    assert_eq!(
        buyer
            .world()
            .resource::<Dealing>()
            .deal
            .as_ref()
            .map(|(_, deal)| deal),
        Some(&Deal::Done("clock moved into home.".into()))
    );
    pump(&mut buyer, "the library", |world| {
        world.resource::<Market>().is_owned(&id)
    });
    write_report(buyer.world_mut(), Some(&id));
    buyer.world_mut().resource_mut::<Reporting>().reason =
        "It tells the wrong time.".into();
    report(buyer.world_mut());
    pump(&mut buyer, "the report", |world| {
        world.resource::<Reporting>().said.is_some()
    });
    let said =
        buyer.world().resource::<Reporting>().said.clone().unwrap();
    assert!(!said.2, "{}", said.1);

    // The buyer gets a free asset, and Stripe's page for a paid one.
    let token = buyer.world().resource::<Market>().token().unwrap();
    let free = runtime
        .block_on(assets::buy_asset(&token, "agent-emote-wave"))
        .unwrap();
    assert!(free.owned);
    let paid = runtime
        .block_on(assets::buy_asset(&token, "agent-emote-bow"))
        .unwrap();
    assert!(paid.checkout_url.is_some_and(|url| {
        url.starts_with("https://checkout.stripe.com")
    }));
}

/// A window of its own, its calls made on `runtime`, whose home has
/// an OpenRouter key when `keyed`.
fn chief(
    runtime: &tokio::runtime::Runtime,
    name: &str,
    keyed: bool,
) -> App {
    let mut app = App::new();
    app.add_plugins((
        account::plugin,
        deal::plugin,
        sell::plugin,
        vault::plugin,
        check::plugin,
    ))
    .init_resource::<Calls>()
    .init_resource::<Outbox>()
    .init_resource::<Stock<Wares<Agents>>>()
    .init_resource::<Stock<Wares<Tools>>>()
    .init_resource::<Stock<Wares<Hamlets>>>()
    .insert_resource(Market::new(client::server()))
    .insert_resource(Tokio(runtime.handle().clone()))
    .insert_resource(ViewFolder(
        PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("../../target/bazaar-e2e")
            .join(name),
    ));
    let mut providers = Providers::default();
    providers.0.push(protocol::ProviderView {
        configured: keyed,
        id: "openrouter".into(),
        label: String::new(),
        limits: None,
        methods: Vec::new(),
        name: "OpenRouter".into(),
    });
    app.insert_resource(providers);
    app
}

/// Takes in the answers that came until `done` holds of the window.
fn pump(app: &mut App, what: &str, done: impl Fn(&World) -> bool) {
    let start = Instant::now();
    loop {
        hear(app.world_mut());
        if done(app.world()) {
            return;
        }
        assert!(start.elapsed() < PATIENCE, "no {what} came");
        std::thread::sleep(Duration::from_millis(50));
    }
}

/// Makes the account, verifies its email with the code the server
/// logged, and waits for the sign-in, the vault and the account.
fn make_account(app: &mut App, email: &str, username: &str) {
    let world = app.world_mut();
    go(world, Sheet::SignUp);
    let mut entry = world.resource_mut::<Entry>();
    entry.email = email.into();
    entry.username = username.into();
    entry.password = PASSWORD.into();
    entry.again = PASSWORD.into();
    sign_up(world);
    pump(app, "the code's sheet", |world| {
        world.resource::<Entry>().sheet == Some(Sheet::Code)
    });
    let code = code_for(email);
    app.world_mut().resource_mut::<Entry>().code = code;
    verify(app.world_mut());
    signed_in(app);
}

fn log_in(app: &mut App, email: &str) {
    let world = app.world_mut();
    go(world, Sheet::SignIn);
    let mut entry = world.resource_mut::<Entry>();
    entry.email = email.into();
    entry.password = PASSWORD.into();
    sign_in(world);
    signed_in(app);
}

fn log_out(app: &mut App) {
    sign_out(app.world_mut());
    assert!(!app.world().resource::<Market>().signed_in());
}

/// Waits for the sign-in, the vault and the account.
fn signed_in(app: &mut App) {
    pump(app, "sign-in and vault", |world| {
        world.resource::<Market>().data_key.is_some()
    });
    pump(app, "the account", |world| {
        world.resource::<Market>().me.is_some()
    });
}

fn data_key(app: &App) -> DataKey {
    app.world().resource::<Market>().data_key.clone().unwrap()
}

/// Whether the vault of the one signed in keeps the home's key.
fn vault_keeps_key(
    runtime: &tokio::runtime::Runtime,
    world: &World,
) -> bool {
    let token = world.resource::<Market>().token().unwrap();
    let url = format!("{}/v1/me/vault", client::server());
    let heard = runtime.block_on(async {
        let request = client::http()?.get(url).bearer_auth(token);
        client::exchange(request).await
    });
    heard
        .ok()
        .and_then(|heard| {
            serde_json::from_slice::<serde_json::Value>(&heard.body)
                .ok()
        })
        .is_some_and(|vault| vault["openrouterKey"].is_string())
}

/// The 6-digit code the dev server last logged for `email`.
fn code_for(email: &str) -> String {
    let log = std::env::var("HAMLET_E2E_LOG")
        .expect("HAMLET_E2E_LOG names the dev server's log");
    let start = Instant::now();
    loop {
        let text = std::fs::read_to_string(&log).unwrap_or_default();
        let code = text
            .lines()
            .filter(|line| {
                line.contains(&format!("to={email} "))
                    && line.contains("kind=sign-up-code")
            })
            .filter_map(|line| line.split("code=").nth(1))
            .map(|code| {
                code.trim().chars().take(6).collect::<String>()
            })
            .next_back();
        if let Some(code) = code {
            return code;
        }
        assert!(start.elapsed() < PATIENCE, "no code for {email}");
        std::thread::sleep(Duration::from_millis(200));
    }
}

/// The first request the window queued for its home that `pick`
/// takes.
fn outgoing<T>(
    app: &mut App,
    pick: impl Fn(protocol::ClientMessage) -> Option<T>,
) -> T {
    let mut outbox = app.world_mut().resource_mut::<Outbox>();
    outbox
        .drain()
        .collect::<Vec<_>>()
        .into_iter()
        .find_map(pick)
        .expect("the window asked its home nothing of the kind")
}

/// Seals the home's key with the data key the window hands it, as
/// the home does, and answers; the sealed key the vault keeps.
fn play_home_sealing(app: &mut App) -> String {
    let (id, data_key) = outgoing(app, |message| match message {
        protocol::ClientMessage::Read(protocol::Read::Sealed {
            id,
            data_key,
        }) => Some((id, data_key)),
        _ => None,
    });
    let sealed = DataKey::from_base64(&data_key).unwrap().seal(KEY);
    vault::heard(
        app.world_mut(),
        &Response {
            to: id.clone(),
            message: protocol::ServerMessage::Read(
                protocol::ReadResult::Sealed {
                    sealed: Some(sealed.clone()),
                    to: id,
                },
            ),
        },
    );
    sealed
}

/// Puts an agent up for sale, free, packed as the home packs it,
/// about `about`: as a new listing, or the listing `id` sent again.
fn sell_agent(
    app: &mut App,
    title: &str,
    about: &str,
    id: Option<&str>,
) {
    let offer = Offer {
        id: id.map(str::to_string),
        draft: Draft {
            kind: Kind::Agent,
            title: title.into(),
            description: about.into(),
            ..Draft::default()
        },
        wares: id.is_none().then_some(protocol::Packing::Agent {
            agent: protocol::AgentId(1),
            notes: false,
        }),
        version: "1.0.0".into(),
        cover: None,
        publish: true,
    };
    sell(app.world_mut(), offer);
    if id.is_some() {
        return;
    }
    let request = outgoing(app, |message| match message {
        protocol::ClientMessage::Read(protocol::Read::Package {
            id,
            ..
        }) => Some(id),
        _ => None,
    });
    let package = serde_json::to_vec(&serde_json::json!({
        "format": 1, "kind": "agent", "agent": {
            "name": "clock", "purpose": about, "model": null,
            "files": [{
                "path": "CHARACTER.md",
                "data": STANDARD.encode(format!("# {title}\n{about}\n")),
            }],
        },
    }))
    .unwrap();
    sell::heard(
        app.world_mut(),
        &Response {
            to: request.clone(),
            message: protocol::ServerMessage::Read(
                protocol::ReadResult::Package {
                    package: protocol::PackagePart {
                        data: STANDARD.encode(&package),
                        offset: 0,
                        size: package.len() as u64,
                    },
                    to: request,
                },
            ),
        },
    );
}

/// How the sale going on ended.
fn finished_sale(app: &mut App) -> Step {
    pump(app, "the end of the sale", |world| {
        world
            .resource::<Selling>()
            .0
            .as_ref()
            .is_some_and(|sale| !sale.step.is_going())
    });
    app.world().resource::<Selling>().0.clone().unwrap().step
}

/// The chief's listing of `title`, as the server says now.
fn mine(app: &mut App, title: &str) -> Sold {
    account::ask_mine(app.world_mut());
    pump(app, "the chief's listing", |world| {
        world
            .resource::<Market>()
            .mine
            .iter()
            .any(|sold| sold.listing.title == title)
    });
    app.world()
        .resource::<Market>()
        .mine
        .iter()
        .find(|sold| sold.listing.title == title)
        .cloned()
        .unwrap()
}

/// Asks for the shelves until they came.
fn pump_shelves(app: &mut App, id: &str) {
    ask_shelves(app.world_mut());
    pump(app, "the shelves", |world| {
        let market = world.resource::<Market>();
        market.reach == Reach::Reached && !market.asking
    });
    assert!(
        app.world()
            .resource::<Market>()
            .lots
            .iter()
            .any(|lot| lot.id == id),
        "{id} is not on the shelves"
    );
}

/// The bazaar server's checkout, from `HAMLET_SERVER_DIR`.
fn server_checkout() -> Option<PathBuf> {
    std::env::var_os("HAMLET_SERVER_DIR").map(PathBuf::from)
}

/// Makes the account of `email` old enough to sell, in the local
/// database.
fn backdate(email: &str) {
    let server = server_checkout()
        .expect("HAMLET_SERVER_DIR names the checkout");
    let sql = format!(
        "UPDATE User SET createdAt = \
         '2020-01-01T00:00:00.000+00:00' WHERE email = '{email}'"
    );
    let done = std::process::Command::new("pnpm")
        .args(["exec", "wrangler", "d1", "execute", "DB", "--local"])
        .args(["--command", &sql])
        .current_dir(server)
        .output()
        .unwrap();
    assert!(
        done.status.success(),
        "{}",
        String::from_utf8_lossy(&done.stderr)
    );
}
