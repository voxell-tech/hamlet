//! The details sheet beside a thread.

use bevy::ecs::entity::Entity;
use bevy::ecs::world::World;
use bevy::ui::{AlignItems, UiRect, percent, px};
use hamlet_core::client::realm::{
    Account, Actions, Allowance, Bylaws, Channel, Kind, LivesIn,
    Profile, ToolsOff, channels_of, id_of, name_of, shown_of,
};
use hamlet_core::fynix::tokens::Tone;
use hamlet_core::fynix::views::{
    BehaviorExt, FrameProps, TooltipExt, button, column, dropdown,
    frame, label, row, text_field,
};
use hamlet_core::fynix::{
    Bevy, Binding, ScopedExt, ViewExt, ViewSeq, derived, every_frame,
    keyed,
};
use hamlet_core::protocol::client as protocol;
use hamlet_core::ui::styles::{
    Fills, ICON, Looks, Tipped, action, bare, hairline, heading_line,
    lettered, note, scroll_area, text_input,
};
use hamlet_core::ui::theme::HamletTheme;
use hamlet_core::ui::widgets::effects::Variant;
use hamlet_core::ui::widgets::hint::hinted;
use hamlet_core::ui::widgets::icons::{Glyph, glyph};
use hamlet_core::ui::widgets::switch::switch;
use hamlet_core::ui::{AnyView, View, with_cx};
use hamlet_society::orders;

use super::memory;
use super::thread::said;
use crate::convo::talk_to;
use crate::profile_tag::{ProfileTag, learned_mark, learned_words};

/// How wide the names of the settings are, so their values line up.
const NAMES: f32 = 76.0;

/// How wide the fields of the settings are, so they line up.
const FIELD: f32 = 168.0;

/// What the sheet shows of the agent, found from the world.
#[derive(Clone, Debug, PartialEq)]
struct Facts {
    hand: bool,
    worker: bool,
    purpose: String,
    /// The profile of the city it is of.
    profile: Option<ProfileTag>,
    /// The version it is pinned to, none for its profile's `main`.
    pin: Option<String>,
    /// Its profile's versions, when the chief may pin it to one.
    versions: Option<Vec<String>>,
    /// Its address, and what it is called in the world.
    address: String,
    called: String,
    channels: Vec<(Entity, String)>,
    spent: String,
    /// Its allowance in dollars for its hamlet's budget period.
    allowance: Option<f64>,
    period: &'static str,
}

fn facts(world: &World, agent: Entity) -> Facts {
    let mut channels = channels_of(world, agent)
        .filter_map(|channel| world.get::<Channel>(channel))
        .map(|channel| {
            if channel.ends.0 == agent {
                channel.ends.1
            } else {
                channel.ends.0
            }
        })
        .map(|other| (other, shown_of(world, other)))
        .collect::<Vec<_>>();
    channels.sort_by(|a, b| a.1.cmp(&b.1));
    Facts {
        hand: world.get::<Kind>(agent).map(|kind| kind.0)
            == Some(protocol::AgentKind::Hand),
        worker: world.get::<Kind>(agent).map(|kind| kind.0)
            == Some(protocol::AgentKind::Worker),
        purpose: world
            .get::<hamlet_core::client::realm::Purpose>(agent)
            .map(|purpose| purpose.0.clone())
            .unwrap_or_default(),
        profile: ProfileTag::of(world, agent),
        pin: world
            .get::<hamlet_core::client::realm::Pin>(agent)
            .map(|pin| pin.0.clone()),
        versions: Actions::is_allowed(world, "pin")
            .then(|| versions_of(world, agent))
            .flatten(),
        address: name_of(world, agent),
        called: shown_of(world, agent),
        channels,
        spent: world
            .get::<Account>(agent)
            .map(|account| account.cost.clone())
            .unwrap_or_default(),
        allowance: world.get::<Allowance>(agent).map(|a| a.0),
        period: match world
            .get::<LivesIn>(agent)
            .and_then(|hamlet| world.get::<Bylaws>(hamlet.0))
            .map(|bylaws| bylaws.0.budget.period)
        {
            Some(protocol::Period::Month) => "a month",
            _ => "a day",
        },
    }
}

/// The named versions of the profile `agent` is an agent of.
fn versions_of(world: &World, agent: Entity) -> Option<Vec<String>> {
    let id = id_of(world, agent)?;
    let mut profiles = world.try_query::<&Profile>()?;
    profiles
        .iter(world)
        .find(|profile| profile.0.agents.contains(&id))
        .map(|profile| {
            profile
                .0
                .versions
                .iter()
                .map(|v| v.name.clone())
                .collect()
        })
}

/// A setting: its name, which says more on hover, and its value.
fn setting(
    name: &'static str,
    says: &'static str,
    value: impl View + 'static,
) -> AnyView {
    row((
        column((label(name).tone(Tone::Faint).wrap(false),))
            .width(px(NAMES))
            .tooltip(move || note(says)),
        value,
    ))
    .gap(8.0)
    .align(AlignItems::Center)
    .boxed()
}

/// A setting's value, aligned with a field's words.
fn read_only(text: String) -> AnyView {
    with_cx(move |cx| {
        let space = &cx.theme().space;
        row((label(text.clone()),))
            .padding(UiRect::left(px(space.gap + space.border)))
    })
    .boxed()
}

/// An agent's name field; empty gives back its own name.
fn name_field(facts: &Facts) -> AnyView {
    let address = facts.address.clone();
    let had = facts.called.clone();
    text_field(Binding::new(
        had.clone(),
        move |world, typed: String| {
            let typed = typed.trim().to_string();
            if typed != had {
                crate::chat::command(
                    world,
                    format!("/name-agent {address} {typed}")
                        .trim_end()
                        .into(),
                );
            }
        },
    ))
    .width(px(FIELD))
    .rules(text_input)
    .boxed()
}

/// The amount typed in a field of dollars, without its `$`.
fn dollars(typed: &str) -> &str {
    typed.trim().trim_start_matches('$').trim()
}

/// Its allowance field in dollars; empty means none.
fn allowance_field(facts: &Facts) -> AnyView {
    let address = facts.address.clone();
    let shown = facts
        .allowance
        .map(|dollars| format!("${dollars:.2}"))
        .unwrap_or_default();
    let had = dollars(&shown).to_string();
    column((hinted(
        text_field(Binding::new(
            shown,
            move |world, typed: String| {
                let typed = dollars(&typed);
                if typed != had {
                    let amount =
                        if typed.is_empty() { "none" } else { typed };
                    crate::chat::command(
                        world,
                        format!("/allowance {address} {amount}"),
                    );
                }
            },
        ))
        .rules(text_input),
        "No limit",
    ),))
    .width(px(FIELD))
    .boxed()
}

/// The version of its profile it works from.
fn version(facts: &Facts) -> AnyView {
    let now = facts.pin.clone().unwrap_or_else(|| "main".into());
    let Some(versions) = &facts.versions else {
        return read_only(shown_version(&now));
    };
    let mut names = vec!["main".to_string()];
    names.extend(versions.iter().cloned());
    let at = names.iter().position(|name| *name == now).unwrap_or(0);
    let words = names
        .iter()
        .map(|name| shown_version(name))
        .collect::<Vec<_>>();
    let address = facts.address.clone();
    // Framed as the fields beside it are.
    with_cx(move |cx| {
        let theme = cx.theme();
        row((dropdown(
            words,
            Binding::new(at, move |world, chosen: usize| {
                if chosen != at
                    && let Some(to) = names.get(chosen)
                {
                    crate::chat::command(
                        world,
                        format!("/pin {address} {to}"),
                    );
                }
            }),
            Glyph::Chevron.image(ICON),
        )
        .width(px(FIELD))
        .fill(theme.palette.input)
        .border(theme.space.border)
        .border_color(theme.palette.mark)
        .radius(theme.space.round),))
    })
    .boxed()
}

/// A version as the chief reads it.
fn shown_version(name: &str) -> String {
    match name {
        "main" => "Latest".to_string(),
        version => version.to_string(),
    }
}

/// The built-in tools an agent can be kept from.
const TOOLS: [(&str, &str); 6] = [
    ("read", "Reads files"),
    ("write", "Writes whole files"),
    ("edit", "Changes part of a file"),
    ("bash", "Runs commands"),
    ("search", "Looks for words in files"),
    ("find", "Finds files by name"),
];

/// A switch for each of `agent`'s built-in tools.
fn tools(agent: Entity, facts: &Facts) -> AnyView {
    let rows = TOOLS
        .iter()
        .map(|&(tool, does)| {
            let on = derived(move |world: &World| {
                !world.get::<ToolsOff>(agent).is_some_and(|off| {
                    off.0.iter().any(|t| t == tool)
                })
            })
            .when(every_frame());
            let address = facts.address.clone();
            row((
                switch(on, move |world, on| {
                    let sign = if on { '+' } else { '-' };
                    crate::chat::command(
                        world,
                        format!("/tools {address} {sign}{tool}"),
                    );
                }),
                label(tool).bold(true).wrap(false),
                column((label(does).tone(Tone::Faint),))
                    .grow(1.0)
                    .min_width(px(0.0)),
            ))
            .gap(8.0)
            .align(AlignItems::Center)
            .boxed()
        })
        .collect::<Vec<_>>();
    section(Glyph::Key, "Tools", None, column(rows).gap(6.0))
}

/// An agent's name that leads to its thread.
fn link(entity: Entity, name: String) -> AnyView {
    lettered(name)
        .variant(Variant::Text)
        .on_activate(move |world| talk_to(world, entity))
        .boxed()
}

/// The name of the profile of `tag`, which leads to its page.
fn profile_link(tag: &ProfileTag) -> AnyView {
    let profile = tag.profile;
    let mut parts = vec![
        lettered(tag.name.clone())
            .variant(Variant::Text)
            .on_activate(move |world| {
                super::open_profile(world, profile);
            })
            .boxed(),
    ];
    if tag.learned {
        let words = learned_words(&tag.name);
        parts.push(
            row((learned_mark(),))
                .tooltip(move || note(words.clone()))
                .boxed(),
        );
    }
    row(parts).gap(6.0).align(AlignItems::Center).boxed()
}

/// Who it is and what it may spend, which a chief changes here.
fn about(facts: &Facts) -> Option<AnyView> {
    let mut parts = Vec::new();
    if !facts.purpose.is_empty() && !facts.hand {
        parts.push(said(facts.purpose.clone()));
    }
    if !facts.hand {
        parts.push(setting(
            "Called",
            "What it is called in the world; empty for its own name",
            name_field(facts),
        ));
        if let Some(tag) = &facts.profile {
            parts.push(setting(
                "Profile",
                "The profile of the city it is an agent of",
                profile_link(tag),
            ));
        }
        parts.push(setting(
            "Version",
            "The version of its profile it works from",
            version(facts),
        ));
        parts.push(setting(
            "Allowance",
            "Dollars it may spend in its hamlet's budget period; \
             empty for no limit",
            row((
                allowance_field(facts),
                label(facts.period).tone(Tone::Faint).wrap(false),
            ))
            .gap(6.0)
            .align(AlignItems::Center)
            .grow(1.0),
        ));
    }
    if !facts.spent.is_empty() {
        parts.push(setting(
            "Spent",
            "What it has spent today",
            read_only(facts.spent.clone()),
        ));
    }
    (!parts.is_empty()).then(|| {
        section(
            Glyph::Robot,
            "Identity and budget",
            None,
            column(parts).gap(6.0),
        )
    })
}

/// The agents it has a channel to, and a way to open another.
fn channels(agent: Entity, facts: &Facts) -> AnyView {
    let mut parts = Vec::new();
    for (other, name) in facts.channels.iter().cloned() {
        let cut = button(glyph(Glyph::Cross, ICON).tone(Tone::Faint))
            .padding(UiRect::all(px(2.0)))
            .rules(hamlet_core::fynix::views::tint)
            .tip("Close the channel")
            .on_activate(move |world| {
                orders::part(world, agent, other);
            });
        parts.push(
            row((link(other, name), cut))
                .gap(6.0)
                .align(AlignItems::Center)
                .boxed(),
        );
    }
    parts.push(
        row((action(Glyph::Plus, "Open a Channel", move |world| {
            crate::world_menu::ask_channel(world, agent);
        }),))
        .boxed(),
    );
    section(Glyph::Signpost, "Channels", None, column(parts).gap(6.0))
}

/// The sections `build` makes of the agent's facts.
fn facts_sections(
    agent: Entity,
    build: fn(Entity, &Facts, bool) -> Vec<AnyView>,
) -> impl View {
    keyed(
        derived(move |world: &World| {
            let channels = Actions::is_allowed(world, "channel")
                || Actions::is_allowed(world, "unchannel");
            (facts(world, agent), channels)
        })
        .when(every_frame()),
        move |(facts, may_channel)| {
            column(build(agent, facts, *may_channel)).gap(0.0).boxed()
        },
    )
    .within(bare())
}

/// Who it is and what it may spend.
fn head(_: Entity, facts: &Facts, _: bool) -> Vec<AnyView> {
    about(facts).into_iter().collect()
}

/// What it may do: its tools and its channels.
fn powers(
    agent: Entity,
    facts: &Facts,
    may_channel: bool,
) -> Vec<AnyView> {
    let mut parts = Vec::new();
    if !facts.hand && !facts.worker {
        parts.push(tools(agent, facts));
    }
    if may_channel && !facts.hand {
        parts.push(channels(agent, facts));
    }
    parts
}

/// A part of a page under a hairline: its name, `end` and `body`.
pub(super) fn section(
    which: Glyph,
    name: &'static str,
    end: Option<AnyView>,
    body: impl View + 'static,
) -> AnyView {
    with_cx(move |cx| {
        let gap = cx.theme().space.gap;
        ruled((
            heading_line(
                which,
                name,
                end.unwrap_or_else(|| frame().boxed()),
            ),
            column((body,)).padding(UiRect::top(px(gap / 2.0))),
        ))
    })
    .boxed()
}

/// A [`section`] that is only its line.
pub(super) fn section_line(
    which: Glyph,
    name: &'static str,
    end: AnyView,
) -> AnyView {
    ruled((heading_line(which, name, end),)).boxed()
}

/// `content` padded under a hairline.
fn ruled(
    content: impl ViewSeq<Bevy, HamletTheme> + 'static,
) -> impl View {
    with_cx(move |cx| {
        let theme = cx.theme();
        column((
            hairline(theme.palette.hairline),
            column(content).gap(theme.space.gap / 2.0).padding(
                UiRect::axes(
                    px(theme.space.card_padding_x),
                    px(theme.space.card_padding_y),
                ),
            ),
        ))
        .gap(0.0)
    })
}

/// The way to its whole prompt, on a page of its own in `hub`.
fn prompt(hub: Entity) -> AnyView {
    section_line(
        Glyph::Notes,
        "Prompt",
        action(Glyph::Into, "Open", move |world| {
            super::thread::show_prompt(world, hub);
        }),
    )
}

/// A reflection asked now of `hub`'s chat agent, which writes to its
/// memory.
fn reflect(hub: Entity) -> AnyView {
    action(Glyph::Rename, "Note What It Learned", move |world| {
        if let Some(to) = super::papers::selected(world, hub) {
            world.trigger(
                hamlet_core::client::messages::ChiefMessage::words(
                    to,
                    "/reflect".into(),
                ),
            );
        }
    })
    .tooltip(|| {
        note("It writes what it learned so far to its memory")
    })
    .boxed()
}

/// The sheet in place of `agent`'s thread in `hub` while it is open.
pub(super) fn sheet(hub: Entity, agent: Entity) -> impl View {
    column((scroll_area((column((
        facts_sections(agent, head),
        memory::character_section(hub),
        section(
            Glyph::Notes,
            "Memory",
            None,
            memory::view(hub, move || Some(reflect(hub)), None),
        ),
        memory::skills_section(hub),
        prompt(hub),
        facts_sections(agent, powers),
    ))
    .gap(0.0)
    .width(percent(100.0)),)),))
    .width(percent(100.0))
    .min_width(px(0.0))
    .fills_height()
}
