//! The bazaar's fetches from the network, on the window's Tokio, each
//! remembered by its fetch until its answer comes and is handed to
//! its stall.

use std::time::Duration;

use bevy::app::{App, PreUpdate};
use bevy::ecs::resource::Resource;
use bevy::ecs::schedule::IntoScheduleConfigs;
use bevy::ecs::system::Res;
use bevy::ecs::world::World;
use hamlet_client::Tokio;
use tokio::sync::mpsc::{
    UnboundedReceiver, UnboundedSender, unbounded_channel,
};

use crate::PanelSystems;
use crate::bazaar::{models, skills};

/// The longest a fetch is waited for.
const PATIENCE: Duration = Duration::from_secs(30);

pub(crate) fn plugin(app: &mut App) {
    app.init_resource::<Fetches>().add_systems(
        PreUpdate,
        answered.run_if(waiting).in_set(PanelSystems::Follow),
    );
}

/// The purpose of a fetch.
#[derive(Clone, PartialEq, Debug)]
pub(crate) enum Fetch {
    /// The page of OpenRouter's models from this place on.
    Models(usize),
    /// Who serves the model of this id through OpenRouter.
    Servings(String),
    /// This page of skills.sh's leaderboard.
    Board(u32),
    /// What skills.sh finds for these words.
    Search(String),
    /// The files of this skill.
    Files(skills::SkillId),
}

/// What a fetch brought: the status and the body, or why there was
/// none.
pub(crate) type Fetched = Result<(u16, Vec<u8>), String>;

/// The fetches made and not yet answered, and the way their answers
/// come back to the frame.
#[derive(Resource)]
pub(crate) struct Fetches {
    sent: Vec<Fetch>,
    tx: UnboundedSender<(Fetch, Fetched)>,
    rx: UnboundedReceiver<(Fetch, Fetched)>,
    client: Option<reqwest::Client>,
}

impl Default for Fetches {
    fn default() -> Self {
        let (tx, rx) = unbounded_channel();
        // TLS runs on ring, installed once for the process.
        let _ = rustls::crypto::ring::default_provider()
            .install_default();
        let client = reqwest::Client::builder()
            .timeout(PATIENCE)
            .user_agent(concat!("Hamlet/", env!("CARGO_PKG_VERSION")))
            .build()
            .ok();
        Fetches {
            sent: Vec::new(),
            tx,
            rx,
            client,
        }
    }
}

impl Fetches {
    /// Whether `fetch` was sent and waits for its answer.
    pub fn waiting(&self, fetch: &Fetch) -> bool {
        self.sent.contains(fetch)
    }
}

/// Fetches `url` for `fetch`; false where the window has no runtime
/// to fetch it on.
pub(crate) fn send(
    world: &mut World,
    url: String,
    fetch: Fetch,
) -> bool {
    let Some(tokio) = world.get_resource::<Tokio>().cloned() else {
        return false;
    };
    let mut fetches = world.resource_mut::<Fetches>();
    let Some(client) = fetches.client.clone() else {
        return false;
    };
    let tx = fetches.tx.clone();
    fetches.sent.push(fetch.clone());
    tokio.0.spawn(async move {
        let fetched = async {
            let answer = client.get(url).send().await?;
            let status = answer.status().as_u16();
            Ok::<_, reqwest::Error>((
                status,
                answer.bytes().await?.to_vec(),
            ))
        }
        .await
        .map_err(|why| why.without_url().to_string());
        let _ = tx.send((fetch, fetched));
    });
    true
}

/// The body of an answer read as JSON, or why it cannot be, in words
/// that name `from`.
pub(crate) fn json(
    answer: Fetched,
    from: &str,
) -> Result<serde_json::Value, String> {
    let (status, body) = answer
        .map_err(|why| format!("{from} could not be asked: {why}"))?;
    let value = serde_json::from_slice::<serde_json::Value>(&body)
        .unwrap_or_default();
    match status {
        200..=299 => Ok(value),
        404 => Err(format!("{from} does not have it")),
        _ => Err(format!("{from} answered {status}")),
    }
}

fn waiting(fetches: Res<Fetches>) -> bool {
    !fetches.rx.is_empty()
}

/// Hands each answer of a fetch to the stall that asked.
fn answered(world: &mut World) {
    while let Ok((fetch, answer)) =
        world.resource_mut::<Fetches>().rx.try_recv()
    {
        let mut fetches = world.resource_mut::<Fetches>();
        if let Some(at) =
            fetches.sent.iter().position(|e| *e == fetch)
        {
            fetches.sent.remove(at);
        }
        match fetch {
            Fetch::Models(from) => models::came(world, from, answer),
            Fetch::Servings(id) => models::served(world, id, answer),
            Fetch::Board(page) => skills::board(world, page, answer),
            Fetch::Search(words) => {
                skills::found(world, words, answer);
            }
            Fetch::Files(id) => skills::unrolled(world, id, answer),
        }
    }
}
