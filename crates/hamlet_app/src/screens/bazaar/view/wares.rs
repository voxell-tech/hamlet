//! The bazaar's own listings drawn as the samples are: a listing's
//! row, and its page with its cover under its head, the way it is
//! had, what it holds, its details and what owners say.

use bevy::ecs::world::World;
use bevy_fynix::tokens::Tone;
use bevy_fynix::views::label;
use bevy_fynix::{ViewExt, derived, keyed};
use hamlet_ui::styles::{bare, note};
use hamlet_ui::{AnyView, markdown};

use super::covers::cover;
use super::desk::Desk;
use super::parts::{
    Line, fact, nothing, page_head, rows, section, sections, told,
    top,
};
use super::shelf::{Shown, browse};
use super::trade;
use super::words::count;
use crate::bazaar::listings::{Agents, Hamlets, Sells, Tools, Wares};
use crate::bazaar::market::lot::{
    AgentMeta, Kind, Lot, Meta, Said, Stage, price_words,
};
use crate::bazaar::market::{self, Market};
use crate::bazaar::show;
use crate::roll::moved;

/// The most reviews a page shows.
const REVIEWS_SHOWN: usize = 5;

/// What a listing of `K` shows that others do not.
pub(crate) trait Shows: Sells {
    /// The dim line of its row under what it is for.
    fn row_meta(lot: &Lot) -> String {
        format!("{}, by {}", rating(lot), lot.seller.shown())
    }

    /// The parts of its page of what it holds.
    fn inside(lot: &Lot) -> Vec<AnyView>;

    /// Its details past those every listing has.
    fn facts(_lot: &Lot) -> Vec<AnyView> {
        Vec::new()
    }
}

impl<K: Shows> Shown for Wares<K> {
    const BACK: &'static str = K::BACK;
    const ABOUT: &'static str = K::ABOUT;
    const NOUN: &'static str = K::NOUN;
    const FIND: &'static str = K::FIND;
    const FROM: Option<&'static str> = Some("the bazaar");

    fn notice() -> AnyView {
        trade::selling(K::KIND)
    }

    fn again(world: &mut World) {
        market::ask_shelves(world);
    }

    fn foot() -> AnyView {
        trade::account("to buy, and to sell what you made.")
    }

    fn title(&self) -> String {
        self.0.title.clone()
    }

    fn row(&self) -> Line {
        let lot = &self.0;
        Line {
            name: lot.title.clone(),
            price: price(lot.price_cents),
            purpose: lot.summary.clone(),
            meta: K::row_meta(lot),
            mark: Some(trade::mark(lot.id.clone())),
        }
    }

    fn page(&self) -> AnyView {
        let lot = &self.0;
        let head = page_head(
            &lot.title,
            note(lot.summary.clone()).boxed(),
            format!(
                "{}, {} own it, by {}",
                rating(lot),
                count(lot.owners.into()),
                lot.seller.shown()
            ),
            Some(trade::mark(lot.id.clone())),
        );
        let mut first = vec![head];
        first.extend(
            lot.cover_url.as_ref().map(|url| cover(url.clone())),
        );
        first.push(trade::deal(
            lot.kind,
            lot.id.clone(),
            lot.price_cents,
            lot.seller.shown().to_string(),
        ));
        let mut parts = vec![top(first)];
        if !lot.description.trim().is_empty() {
            parts.push(section(
                "About",
                markdown::fixed(&lot.description, Tone::Body).boxed(),
            ));
        }
        parts.extend(K::inside(lot));
        parts.push(section("Details", details::<K>(lot)));
        parts.push(reviews(lot.id.clone()));
        parts.push(trade::report(lot.id.clone()));
        sections(parts)
    }

    fn opened(world: &mut World, id: &String) {
        if world.resource::<Market>().reach == market::Reach::Reached
        {
            market::ask_detail(world, id);
        }
    }
}

impl Shows for Agents {
    fn inside(lot: &Lot) -> Vec<AnyView> {
        let Some(Meta::Agent(agent)) = lot.meta() else {
            return Vec::new();
        };
        match agent.character.trim() {
            "" => Vec::new(),
            character => vec![section(
                "How it works",
                markdown::fixed(character, Tone::Body).boxed(),
            )],
        }
    }

    fn facts(lot: &Lot) -> Vec<AnyView> {
        let Some(Meta::Agent(agent)) = lot.meta() else {
            return Vec::new();
        };
        let mut facts = Vec::new();
        if let Some(model) = &agent.model {
            facts.push(fact("Model", model.clone()));
        }
        if !agent.skills.is_empty() {
            facts.push(fact("Skills", agent.skills.join(", ")));
        }
        if agent.notes {
            facts.push(told(
                fact("Notes", "Included"),
                "It comes with the notes its maker's agent kept.",
            ));
        }
        facts
    }
}

impl Shows for Tools {
    fn row_meta(lot: &Lot) -> String {
        format!(
            "{}, {} installs",
            rating(lot),
            count(lot.owners.into())
        )
    }

    fn inside(lot: &Lot) -> Vec<AnyView> {
        let Some(Meta::Tools(held)) = lot.meta() else {
            return Vec::new();
        };
        if held.tools.is_empty() {
            return Vec::new();
        }
        let adds = held
            .tools
            .iter()
            .map(|tool| {
                told(
                    fact(tool.name.clone(), "Tool"),
                    tool.description.clone(),
                )
            })
            .collect();
        let mut asks = Vec::<&str>::new();
        for asked in
            held.tools.iter().flat_map(|tool| &tool.permissions)
        {
            if !asks.contains(&asked.as_str()) {
                asks.push(asked);
            }
        }
        let mut parts = vec![section("What it adds", rows(adds))];
        if !asks.is_empty() {
            parts.push(section(
                "What it may do",
                rows(asks.into_iter().map(permission).collect()),
            ));
        }
        parts
    }
}

impl Shows for Hamlets {
    fn row_meta(lot: &Lot) -> String {
        let Some(Meta::Hamlet(hamlet)) = lot.meta() else {
            return format!(
                "{}, by {}",
                rating(lot),
                lot.seller.shown()
            );
        };
        let agents = match hamlet.agents.len() {
            0 => format!("1 agent, {}", rating(lot)),
            more => format!("{} agents, {}", more + 1, rating(lot)),
        };
        match hamlet.kind.trim() {
            "" => agents,
            kind => format!("{kind}, {agents}"),
        }
    }

    fn inside(lot: &Lot) -> Vec<AnyView> {
        let Some(Meta::Hamlet(hamlet)) = lot.meta() else {
            return Vec::new();
        };
        let settler = |agent: &AgentMeta, lead: bool| {
            let role = if lead { "Lead" } else { "" };
            told(
                fact(agent.name.clone(), role),
                agent.purpose.clone(),
            )
        };
        let mut team = vec![settler(&hamlet.lead, true)];
        team.extend(
            hamlet.agents.iter().map(|agent| settler(agent, false)),
        );
        let mut parts = Vec::new();
        if !hamlet.purpose.trim().is_empty() {
            parts.push(section(
                "What it is for",
                markdown::fixed(&hamlet.purpose, Tone::Body).boxed(),
            ));
        }
        parts.push(section("Comes with", rows(team)));
        parts
    }
}

/// The details of `lot`, a fact a line: what is told of it as a
/// listing of `K`, its tags, its newest version, the bazaar's checks
/// of it and when it changed.
fn details<K: Shows>(lot: &Lot) -> AnyView {
    let mut all = K::facts(lot);
    if !lot.tags.is_empty() {
        all.push(fact("Tags", lot.tags.join(", ")));
    }
    if let Some(latest) = &lot.latest {
        all.push(fact("Version", latest.version.clone()));
        all.push(fact(
            "Files",
            format!(
                "{} files, {} KB",
                latest.files,
                latest.size.div_ceil(1024)
            ),
        ));
        if let Some(at) = &latest.published_at {
            all.push(fact("Published", day(at)));
        }
        all.push(fact("Checks", checks(latest.stage)));
    }
    all.push(fact("Updated", lot.updated()));
    rows(all)
}

/// The day of an ISO 8601 time, as `YYYY-MM-DD`.
fn day(time: &str) -> &str {
    time.get(..10).unwrap_or(time)
}

/// What the bazaar's checks of a version said, in a few words.
fn checks(stage: Stage) -> &'static str {
    match stage {
        Stage::Verified => "Passed the bazaar's checks",
        Stage::Checking => "Being checked",
        Stage::Rejected => "Failed the bazaar's checks",
        Stage::Draft | Stage::Unverified => "Not checked",
    }
}

/// Opens the page of `lot` at its stall, from wherever the panel is.
pub(crate) fn open_lot(world: &mut World, lot: &Lot) {
    match lot.kind {
        Kind::Agent => open::<Agents>(world, lot),
        Kind::Tools => open::<Tools>(world, lot),
        Kind::Hamlet => open::<Hamlets>(world, lot),
    }
}

fn open<K: Shows>(world: &mut World, lot: &Lot) {
    world.resource_mut::<Desk>().page = None;
    show(world, market::stall_of(lot.kind));
    let id = lot.id.clone();
    browse::<Wares<K>>(world, |shelf| shelf.open = Some(id.clone()));
    <Wares<K> as Shown>::opened(world, &lot.id);
}

/// A price in a few words.
pub(crate) fn price(cents: u32) -> String {
    match cents {
        0 => "Free".into(),
        cents => format!("{} once", price_words(cents)),
    }
}

/// Stars out of five and the reviews they come from.
fn rating(lot: &Lot) -> String {
    match lot.reviews {
        0 => "No reviews yet".into(),
        reviews => format!(
            "{:.1} from {} reviews",
            lot.stars,
            count(reviews.into())
        ),
    }
}

/// What a tool asks to be let do, as the samples say it; what could
/// change what is the chief's in red.
fn permission(asks: &str) -> AnyView {
    let (words, grave) = match asks {
        "run_program" => ("Runs a program on this computer", true),
        "network" => ("Reaches the network", false),
        "read_files" => ("Reads files", false),
        "write_files" => ("Writes files", true),
        other => (other, false),
    };
    let tone = if grave { Tone::Critical } else { Tone::Body };
    label(words.to_string()).size(13.0).tone(tone).boxed()
}

/// What owners said of the listing `id`, once its page has asked.
fn reviews(id: String) -> AnyView {
    let said = derived(move |world: &World| {
        world
            .resource::<Market>()
            .details
            .get(&id)
            .map(|detail| detail.reviews.clone())
            .unwrap_or_default()
    })
    .when(moved::<Market>());
    keyed(said, |said: &Vec<Said>| {
        if said.is_empty() {
            return nothing();
        }
        let all = said
            .iter()
            .take(REVIEWS_SHOWN)
            .map(|said| {
                told(
                    label(format!("\"{}\"", said.words))
                        .size(13.0)
                        .boxed(),
                    format!(
                        "{} of 5, from {}, {}",
                        said.stars,
                        said.by
                            .username
                            .as_deref()
                            .unwrap_or("Unnamed"),
                        day(&said.at)
                    ),
                )
            })
            .collect::<Vec<_>>();
        section("What owners say", rows(all))
    })
    .within(bare())
    .boxed()
}
