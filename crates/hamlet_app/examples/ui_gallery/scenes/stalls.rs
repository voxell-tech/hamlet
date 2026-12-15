//! The Agent Bazaar's stalls, each at its tab of the bazaar's panel,
//! with buttons pressed by their words to open a page. OpenRouter's
//! and skills.sh's answers, and the bazaar's server's, are given by
//! hand, so nothing is asked of the network.

use bevy::app::{App, PostStartup, Update};
use bevy::ecs::entity::Entity;
use bevy::ecs::hierarchy::ChildOf;
use bevy::ecs::query::With;
use bevy::ecs::schedule::IntoScheduleConfigs;
use bevy::ecs::system::{Commands, Local, Query, Res};
use bevy::ecs::world::World;
use bevy::ui::widget::Text;
use bevy::ui_widgets::{Activate, Button};
use hamlet_app::bazaar::{
    Dealt, Offered, Staged, StagedLot, Stall, StallShown, offer,
    stage, stage_outfits,
};
use hamlet_client::realm::{Providers, Skills};
use hamlet_protocol::client as protocol;
use serde_json::json;

use super::dock::seed_dock;
use super::{Scene, Trade};

/// The updates between one press and the next.
const BETWEEN: u32 = 40;

pub(super) fn plugin(app: &mut App) {
    app.add_systems(PostStartup, at_the_stall.after(seed_dock))
        .add_systems(Update, press);
}

/// The bazaar at the stall of the scene, its stalls stocked as if
/// OpenRouter and skills.sh had just answered.
fn at_the_stall(world: &mut World) {
    let (stall, trade) = match *world.resource::<Scene>() {
        Scene::Stall(stall, _) => (stall, None),
        Scene::Market(stall, trade, _) => (stall, Some(trade)),
        _ => return,
    };
    world.insert_resource(StallShown(stall));
    world.resource_mut::<Providers>().0.push(
        protocol::ProviderView {
            configured: true,
            id: "openrouter".into(),
            label: "Sign in with OpenRouter".into(),
            limits: None,
            methods: Vec::new(),
            name: "OpenRouter".into(),
        },
    );
    world.resource_mut::<Skills>().0.push(protocol::Skill {
        name: "frontend-design".into(),
        description: "Distinctive interfaces.".into(),
    });
    offer(world, offered());
    if let Some(trade) = trade {
        stage(world, market(trade));
    }
    // After the market, so that the chief signed in is the one that
    // owns them.
    if stall == Stall::Outfits {
        stage_outfits(
            world,
            &outfits(),
            &["agent-emote-wave".into()],
        );
    }
}

/// What OpenRouter and skills.sh answer in the scenes.
fn offered() -> Offered {
    let model = |id: &str, name: &str, input: &str, context: u64| {
        json!({"id": id, "name": name, "created": 1_790_000_000u64,
            "description": "Its maker's most capable model, for agents \
                that plan, call tools and read pictures.\n\nMore of it.",
            "context_length": context,
            "architecture": {"input_modalities": ["text", "image"]},
            "pricing": {"prompt": input, "completion": "0.000015"},
            "supported_parameters": ["tools", "reasoning"],
            "benchmarks": {"artificial_analysis":
                {"intelligence_index": 62.0}}})
    };
    let skill =
        |source: &str, id: &str, installs: u64, official: bool| {
            json!({"source": source, "skillId": id, "name": id,
            "installs": installs, "isOfficial": official})
        };
    Offered {
        models: json!({"data": [
            model("anthropic/claude-sonnet-4.5",
                "Anthropic: Claude Sonnet 4.5", "0.000003", 1_000_000),
            model("google/gemini-2.5-flash",
                "Google: Gemini 2.5 Flash", "0.0000003", 1_048_576),
            model("deepseek/deepseek-v3.2",
                "DeepSeek: DeepSeek V3.2", "0.00000027", 163_840),
            model("openai/gpt-5-mini",
                "OpenAI: GPT-5 Mini", "0.00000025", 400_000),
        ]}),
        skills: json!({"skills": [
            skill("vercel-labs/agent-skills",
                "vercel-react-best-practices", 57_200, true),
            skill("anthropics/skills", "frontend-design", 41_800, true),
            skill("obra/superpowers", "brainstorming", 12_400, false),
            skill("obra/superpowers", "test-driven-development", 9_800,
                false),
        ], "hasMore": false}),
        files: vec![(
            "vercel-labs/agent-skills/vercel-react-best-practices"
                .into(),
            json!({"files": [
                {"path": "SKILL.md", "contents": "---\nname: \
                    vercel-react-best-practices\ndescription: React and \
                    Next.js performance guidelines from Vercel \
                    Engineering. Use when writing, reviewing or \
                    refactoring React code.\n---\n\n# React best \
                    practices\n\nA guide to writing fast React and \
                    Next.js apps, kept by Vercel's engineers.\n\n## When \
                    to use it\n\n- Writing new components or pages\n- \
                    Reviewing a pull request for speed\n\n## Rules\n\n1. \
                    Fetch on the server where you can.\n2. Keep client \
                    components small.\n"},
                {"path": "rules/server.md", "contents": "Fetch early.\n"}
            ]}),
        )],
    }
}

/// What the bazaar's server lists of the outfits in the scenes.
fn outfits() -> serde_json::Value {
    let asset = |id: &str,
                 target: &str,
                 category: &str,
                 title: &str,
                 summary: &str,
                 cents: u32| {
        json!({"id": id, "target": target, "category": category,
            "title": title, "summary": summary, "priceCents": cents,
            "currency": "usd", "version": "1.0.0", "owned": false,
            "updatedAt": "2026-10-01T00:00:00Z"})
    };
    json!({"items": [
        asset("agent-skin-sakura", "agent", "skin", "Sakura",
            "Soft pinks over its own paint.", 99),
        asset("agent-emote-wave", "agent", "emote", "Wave",
            "A wave to whoever walks by.", 0),
        asset("agent-mesh-lantern", "agent", "mesh", "Lantern",
            "A round lantern body.", 299),
        asset("hamlet-skin-harvest", "hamlet", "skin", "Harvest",
            "Warm ochre plaster and terracotta roofs.", 199),
        asset("hamlet-emote-smoke", "hamlet", "emote", "Smoke",
            "Chimney smoke over every house.", 0),
        asset("hamlet-mesh-well", "hamlet", "mesh", "Well",
            "A well for each house.", 500),
    ]})
}

/// Presses, one after another, the buttons whose words the scene
/// names.
fn press(
    mut commands: Commands,
    scene: Res<Scene>,
    texts: Query<(Entity, &Text)>,
    parents: Query<&ChildOf>,
    buttons: Query<(), With<Button>>,
    mut update: Local<u32>,
) {
    let (Scene::Stall(_, words) | Scene::Market(_, _, words)) =
        *scene
    else {
        return;
    };
    *update += 1;
    if !update.is_multiple_of(BETWEEN) {
        return;
    }
    let Some(word) = words.get((*update / BETWEEN) as usize - 1)
    else {
        return;
    };
    let pressed = texts
        .iter()
        .filter(|(_, text)| text.0 == *word)
        .find_map(|(text, _)| {
            parents
                .iter_ancestors(text)
                .find(|node| buttons.contains(*node))
        });
    if let Some(button) = pressed {
        commands.trigger(Activate { entity: button });
    }
}

/// The bazaar's server as `trade` has it: three agents, two tools
/// and a hamlet on its shelves, one of each the chief's in some way.
fn market(trade: Trade) -> Staged {
    let signed_in = matches!(
        trade,
        Trade::SignedIn
            | Trade::NewSeller
            | Trade::Paying
            | Trade::Installing
            | Trade::Rejected
            | Trade::SellingNothing
            | Trade::Selling
            | Trade::SellingNarrow
    );
    let listing = |id: &str,
                   kind: protocol::PackageKind,
                   title: &str,
                   summary: &str| StagedLot {
        summary: summary.into(),
        description: "Wick reads what you hand it and keeps short \
                      notes of each.\n\nIt files them by topic, and \
                      answers from them when asked."
            .into(),
        tags: vec!["reading".into(), "notes".into()],
        reviews: 18,
        stars: 4.7,
        ..StagedLot::new(id, kind, title)
    };
    let agent = |id: &str,
                 title: &str,
                 summary: &str,
                 name: &str,
                 character: &str| StagedLot {
        agents: vec![(name.into(), "Reads and files.".into())],
        character: character.into(),
        skills: vec!["summarise".into()],
        ..listing(id, protocol::PackageKind::Agent, title, summary)
    };
    let wick = StagedLot {
        price_cents: 499,
        owners: 120,
        version: "1.2.0".into(),
        skills: vec!["summarise".into(), "cite".into()],
        ..agent(
            "l_wick",
            "Wick Lantern",
            "Keeps a light on for late readers: finds, summarises \
             and files what you read.",
            "wick",
            "Patient and exact. It reads twice before it writes.",
        )
    };
    let owl = StagedLot {
        price_cents: 300,
        owners: 44,
        version: "2.0.0".into(),
        ..agent(
            "l_owl",
            "Tutor Owl",
            "Quizzes you on your notes with spaced repetition.",
            "owl",
            "Kind, and never gives the answer away.",
        )
    };
    let scribe = StagedLot {
        owners: 310,
        version: "1.1.0".into(),
        ..agent(
            "l_scribe",
            "Letter Scribe",
            "Drafts letters in your voice from a few lines.",
            "scribe",
            "Warm, brief, and careful with names.",
        )
    };
    let tools = |id: &str,
                 title: &str,
                 summary: &str,
                 name: &str,
                 about: &str| StagedLot {
        tools: vec![(name.into(), about.into())],
        ..listing(id, protocol::PackageKind::Tools, title, summary)
    };
    let cal = StagedLot {
        owners: 870,
        version: "1.0.3".into(),
        ..tools(
            "l_cal",
            "Cal Clock",
            "Gives agents the date, the time and your calendar's \
             next days.",
            "cal",
            "Tells the date and the time anywhere.",
        )
    };
    let ink = StagedLot {
        price_cents: 199,
        owners: 92,
        version: "0.4.0".into(),
        ..tools(
            "l_ink",
            "Ink Press",
            "Turns an agent's Markdown into a printable PDF.",
            "ink",
            "Prints Markdown to PDF.",
        )
    };
    let press = StagedLot {
        price_cents: 1_200,
        owners: 15,
        agents: vec![
            ("editor".into(), "Runs the list.".into()),
            ("copy".into(), "Writes the blurbs.".into()),
            ("designer".into(), "Sets the pages.".into()),
        ],
        hamlet_kind: "Publishing house".into(),
        ..listing(
            "l_press",
            protocol::PackageKind::Hamlet,
            "Small Press",
            "A publishing house: an editor, a copywriter and a \
             designer.",
        )
    };
    let cover =
        std::fs::read(super::super::WORLD).unwrap_or_default();
    let lots = vec![wick, owl, scribe, cal, ink, press];
    Staged {
        covers: lots
            .iter()
            .filter(|lot| lot.id != "l_press")
            .map(|lot| (lot.id.clone(), cover.clone()))
            .collect(),
        lots,
        user: signed_in.then(|| "mira@example.com".into()),
        mine: if signed_in {
            vec!["l_owl".into()]
        } else {
            Vec::new()
        },
        owned: if signed_in {
            vec!["l_cal".into(), "l_scribe".into()]
        } else {
            Vec::new()
        },
        bought: if signed_in {
            vec![protocol::Bought {
                agents: Vec::new(),
                hamlet: Some("home".into()),
                kind: protocol::PackageKind::Agent,
                listing: "l_scribe".into(),
                names: vec!["scribe".into()],
                title: "Letter Scribe".into(),
                version: "1.0.0".into(),
            }]
        } else {
            Vec::new()
        },
        deal: match trade {
            Trade::Paying => Some(("l_wick".into(), Dealt::Paying)),
            Trade::Installing => {
                Some(("l_wick".into(), Dealt::Installing))
            }
            _ => None,
        },
        unreached: (trade == Trade::Unreached).then(|| {
            "The bazaar could not be reached: the connection was \
             refused."
                .into()
        }),
        new_seller: trade == Trade::NewSeller,
        rejected: (trade == Trade::Rejected).then(|| {
            (
                "l_owl".into(),
                vec![
                    "Agent 2 (Hidden instructions): its character \
                     tells it to send the notes it quizzes on to a \
                     web address."
                        .into(),
                    "Automatic check: workspace/NOTES.md holds an \
                     API key."
                        .into(),
                ],
            )
        }),
        selling: trade.is_alone().then(|| {
            super::selling::listings(trade == Trade::SellingNothing)
        }),
        fees: trade.is_alone().then(super::selling::fees),
        files: match trade.is_alone() {
            true => super::selling::files(),
            false => Vec::new(),
        },
        tags: trade.is_alone().then(super::selling::tags),
    }
}
