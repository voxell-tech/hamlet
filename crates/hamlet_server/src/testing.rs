//! Helpers shared by the unit tests.

use bevy_app::Startup;
use bevy_ecs::message::Message;
use bevy_ecs::schedule::{Schedule, Schedules};
use hamlet_protocol::client::ServerMessage;
use hamlet_store::ids::{Actor, AgentId, ChiefId};
use hamlet_store::{Db, Store};
use hamlet_testing::Scratch;
use tokio::sync::mpsc;

use crate::app::options::Options;
use crate::app::runner::Server;
use crate::clients::connection::{self, Out};
use crate::core::Core;
use crate::realm::change::{Change, Done, run};
use crate::realm::layout::Layout;
use crate::society::hamlet_agents::{
    self, NewAgent, ProfileChoice, Spec,
};
use crate::society::hamlets::{self, Founding};
use crate::society::rejection::Rejection;
use crate::society::{chiefs, hand};

/// A PNG of `width` by `height` pixels.
pub(crate) fn png(width: u32, height: u32) -> Vec<u8> {
    use image::{ExtendedColorType, ImageEncoder};

    let mut out = Vec::new();
    let pixels = image::RgbImage::from_fn(width, height, |x, y| {
        image::Rgb([(x * 7 % 256) as u8, (y * 13 % 256) as u8, 90])
    });
    image::codecs::png::PngEncoder::new(&mut out)
        .write_image(
            pixels.as_raw(),
            width,
            height,
            ExtendedColorType::Rgb8,
        )
        .unwrap();
    out
}

/// A server on a scratch realm, opened as its first update opens one
/// but with no runtime started, and one welcomed client. Made and
/// used inside a Tokio runtime, as the server runs in one.
pub(crate) struct Served {
    pub server: Server,
    /// What the client is sent.
    sent: mpsc::Receiver<Out>,
    _dir: Scratch,
}

impl Served {
    pub fn new() -> Self {
        let dir = Scratch::new("server-served");
        let mut app = crate::create_app(Options {
            home: dir.join("realm"),
            port: 0,
            listen: None,
            advertise: Vec::new(),
            faux: Some(dir.join("faux.json")),
        });
        // `Startup` starts the runtimes, which run pi.
        app.world_mut()
            .resource_mut::<Schedules>()
            .insert(Schedule::new(Startup));
        let mut server = Server::start(app).unwrap();
        let (mut client, sent) = connection::open(1);
        client.welcomed = true;
        client.level = crate::society::devices::Level::Full;
        server.app.world_mut().spawn(client);
        Self {
            server,
            sent,
            _dir: dir,
        }
    }

    pub fn core(&mut self) -> Core<'_, '_> {
        self.server.core().unwrap()
    }

    /// Keeps and follows what the test changed through
    /// [`Self::core`], as an input's changes are.
    pub fn settle(&mut self) {
        self.server.settle().unwrap();
    }

    /// Runs the input that brings `message`, with what the test
    /// changed through [`Self::core`] in it.
    pub fn run(&mut self, message: impl Message) {
        self.server.app.world_mut().write_message(message);
        self.settle();
    }

    /// What the client was sent since this was last asked.
    pub fn sent(&mut self) -> Vec<ServerMessage> {
        let (sent, closed) = self.sent_and_closed();
        assert!(
            closed.is_empty(),
            "the client was closed: {closed:?}"
        );
        sent
    }

    /// What the client was sent since this was last asked, and the
    /// codes it was closed with.
    pub fn sent_and_closed(
        &mut self,
    ) -> (Vec<ServerMessage>, Vec<u16>) {
        let (mut sent, mut closed) = (Vec::new(), Vec::new());
        while let Ok(out) = self.sent.try_recv() {
            match out {
                Out::Message(text) => {
                    sent.push(serde_json::from_str(&text).unwrap());
                }
                Out::Close(code) => closed.push(code),
            }
        }
        (sent, closed)
    }
}

/// A new realm with its first chief and its Hand.
pub(crate) struct Realm {
    dir: Scratch,
    pub store: Store,
    pub chief: ChiefId,
    pub hand: AgentId,
    pub at: i64,
}

impl Realm {
    pub fn new() -> Self {
        let dir = Scratch::new("server-realm");
        let mut store =
            Store::create(&dir.join("realm.sqlite"), "realm-test", 1)
                .unwrap();
        let db = store.connection();
        let chief = chiefs::ensure(db, "chief", 1).unwrap();
        let mut cx = Change::new(db, 1, Actor::Realm);
        let hand = hand::make(&mut cx, "The Hand.").unwrap();
        Self {
            dir,
            store,
            chief,
            hand,
            at: 1,
        }
    }

    pub fn db(&mut self) -> &mut Db {
        self.store.connection()
    }

    /// The realm's folder, which its database is in.
    pub fn layout(&self) -> Layout {
        Layout::new(&self.dir)
    }

    /// Runs the jobs kept so far.
    pub fn work(&mut self) {
        let layout = self.layout();
        let at = self.at;
        let writing =
            crate::knowledge::worker::RepositoryWriteLock::default();
        crate::knowledge::run::due(self.db(), &layout, &writing, at)
            .unwrap();
        let left =
            hamlet_store::job::due(self.db(), i64::MAX).unwrap();
        assert!(left.is_empty(), "jobs failed: {left:?}");
    }

    /// Makes `make` by `actor` a moment after the last change, as one
    /// committed transaction.
    pub fn by<T>(
        &mut self,
        actor: Actor,
        make: impl FnOnce(&mut Change<'_>) -> Done<T>,
    ) -> Result<T, Rejection> {
        self.at += 1000;
        let at = self.at;
        let mut tx = self.store.immediate().unwrap();
        let (made, _) = run(&mut tx, at, actor, make).unwrap();
        tx.commit().unwrap();
        made
    }

    /// Makes `make` as the chief.
    pub fn chief<T>(
        &mut self,
        make: impl FnOnce(&mut Change<'_>) -> Done<T>,
    ) -> Result<T, Rejection> {
        let chief = Actor::Chief(self.chief);
        self.by(chief, make)
    }

    /// Founds a hamlet named `name` under a new lead named `lead`;
    /// the lead's `hamlet` is its id.
    pub fn found(&mut self, name: &str, lead: &str) -> NewAgent {
        let chief = self.chief;
        let (name, lead) = (name.to_owned(), lead.to_owned());
        self.chief(|cx| {
            hamlets::found(
                cx,
                Founding {
                    name,
                    chief,
                    lead: ProfileChoice::Blank {
                        name: lead,
                        character: "Careful.".into(),
                    },
                    purpose: "Build it".into(),
                },
            )
        })
        .unwrap()
    }

    /// Adds a blank agent named `name` under `parent`, in its hamlet.
    pub fn add_agent(
        &mut self,
        parent: &NewAgent,
        name: &str,
    ) -> NewAgent {
        let owner = self.chief;
        let name = name.to_owned();
        self.chief(|cx| {
            hamlet_agents::add(
                cx,
                Spec {
                    hamlet: parent.hamlet.clone(),
                    parent: Some(parent.agent),
                    profile: ProfileChoice::Blank {
                        name,
                        character: String::new(),
                    },
                    purpose: "Help".into(),
                    reason: String::new(),
                    owner,
                },
            )
        })
        .unwrap()
    }
}
