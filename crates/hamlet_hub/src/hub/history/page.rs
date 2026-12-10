//! The History section of a profile's page and the History page: the
//! graph of a profile's commits, its filters and the diff of what is
//! picked in it.

use std::time::{SystemTime, UNIX_EPOCH};

use bevy::clipboard::Clipboard;
use bevy::color::Color;
use bevy::ecs::entity::Entity;
use bevy::ecs::world::World;
use bevy::ui::{AlignItems, UiRect, px};
use hamlet_core::client::realm::{
    Chief, Kind, Pin, Profile, agent as agent_entity, name_of,
    profile_address, shown_of,
};
use hamlet_core::fynix::tokens::{TextTokens, Tone};
use hamlet_core::fynix::views::{
    BehaviorExt, FrameProps, MenuEntry, Span, TooltipExt, button,
    column, frame, label, menu_button, rich, row, text_field,
};
use hamlet_core::fynix::{
    Binding, ScopedExt, ViewExt, component, derived, keyed,
};
use hamlet_core::protocol::client as protocol;
use hamlet_core::ui::styles::{
    Fills, ICON, Looks, bare, crumb, crumb_slash, crumbs, filling,
    note, scroll_area, text_input, tinted_action,
};
use hamlet_core::ui::theme::StatusKind;
use hamlet_core::ui::widgets::diff::{
    DiffLayout, diff_view, file_rows,
};
use hamlet_core::ui::widgets::effects::Variant;
use hamlet_core::ui::widgets::ellipsis::one_line;
use hamlet_core::ui::widgets::hint::hinted;
use hamlet_core::ui::widgets::icons::{Glyph, glyph};
use hamlet_core::ui::{AnyView, View, with_cx};

use super::graph::{ROW, Tag, cells, line_colour, tag};
use super::lanes::{self, GraphRow, Owner};
use super::{
    Author, Histories, HistoryView, Measured, Quick, Read, author_of,
    change_view, open,
};
use crate::hub::profile::{self, Act};
use crate::hub::{Showing, details, rail, show};

/// The commits the section on a profile's page lists.
const SECTION_ROWS: usize = 8;

/// The width of the graph's column beside an open diff.
const GRAPH_WIDTH: f32 = 520.0;

/// The unchanged lines a diff keeps around each change.
const CONTEXT: usize = 3;

/// Where a history is drawn.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Place {
    Section,
    Page,
}

/// A profile's history as a page draws it.
#[derive(Clone, PartialEq, Debug)]
struct Drawn {
    profile: Entity,
    id: protocol::ProfileId,
    name: String,
    address: String,
    /// Its agents in their order, which gives each its colour.
    agents: Vec<protocol::AgentId>,
    lines: Vec<Line>,
    /// The commits read, before the filters.
    total: usize,
    shown: usize,
    more: bool,
    waiting: bool,
    failed: Option<String>,
    view: HistoryView,
    /// The agents that may be pinned, by address and name.
    pinnable: Vec<(String, String)>,
    can: Can,
    picked: Option<Picked>,
}

/// The actions on a commit the chief may take.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
struct Can {
    tag: bool,
    fork: bool,
    revert: bool,
    pin: bool,
    dream: bool,
}

/// A commit's row.
#[derive(Clone, PartialEq, Debug)]
struct Line {
    id: protocol::CommitId,
    graph: GraphRow,
    tags: Vec<Tag>,
    title: String,
    who: Who,
    when: String,
    picked: bool,
}

/// Who made a commit, as its row names them.
#[derive(Clone, PartialEq, Debug)]
struct Who {
    glyph: Glyph,
    ink: Ink,
    name: String,
}

#[derive(Clone, Copy, PartialEq, Debug)]
enum Ink {
    Tone(Tone),
    Line(Owner),
}

/// What the diff beside the graph is of, as its head names it.
#[derive(Clone, PartialEq, Debug)]
struct Picked {
    of: protocol::DiffOf,
    title: String,
    who: Option<Who>,
    when: String,
    short: String,
    /// The commits of an agent's branch that `main` lacks.
    ahead: Option<usize>,
    diff: Option<Read<protocol::Diff>>,
}

fn short(id: &protocol::CommitId) -> String {
    id.0.chars().take(7).collect()
}

fn now_ms() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |since| {
            u64::try_from(since.as_millis()).unwrap_or(0)
        })
}

/// How long ago `at` was, in the fewest letters.
fn ago(now: u64, at: u64) -> String {
    let minutes = now.saturating_sub(at) / 60_000;
    match minutes {
        0 => "now".into(),
        1..60 => format!("{minutes}m"),
        60..1440 => format!("{}h", minutes / 60),
        1440..43_200 => format!("{}d", minutes / 1440),
        _ => format!("{}mo", minutes / 43_200),
    }
}

/// The kind of author `by` is.
fn author(world: &World, by: &protocol::CommitBy) -> Author {
    let hand = match by {
        protocol::CommitBy::Agent { agent }
            if agent_entity(world, *agent).is_some_and(
                |entity| {
                    world.get::<Kind>(entity).map(|kind| kind.0)
                        == Some(protocol::AgentKind::Hand)
                },
            ) =>
        {
            Some(*agent)
        }
        _ => None,
    };
    author_of(by, hand)
}

fn who(world: &World, by: &protocol::CommitBy) -> Who {
    match (author(world, by), by) {
        (Author::Chief, protocol::CommitBy::Chief { name }) => {
            let own = world
                .get_resource::<Chief>()
                .is_some_and(|chief| chief.0 == *name);
            Who {
                glyph: Glyph::Hearth,
                ink: Ink::Tone(Tone::Accent),
                name: if own { "you".into() } else { name.clone() },
            }
        }
        (Author::Hand, _) => Who {
            glyph: Glyph::Tower,
            ink: Ink::Tone(Tone::Body),
            name: "Hand".into(),
        },
        (Author::Agent, protocol::CommitBy::Agent { agent }) => Who {
            glyph: Glyph::HamletAgent,
            ink: Ink::Line(Owner::Agent(*agent)),
            name: agent_entity(world, *agent).map_or_else(
                || format!("agent#{}", agent.0),
                |entity| shown_of(world, entity),
            ),
        },
        (Author::Dream, _) => Who {
            glyph: Glyph::Moon,
            ink: Ink::Tone(Tone::Merged),
            name: "dream".into(),
        },
        _ => Who {
            glyph: Glyph::Globe,
            ink: Ink::Tone(Tone::Faint),
            name: "realm".into(),
        },
    }
}

/// The version or commit an agent's pin names, as a commit.
fn pinned_at(
    pin: &str,
    history: &protocol::History,
) -> Option<protocol::CommitId> {
    history
        .versions
        .iter()
        .find(|version| version.name == pin)
        .map(|version| version.commit.clone())
        .or_else(|| {
            history
                .commits
                .iter()
                .find(|commit| commit.id.0 == pin)
                .map(|commit| commit.id.clone())
        })
}

fn drawn(
    world: &World,
    hub: Entity,
    profile: Entity,
    place: Place,
) -> Option<Drawn> {
    let shown = &world.get::<Profile>(profile)?.0;
    let view =
        world.get::<HistoryView>(hub).cloned().unwrap_or_default();
    let histories = world.resource::<Histories>();
    let allowed = |name| {
        hamlet_core::client::realm::Actions::is_allowed(world, name)
    };
    let living = shown.left.is_none();
    let can = Can {
        tag: living && allowed("tag"),
        fork: living && allowed("fork"),
        revert: living && allowed("revert"),
        pin: living && allowed("pin"),
        dream: living && allowed("dream"),
    };
    let agents = shown.agents.clone();
    let pinnable = agents
        .iter()
        .filter_map(|id| agent_entity(world, *id))
        .map(|entity| {
            (name_of(world, entity), shown_of(world, entity))
        })
        .collect();
    let mut out = Drawn {
        profile,
        id: shown.id,
        name: shown.name.clone(),
        address: profile_address(shown.id),
        agents,
        lines: Vec::new(),
        total: 0,
        shown: 0,
        more: false,
        waiting: false,
        failed: None,
        view: view.clone(),
        pinnable,
        can,
        picked: None,
    };
    let history = match histories.history(shown.id) {
        Some(Read::Got(history)) => history,
        Some(Read::Failed(why)) => {
            out.failed = Some(why.clone());
            return Some(out);
        }
        _ => {
            out.waiting = true;
            return Some(out);
        }
    };
    let owners = lanes::owners(history);
    let ahead = lanes::ahead(history);
    let owner = |id: &protocol::CommitId| {
        owners.get(id).copied().unwrap_or(Owner::Gone)
    };
    let versions = history
        .versions
        .iter()
        .map(|version| version.commit.clone())
        .collect::<Vec<_>>();
    let on_branch = |id: &protocol::CommitId| {
        ahead.values().any(|commits| commits.contains(id))
    };
    let keep = |commit: &protocol::HistoryCommit| match place {
        Place::Section => match view.quick {
            Quick::All => true,
            Quick::Versions => versions.contains(&commit.id),
            Quick::Ahead => on_branch(&commit.id),
        },
        Place::Page => {
            let author = author(world, &commit.by);
            !view.hidden_authors.contains(&author)
                && !view.hidden_lines.contains(&owner(&commit.id))
                && (!view.versions_only
                    || versions.contains(&commit.id))
                && (view.file.trim().is_empty()
                    || commit
                        .paths
                        .iter()
                        .any(|path| path.contains(view.file.trim())))
        }
    };
    let kept = lanes::kept(&history.commits, keep);
    let mut graph = lanes::layout(&kept, &owners);
    let most = match place {
        Place::Section => SECTION_ROWS,
        Place::Page => kept.len(),
    };
    graph.truncate(most);
    let now = now_ms();
    let pins = shown
        .agents
        .iter()
        .filter_map(|id| {
            let entity = agent_entity(world, *id)?;
            let pin = world.get::<Pin>(entity)?;
            Some((
                pinned_at(&pin.0, history)?,
                shown_of(world, entity),
            ))
        })
        .collect::<Vec<_>>();
    let tags = |commit: &protocol::HistoryCommit| {
        let mut tags = Vec::new();
        if history.main.as_ref() == Some(&commit.id) {
            tags.push(Tag::Main);
        }
        for branch in &history.branches {
            let count = ahead
                .get(&branch.agent)
                .map_or(0, std::collections::HashSet::len);
            if branch.tip == commit.id && count > 0 {
                let name = agent_entity(world, branch.agent)
                    .map_or_else(
                        || format!("agent#{}", branch.agent.0),
                        |entity| shown_of(world, entity),
                    );
                tags.push(Tag::Branch {
                    name,
                    owner: Owner::Agent(branch.agent),
                    ahead: count,
                });
            }
        }
        for version in &history.versions {
            if version.commit == commit.id {
                tags.push(Tag::Version(version.name.clone()));
            }
        }
        for (at, name) in &pins {
            if *at == commit.id {
                tags.push(Tag::Pin(name.clone()));
            }
        }
        tags
    };
    let picked_commit = match &view.picked {
        Some(protocol::DiffOf::Commit(id)) => Some(id.clone()),
        _ => None,
    };
    out.lines = kept
        .iter()
        .zip(graph)
        .map(|(commit, graph)| Line {
            id: commit.id.clone(),
            graph,
            tags: tags(commit),
            title: commit.title.clone(),
            who: who(world, &commit.by),
            when: ago(now, commit.at),
            picked: picked_commit.as_ref() == Some(&commit.id),
        })
        .collect();
    out.total = history.commits.len();
    out.shown = kept.len();
    out.more = history.more;
    out.picked = view.picked.clone().map(|of| {
        let diff = histories.diff(shown.id, &of).cloned();
        match &of {
            protocol::DiffOf::Commit(id) => {
                let commit = history
                    .commits
                    .iter()
                    .find(|commit| commit.id == *id);
                Picked {
                    title: commit
                        .map(|commit| commit.title.clone())
                        .unwrap_or_default(),
                    who: commit.map(|commit| who(world, &commit.by)),
                    when: commit
                        .map(|commit| ago(now, commit.at))
                        .unwrap_or_default(),
                    short: short(id),
                    ahead: None,
                    of: of.clone(),
                    diff,
                }
            }
            protocol::DiffOf::Agent(agent) => Picked {
                title: agent_entity(world, *agent).map_or_else(
                    || format!("agent#{}", agent.0),
                    |entity| shown_of(world, entity),
                ),
                who: Some(Who {
                    glyph: Glyph::HamletAgent,
                    ink: Ink::Line(Owner::Agent(*agent)),
                    name: String::new(),
                }),
                when: String::new(),
                short: String::new(),
                ahead: Some(
                    ahead
                        .get(agent)
                        .map_or(0, std::collections::HashSet::len),
                ),
                of: of.clone(),
                diff,
            },
        }
    });
    Some(out)
}

/// A signal check that fires when what a history is drawn from
/// changed, or a minute passed.
fn moved(
    hub: Entity,
    profile: Entity,
) -> impl FnMut(&World) -> bool + Send + Sync + 'static {
    let mut histories = hamlet_core::roll::moved::<Histories>();
    let mut view = component::<HistoryView, _>(hub, |_| ());
    let mut shown = component::<Profile, _>(profile, |_| ());
    let mut agents = hamlet_core::roll::agents_moved();
    let mut minute = None;
    move |world: &World| {
        let now = now_ms() / 60_000;
        let ticked = minute != Some(now);
        minute = Some(now);
        let read = histories(world);
        let viewed = view.changed(world);
        let changed = shown.changed(world);
        let rolled = agents(world);
        ticked || read || viewed || changed || rolled
    }
}

/// A choice of a commit's menu.
#[derive(Clone, PartialEq, Debug)]
enum Choice {
    Ask(Act),
    /// An agent, by address, pinned at a commit.
    Pin(String, String),
    Copy(String),
}

fn choose(world: &mut World, hub: Entity, choice: &Choice) {
    match choice {
        Choice::Ask(act) => profile::ask(world, hub, act.clone()),
        Choice::Pin(agent, at) => {
            profile::tell_hand(world, format!("/pin {agent} {at}"));
        }
        Choice::Copy(text) => {
            if let Some(mut clipboard) =
                world.get_resource_mut::<Clipboard>()
            {
                let _ = clipboard.set_text(text.clone());
            }
        }
    }
}

/// The "..." button that opens `entries`, each a choice or a heading.
fn menu(
    hub: Entity,
    tip: &'static str,
    entries: Vec<(MenuEntry, Option<Choice>)>,
) -> AnyView {
    let (words, choices): (Vec<_>, Vec<_>) =
        entries.into_iter().unzip();
    // Headings take no place among the choices.
    let choices = choices.into_iter().flatten().collect::<Vec<_>>();
    with_cx(move |cx| {
        let theme = cx.theme();
        let choices = choices.clone();
        menu_button("", words.clone(), move |world, at| {
            if let Some(choice) = choices.get(at) {
                choose(world, hub, choice);
            }
        })
        .icon(Glyph::More.image(ICON))
        .padding(UiRect::axes(px(6.0), px(2.0)))
        .radius(theme.space.round)
        .tooltip(move || note(tip))
    })
    .boxed()
}

/// The choices of `line`'s menu.
fn commit_menu(
    drawn: &Drawn,
    line: &Line,
) -> Vec<(MenuEntry, Option<Choice>)> {
    let at = line.id.0.clone();
    let mut entries = Vec::new();
    let mut item = |words: &str, choice: Choice| {
        entries.push((MenuEntry::from(words), Some(choice)));
    };
    if drawn.can.tag {
        item("Save Version", Choice::Ask(Act::TagAt(at.clone())));
    }
    if drawn.can.fork {
        item("Fork", Choice::Ask(Act::Fork(Some(at.clone()))));
    }
    item("Copy Id", Choice::Copy(at.clone()));
    if drawn.can.revert {
        item("Undo", Choice::Ask(Act::Revert(at.clone())));
    }
    if drawn.can.pin && !drawn.pinnable.is_empty() {
        entries.push((MenuEntry::section("Pin Here"), None));
        for (address, name) in &drawn.pinnable {
            entries.push((
                MenuEntry::from(name.as_str()),
                Some(Choice::Pin(address.clone(), at.clone())),
            ));
        }
    }
    entries
}

fn ink(
    theme: &hamlet_core::ui::theme::HamletTheme,
    ink: Ink,
    agents: &[protocol::AgentId],
) -> Color {
    match ink {
        Ink::Tone(tone) => theme.tone(tone),
        Ink::Line(owner) => line_colour(theme, owner, agents),
    }
}

/// `who`'s mark and name.
fn who_view(who: Who, agents: Vec<protocol::AgentId>) -> AnyView {
    with_cx(move |cx| {
        let theme = cx.theme();
        let size = theme.text.small;
        let colour = ink(theme, who.ink, &agents);
        let mut parts =
            vec![glyph(who.glyph, size).tint(Some(colour)).boxed()];
        if !who.name.is_empty() {
            parts.push(
                label(who.name.clone())
                    .size(size)
                    .tone(Tone::Dim)
                    .wrap(false)
                    .boxed(),
            );
        }
        row(parts).gap(4.0).align(AlignItems::Center).shrink(0.0)
    })
    .boxed()
}

/// A commit's row: its cells of the graph and its marks, title,
/// author and age, pressed to open its diff, and its menu.
fn commit_row(
    hub: Entity,
    drawn: &Drawn,
    line: Line,
    wide: bool,
) -> AnyView {
    let entries = commit_menu(drawn, &line);
    let agents = drawn.agents.clone();
    let profile = drawn.profile;
    let id = line.id.clone();
    let picked = line.picked;
    let hash = short(&line.id);
    with_cx(move |cx| {
        let theme = cx.theme();
        let size = theme.text.small;
        let mut parts =
            vec![cells(line.graph.clone(), agents.clone())];
        for mark in line.tags.clone() {
            parts.push(tag(mark, agents.clone()));
        }
        parts.push(
            row((one_line(label(line.title.clone())),))
                .grow(1.0)
                .min_width(px(0.0))
                .boxed(),
        );
        parts.push(who_view(line.who.clone(), agents.clone()));
        parts.push(
            label(line.when.clone())
                .size(size)
                .tone(Tone::Faint)
                .wrap(false)
                .boxed(),
        );
        if wide {
            parts.push(
                label(hash.clone())
                    .size(size)
                    .tone(Tone::Faint)
                    .wrap(false)
                    .tagged(
                        hamlet_core::ui::widgets::platform::MonoText,
                    )
                    .boxed(),
            );
        }
        let id = id.clone();
        let pressed = button(
            row(parts)
                .gap(6.0)
                .align(AlignItems::Center)
                .grow(1.0)
                .min_width(px(0.0)),
        )
        .padding(UiRect::right(px(4.0)))
        .height(px(ROW))
        .grow(1.0)
        .min_width(px(0.0))
        .rules(hamlet_core::ui::styles::link_row)
        .tagged(Variant::Text)
        .on_activate(move |world| {
            let of = protocol::DiffOf::Commit(id.clone());
            let open_now =
                world.get::<HistoryView>(hub).is_some_and(|view| {
                    view.picked.as_ref() == Some(&of)
                });
            match super::super::showing(world, hub) {
                Some(Showing::History(_)) => {
                    change_view(world, hub, |view| {
                        view.picked = (!open_now).then_some(of);
                    });
                }
                _ => open(world, hub, profile, Some(of), None),
            }
        });
        let fill = if picked {
            theme.palette.accent_wash
        } else {
            Color::NONE
        };
        row((
            pressed,
            menu(
                hub,
                "What can be done from this commit",
                entries.clone(),
            ),
        ))
        .gap(2.0)
        .align(AlignItems::Center)
        .fill(fill)
    })
    .boxed()
}

/// The History section of `profile`'s page in `hub`: its latest
/// commits and the way to the whole History page.
pub(in crate::hub) fn section(
    hub: Entity,
    profile: Entity,
) -> AnyView {
    keyed(
        derived(move |world: &World| {
            drawn(world, hub, profile, Place::Section)
        })
        .when(moved(hub, profile)),
        move |drawn| match drawn {
            Some(drawn) => section_body(hub, drawn.clone()),
            None => frame().boxed(),
        },
    )
    .within(bare())
    .boxed()
}

fn section_body(hub: Entity, drawn: Drawn) -> AnyView {
    let profile = drawn.profile;
    let save = drawn.can.tag.then(|| {
        tinted_action(
            StatusKind::Success,
            Glyph::Tag,
            "Save Version",
            move |world| {
                profile::ask(world, hub, Act::Tag);
            },
        )
        .tooltip(|| note("Name what the profile knows now"))
        .boxed()
    });
    // Filters as the History page's are, in one row that never wraps.
    let quick = [
        (Quick::All, None, "All"),
        (
            Quick::Versions,
            Some((Glyph::Tag, Ink::Tone(Tone::Info))),
            "Versions",
        ),
        (
            Quick::Ahead,
            Some((Glyph::Ahead, Ink::Tone(Tone::Attention))),
            "Ahead",
        ),
    ]
    .into_iter()
    .map(|(which, mark, words)| {
        toggle(
            mark,
            words.into(),
            drawn.view.quick == which,
            Vec::new(),
            move |world| {
                change_view(world, hub, |view| view.quick = which);
            },
        )
    })
    .collect::<Vec<_>>();
    let mut parts = vec![row(quick).gap(4.0).boxed()];
    parts.extend(state_note(&drawn));
    for line in drawn.lines.clone() {
        parts.push(commit_row(hub, &drawn, line, false));
    }
    if !drawn.waiting && drawn.failed.is_none() {
        let total = if drawn.more {
            format!("{}+", drawn.total)
        } else {
            drawn.total.to_string()
        };
        parts.push(
            row((
                label(format!("{} of {total}", drawn.lines.len()))
                    .tone(Tone::Faint)
                    .wrap(false),
                frame().grow(1.0),
                button(
                    row((
                        label(format!("All {total}")).wrap(false),
                        glyph(Glyph::Into, ICON),
                    ))
                    .gap(4.0)
                    .align(AlignItems::Center),
                )
                .padding(UiRect::all(px(0.0)))
                .variant(Variant::Text)
                .on_activate(move |world| {
                    open(world, hub, profile, None, None);
                }),
            ))
            .align(AlignItems::Center)
            .boxed(),
        );
    }
    parts.push(profile::history_form(
        hub,
        profile,
        drawn.address.clone(),
        drawn.name.clone(),
    ));
    details::section(
        Glyph::History,
        "History",
        save,
        column(parts).gap(2.0),
    )
}

/// What a history says while it is read, failed or has nothing.
fn state_note(drawn: &Drawn) -> Option<AnyView> {
    if drawn.waiting {
        return Some(note("Reading its history").boxed());
    }
    if let Some(why) = &drawn.failed {
        return Some(label(why.clone()).tone(Tone::Critical).boxed());
    }
    (drawn.lines.is_empty())
        .then(|| note("No commit matches.").boxed())
}

/// `profile`'s History page in `hub`.
pub(in crate::hub) fn page(hub: Entity, profile: Entity) -> AnyView {
    let name = derived(move |world: &World| {
        world.get::<Profile>(profile).map(|p| p.0.name.clone())
    })
    .when(hamlet_core::fynix::every_frame());
    with_cx(move |cx| {
        let gap = cx.theme().space.section;
        column((
            keyed(name, move |name| {
                let name = name.clone().unwrap_or_default();
                // Stretched across the page, so the path wraps only
                // where it does not fit.
                column((crumbs(vec![
                    crumb("Realm", move |world| {
                        show(world, hub, Showing::Realm);
                    })
                    .boxed(),
                    crumb_slash().boxed(),
                    crumb("City", move |world| {
                        show(world, hub, Showing::Realm);
                        rail::turn(world, hub, rail::Tab::City);
                    })
                    .boxed(),
                    crumb_slash().boxed(),
                    crumb(name, move |world| {
                        show(world, hub, Showing::Profile(profile));
                    })
                    .boxed(),
                    crumb_slash().boxed(),
                    crumb("History", move |world| {
                        change_view(world, hub, |view| {
                            view.picked = None;
                        });
                    })
                    .boxed(),
                ]),))
                .boxed()
            })
            .within(bare()),
            filters(hub, profile),
            keyed(
                derived(move |world: &World| {
                    drawn(world, hub, profile, Place::Page)
                })
                .when(moved(hub, profile)),
                move |drawn| match drawn {
                    Some(drawn) => page_body(hub, drawn.clone()),
                    None => note("That profile is not in the city.")
                        .boxed(),
                },
            )
            .within(filling()),
        ))
        .gap(gap)
        .fills_height()
        .tagged(Measured(hub))
    })
    .boxed()
}

/// A filter that is on or off, pressed to turn it.
fn toggle(
    which: Option<(Glyph, Ink)>,
    words: String,
    on: bool,
    agents: Vec<protocol::AgentId>,
    act: impl Fn(&mut World) + Send + Sync + 'static,
) -> AnyView {
    with_cx(move |cx| {
        let theme = cx.theme();
        let size = theme.text.small;
        let mut parts = Vec::new();
        if let Some((glyph_of, tinted)) = which {
            parts.push(
                glyph(glyph_of, size)
                    .tint(Some(ink(theme, tinted, &agents)))
                    .boxed(),
            );
        }
        parts.push(
            label(words.clone())
                .size(size)
                .tone(if on { Tone::Body } else { Tone::Faint })
                .wrap(false)
                .boxed(),
        );
        let (fill, edge) = if on {
            (theme.palette.accent_wash, theme.palette.accent_mark)
        } else {
            (Color::NONE, theme.palette.mark)
        };
        button(row(parts).gap(4.0).align(AlignItems::Center))
            .padding(UiRect::axes(px(8.0), px(3.0)))
            .fill(fill)
            .border(1.0)
            .border_color(edge)
            .radius(theme.space.round)
            .variant(Variant::Text)
    })
    .on_activate(act)
    .boxed()
}

/// The filters of the History page: by author, by line, versions
/// only, and by file.
fn filters(hub: Entity, profile: Entity) -> AnyView {
    let state = derived(move |world: &World| {
        let view = world
            .get::<HistoryView>(hub)
            .cloned()
            .unwrap_or_default();
        let agents = world
            .get::<Profile>(profile)
            .map(|p| p.0.agents.clone())
            .unwrap_or_default();
        let named = agents
            .iter()
            .map(|id| {
                agent_entity(world, *id).map_or_else(
                    || format!("agent#{}", id.0),
                    |entity| shown_of(world, entity),
                )
            })
            .collect::<Vec<_>>();
        (view, agents, named)
    })
    .when(hamlet_core::fynix::every_frame());
    let toggles = keyed(state, move |(view, agents, named)| {
        let authors = [
            (
                Author::Chief,
                Glyph::Hearth,
                Ink::Tone(Tone::Accent),
                "You",
            ),
            (
                Author::Agent,
                Glyph::HamletAgent,
                Ink::Tone(Tone::Body),
                "Agents",
            ),
            (
                Author::Hand,
                Glyph::Tower,
                Ink::Tone(Tone::Body),
                "Hand",
            ),
            (
                Author::Dream,
                Glyph::Moon,
                Ink::Tone(Tone::Merged),
                "Dreams",
            ),
            (
                Author::Realm,
                Glyph::Globe,
                Ink::Tone(Tone::Faint),
                "Realm",
            ),
        ];
        let mut parts = Vec::new();
        for (author, which, tinted, words) in authors {
            let on = !view.hidden_authors.contains(&author);
            parts.push(toggle(
                Some((which, tinted)),
                words.into(),
                on,
                agents.clone(),
                move |world| {
                    change_view(world, hub, |view| {
                        flip(&mut view.hidden_authors, author);
                    });
                },
            ));
        }
        let mut lines = vec![(Owner::Main, "main".to_string())];
        lines.extend(
            agents
                .iter()
                .copied()
                .map(Owner::Agent)
                .zip(named.iter().cloned()),
        );
        for (owner, words) in lines {
            let on = !view.hidden_lines.contains(&owner);
            parts.push(toggle(
                Some((Glyph::Merge, Ink::Line(owner))),
                words,
                on,
                agents.clone(),
                move |world| {
                    change_view(world, hub, |view| {
                        flip(&mut view.hidden_lines, owner);
                    });
                },
            ));
        }
        let only = view.versions_only;
        parts.push(toggle(
            Some((Glyph::Tag, Ink::Tone(Tone::Info))),
            "Versions".into(),
            only,
            agents.clone(),
            move |world| {
                change_view(world, hub, |view| {
                    view.versions_only = !view.versions_only;
                });
            },
        ));
        hamlet_core::ui::styles::buttons(parts).boxed()
    })
    .within(bare().grow(1.0).min_width(px(0.0)));
    let file = hinted(
        text_field(Binding::new(
            derived(move |world: &World| {
                world
                    .get::<HistoryView>(hub)
                    .map(|view| view.file.clone())
                    .unwrap_or_default()
            })
            .when(hamlet_core::fynix::every_frame()),
            move |world: &mut World, text: String| {
                change_view(world, hub, |view| view.file = text);
            },
        ))
        .min_width(px(160.0))
        .rules(text_input),
        "Filter by file",
    );
    with_cx(move |cx| {
        let gap = cx.theme().space.gap;
        column((
            row((
                glyph(Glyph::Filter, ICON).tone(Tone::Faint),
                toggles,
            ))
            .gap(gap)
            .align(AlignItems::Center),
            row((glyph(Glyph::Lens, ICON).tone(Tone::Faint), file))
                .gap(gap)
                .align(AlignItems::Center),
        ))
        .gap(gap / 2.0)
    })
    .boxed()
}

fn flip<T: PartialEq>(all: &mut Vec<T>, one: T) {
    match all.iter().position(|had| *had == one) {
        Some(at) => {
            all.remove(at);
        }
        None => all.push(one),
    }
}

fn page_body(hub: Entity, drawn: Drawn) -> AnyView {
    let wide = drawn.view.wide;
    let graph = {
        let mut parts = Vec::from_iter(state_note(&drawn));
        for line in drawn.lines.clone() {
            parts.push(commit_row(hub, &drawn, line, wide));
        }
        if drawn.more {
            parts.push(note("Older commits are left out.").boxed());
        }
        parts.push(profile::history_form(
            hub,
            drawn.profile,
            drawn.address.clone(),
            drawn.name.clone(),
        ));
        scroll_area((column(parts).gap(0.0),))
    };
    match (&drawn.picked, wide) {
        (None, _) => graph.boxed(),
        (Some(picked), true) => row((
            column((graph,))
                .width(px(GRAPH_WIDTH))
                .shrink(0.0)
                .fills_height(),
            diff_pane(hub, &drawn, picked.clone(), DiffLayout::Split)
                .grow(1.0)
                .min_width(px(0.0)),
        ))
        .gap(16.0)
        .fills_height()
        .boxed(),
        (Some(picked), false) => diff_pane(
            hub,
            &drawn,
            picked.clone(),
            DiffLayout::Unified,
        )
        .boxed(),
    }
}

/// The head and files of what is picked, and their diffs.
fn diff_pane(
    hub: Entity,
    drawn: &Drawn,
    picked: Picked,
    layout: DiffLayout,
) -> impl View + FrameProps {
    let agents = drawn.agents.clone();
    let profile_address = drawn.address.clone();
    let can_dream = drawn.can.dream;
    let mut head = Vec::new();
    match picked.ahead {
        Some(count) => {
            if let Some(who) = picked.who.clone() {
                head.push(who_view(who, agents.clone()));
            }
            head.push(branch_title(
                picked.title.clone(),
                picked.of.clone(),
                agents.clone(),
            ));
            head.push(
                row((
                    glyph(Glyph::Ahead, ICON).tone(Tone::Attention),
                    label(format!("{count} ahead of main"))
                        .tone(Tone::Attention)
                        .wrap(false),
                ))
                .gap(4.0)
                .align(AlignItems::Center)
                .boxed(),
            );
            head.push(frame().grow(1.0).boxed());
            if can_dream {
                head.push(
                    tinted_action(
                        StatusKind::Merged,
                        Glyph::Moon,
                        "Dream",
                        move |world| {
                            profile::tell_hand(
                                world,
                                format!("/dream {profile_address}"),
                            );
                        },
                    )
                    .tooltip(|| {
                        note(
                            "Brings home what its agents learned, \
                             and tidies its memory",
                        )
                    })
                    .boxed(),
                );
            }
        }
        None => {
            head.push(label(picked.title.clone()).bold(true).boxed());
            if let Some(who) = picked.who.clone() {
                head.push(who_view(who, agents.clone()));
            }
            head.push(
                label(picked.when.clone())
                    .tone(Tone::Faint)
                    .wrap(false)
                    .boxed(),
            );
            head.push(
                label(picked.short.clone())
                    .tone(Tone::Faint)
                    .wrap(false)
                    .tagged(
                        hamlet_core::ui::widgets::platform::MonoText,
                    )
                    .boxed(),
            );
        }
    }
    head.push(hamlet_core::ui::styles::icon_button(
        Glyph::Cross,
        "Close",
        move |world| {
            change_view(world, hub, |view| view.picked = None);
        },
    ));
    let mut parts = vec![
        row(head)
            .gap(8.0)
            .align(AlignItems::Center)
            .tagged(hamlet_core::ui::widgets::platform::Wraps)
            .boxed(),
    ];
    match picked.diff {
        None | Some(Read::Waiting) => {
            parts.push(note("Reading the changes").boxed());
        }
        Some(Read::Failed(why)) => {
            parts.push(label(why).tone(Tone::Critical).boxed());
        }
        Some(Read::Got(diff)) => {
            if diff.files.is_empty() {
                parts.push(note("It changes no file.").boxed());
            }
            for file in diff.files {
                parts.push(file_view(file, layout));
            }
        }
    }
    column((scroll_area((column(parts).gap(12.0),)),)).fills_height()
}

fn branch_title(
    name: String,
    _of: protocol::DiffOf,
    agents: Vec<protocol::AgentId>,
) -> AnyView {
    with_cx(move |cx| {
        let theme = cx.theme();
        let colour = match &_of {
            protocol::DiffOf::Agent(agent) => {
                line_colour(theme, Owner::Agent(*agent), &agents)
            }
            protocol::DiffOf::Commit(_) => theme.palette.text,
        };
        rich(vec![Span::new(name.clone()).color(colour).bold()])
            .wrap(false)
    })
    .boxed()
}

/// One file of a diff: its path and counts, then its lines.
fn file_view(
    file: protocol::DiffFile,
    layout: DiffLayout,
) -> AnyView {
    let (body, added, removed) = match file.text {
        protocol::DiffText::Text { before, after } => {
            let rows = file_rows(
                before.as_deref(),
                after.as_deref(),
                CONTEXT,
            );
            let (mut added, mut removed) = (0, 0);
            for row in &rows {
                if let hamlet_core::ui::widgets::diff::DiffRow::Line(
                    line,
                ) = row
                {
                    match line.mark {
                        hamlet_core::ui::widgets::diff::DiffMark::Added => added += 1,
                        hamlet_core::ui::widgets::diff::DiffMark::Removed => removed += 1,
                        hamlet_core::ui::widgets::diff::DiffMark::Same => {}
                    }
                }
            }
            (diff_view(rows, layout), added, removed)
        }
        protocol::DiffText::Binary => {
            (note("Not text.").boxed(), 0, 0)
        }
        protocol::DiffText::Large => {
            (note("Too large to show.").boxed(), 0, 0)
        }
    };
    let path = file.path;
    with_cx(move |cx| {
        let theme = cx.theme();
        let size = theme.text.small;
        let mut counts = Vec::new();
        if added > 0 {
            counts.push(
                label(format!("+{added}"))
                    .size(size)
                    .tone(Tone::Success)
                    .wrap(false)
                    .boxed(),
            );
        }
        if removed > 0 {
            counts.push(
                label(format!("-{removed}"))
                    .size(size)
                    .tone(Tone::Critical)
                    .wrap(false)
                    .boxed(),
            );
        }
        column((
            row((
                row((one_line(label(path).size(size)).tagged(
                    hamlet_core::ui::widgets::platform::MonoText,
                ),))
                .grow(1.0)
                .min_width(px(0.0)),
                row(counts).gap(6.0),
            ))
            .gap(8.0)
            .align(AlignItems::Center)
            .padding(UiRect::axes(px(10.0), px(6.0)))
            .fill(theme.palette.card),
            body,
        ))
        .gap(0.0)
        .border(1.0)
        .border_color(theme.palette.hairline)
        .radius(theme.space.round)
    })
    .boxed()
}

/// The commits of `agent`'s branch that `profile`'s `main` lacks, and
/// how many files they change, once its history is read.
pub(in crate::hub) fn ahead_of(
    world: &World,
    profile: protocol::ProfileId,
    agent: protocol::AgentId,
) -> Option<(usize, usize)> {
    let Some(Read::Got(history)) =
        world.resource::<Histories>().history(profile)
    else {
        return None;
    };
    let ahead = lanes::ahead(history);
    let commits = ahead.get(&agent)?;
    let mut files = history
        .commits
        .iter()
        .filter(|commit| commits.contains(&commit.id))
        .flat_map(|commit| commit.paths.iter())
        .collect::<Vec<_>>();
    files.sort();
    files.dedup();
    Some((commits.len(), files.len()))
}

/// Where an agent's branch stands, as its chip says it.
#[derive(Clone, PartialEq, Debug)]
pub(in crate::hub) struct Branch {
    pub profile: Entity,
    pub agent: protocol::AgentId,
    pub address: String,
    /// Its commits that `main` lacks.
    pub ahead: usize,
    pub pin: Option<String>,
    /// The versions it may be pinned to, newest first; none when it
    /// may not be pinned.
    pub versions: Vec<String>,
}

/// What an agent's chip menu does.
#[derive(Clone, PartialEq, Debug)]
enum ChipChoice {
    Changes,
    /// A pin at a version, or `main` to follow it again.
    Pin(String),
}

/// `branch` as a chip: ahead of `main`, pinned or at its latest, with
/// a menu to see its changes and to pin it.
pub(in crate::hub) fn standing_chip(
    hub: Entity,
    branch: Branch,
) -> AnyView {
    let pinned = branch.pin.as_deref().map(profile::short);
    let (kind, words) = match (branch.ahead, pinned) {
        (0, Some(pin)) => (StatusKind::Info, format!("pinned {pin}")),
        (0, None) => (StatusKind::Success, "latest".into()),
        (ahead, None) => {
            (StatusKind::Attention, format!("{ahead} ahead"))
        }
        (ahead, Some(pin)) => (
            StatusKind::Attention,
            format!("{ahead} ahead, pinned {pin}"),
        ),
    };
    let mut entries = Vec::<(MenuEntry, Option<ChipChoice>)>::new();
    if branch.ahead > 0 {
        entries.push(("Changes".into(), Some(ChipChoice::Changes)));
    }
    if !branch.versions.is_empty() {
        entries.push((MenuEntry::section("Pin"), None));
    }
    for version in &branch.versions {
        entries.push((
            version.clone().into(),
            Some(ChipChoice::Pin(version.clone())),
        ));
    }
    if branch.pin.is_some() && !branch.versions.is_empty() {
        entries.push((
            "Unpin".into(),
            Some(ChipChoice::Pin("main".into())),
        ));
    }
    let (titles, choices): (Vec<_>, Vec<_>) =
        entries.into_iter().unzip();
    let choices = choices.into_iter().flatten().collect::<Vec<_>>();
    with_cx(move |cx| {
        let theme = cx.theme();
        let status = theme.palette.status.get(kind);
        menu_button(words, titles, move |world, at| {
            match choices.get(at) {
                Some(ChipChoice::Changes) => open(
                    world,
                    hub,
                    branch.profile,
                    Some(protocol::DiffOf::Agent(branch.agent)),
                    None,
                ),
                Some(ChipChoice::Pin(to)) => profile::tell_hand(
                    world,
                    format!("/pin {} {to}", branch.address),
                ),
                None => {}
            }
        })
        .padding(UiRect::axes(px(8.0), px(1.0)))
        .fill(status.fill)
        .border(theme.space.border)
        .border_color(status.mark)
        .radius(theme.text.small + 4.0)
        .toned(kind.tone())
    })
    .boxed()
}

/// The most of an agent's own commits its Branch section lists.
const BRANCH_ROWS: usize = 5;

/// An agent's branch as its sheet shows it.
#[derive(Clone, PartialEq, Debug)]
struct BranchShown {
    branch: Branch,
    lane: Option<usize>,
    /// Its commits that `main` lacks, newest first, with their ages.
    commits: Vec<(String, String)>,
    /// How many files they change.
    files: usize,
    may_dream: bool,
    profile_address: String,
}

fn branch_shown(world: &World, agent: Entity) -> Option<BranchShown> {
    let id = hamlet_core::client::realm::id_of(world, agent)?;
    let of =
        world.get::<hamlet_core::client::realm::OfProfile>(agent)?.0;
    let mut profiles = world.try_query::<(Entity, &Profile)>()?;
    let (profile, shown) = profiles
        .iter(world)
        .find(|(_, profile)| profile.0.id == of)
        .map(|(entity, profile)| (entity, profile.0.clone()))?;
    let histories = world.resource::<Histories>();
    let (commits, files, ahead) = match histories.history(of) {
        Some(Read::Got(history)) => {
            let own =
                lanes::ahead(history).remove(&id).unwrap_or_default();
            let now = now_ms();
            let mine = history
                .commits
                .iter()
                .filter(|commit| own.contains(&commit.id))
                .collect::<Vec<_>>();
            let mut paths = mine
                .iter()
                .flat_map(|c| c.paths.iter())
                .collect::<Vec<_>>();
            paths.sort();
            paths.dedup();
            (
                mine.iter()
                    .map(|c| (c.title.clone(), ago(now, c.at)))
                    .collect(),
                paths.len(),
                own.len(),
            )
        }
        _ => (
            Vec::new(),
            0,
            usize::from(
                world
                    .get::<hamlet_core::client::realm::Learned>(agent)
                    .is_some(),
            ),
        ),
    };
    let living = shown.left.is_none();
    let allowed = |name| {
        hamlet_core::client::realm::Actions::is_allowed(world, name)
    };
    let versions = if living && allowed("pin") {
        shown
            .versions
            .iter()
            .rev()
            .map(|v| v.name.clone())
            .collect()
    } else {
        Vec::new()
    };
    Some(BranchShown {
        branch: Branch {
            profile,
            agent: id,
            address: name_of(world, agent),
            ahead,
            pin: world.get::<Pin>(agent).map(|pin| pin.0.clone()),
            versions,
        },
        lane: shown.agents.iter().position(|agent| *agent == id),
        commits,
        files,
        may_dream: living && allowed("dream"),
        profile_address: profile_address(of),
    })
}

/// The Branch section of `agent`'s sheet in `hub`: where its branch
/// stands, and what it learned that its profile lacks.
pub(in crate::hub) fn branch_section(
    hub: Entity,
    agent: Entity,
) -> AnyView {
    let mut histories = hamlet_core::roll::moved::<Histories>();
    let mut agents = hamlet_core::roll::agents_moved();
    keyed(
        derived(move |world: &World| branch_shown(world, agent))
            .when(move |world: &World| {
                let read = histories(world);
                let rolled = agents(world);
                read || rolled
            }),
        move |shown| match shown {
            Some(shown) => branch_body(hub, shown.clone()),
            None => frame().boxed(),
        },
    )
    .within(bare())
    .boxed()
}

fn branch_body(hub: Entity, shown: BranchShown) -> AnyView {
    let mut parts = Vec::new();
    let BranchShown {
        branch,
        lane,
        commits,
        files,
        may_dream,
        profile_address,
    } = shown;
    let (profile, agent) = (branch.profile, branch.agent);
    let mut head = vec![standing_chip(hub, branch)];
    if files > 0 {
        let words = if files == 1 { "file" } else { "files" };
        head.push(
            label(format!("{files} {words}"))
                .tone(Tone::Faint)
                .wrap(false)
                .boxed(),
        );
    }
    head.push(frame().grow(1.0).boxed());
    if !commits.is_empty() {
        head.push(hamlet_core::ui::styles::action(
            Glyph::Eye,
            "Changes",
            move |world| {
                open(
                    world,
                    hub,
                    profile,
                    Some(protocol::DiffOf::Agent(agent)),
                    None,
                );
            },
        ));
        if may_dream {
            head.push(
                tinted_action(
                    StatusKind::Merged,
                    Glyph::Moon,
                    "Dream",
                    move |world| {
                        profile::tell_hand(
                            world,
                            format!("/dream {profile_address}"),
                        );
                    },
                )
                .tooltip(|| {
                    note(
                        "Brings home what its agents learned, and \
                         tidies its memory",
                    )
                })
                .boxed(),
            );
        }
    }
    parts.push(
        row(head)
            .gap(8.0)
            .align(AlignItems::Center)
            .tagged(hamlet_core::ui::widgets::platform::Wraps)
            .boxed(),
    );
    let more = commits.len().saturating_sub(BRANCH_ROWS);
    for (title, when) in commits.into_iter().take(BRANCH_ROWS) {
        parts.push(
            with_cx(move |cx| {
                let theme = cx.theme();
                let colour = lane
                    .map_or(theme.palette.mark, |at| theme.lane(at));
                row((
                    frame()
                        .width(px(7.0))
                        .height(px(7.0))
                        .radius(3.5)
                        .shrink(0.0)
                        .fill(colour),
                    row((one_line(label(title)),))
                        .grow(1.0)
                        .min_width(px(0.0)),
                    label(when)
                        .size(theme.text.small)
                        .tone(Tone::Faint)
                        .wrap(false),
                ))
                .gap(8.0)
                .align(AlignItems::Center)
            })
            .boxed(),
        );
    }
    if more > 0 {
        parts.push(note(format!("{more} more")).boxed());
    }
    details::section(
        Glyph::Ahead,
        "Branch",
        None,
        column(parts).gap(4.0),
    )
}

/// What a profile's history says of one of its files.
#[derive(Clone, PartialEq, Debug)]
struct FileNote {
    /// Who changed it last on `main`, and how long ago.
    last: Option<(Who, String)>,
    /// The newest version, when `main` changed the file since it.
    missing_from: Option<String>,
    /// The agents whose branches changed it since they left `main`.
    ahead: Vec<(String, Owner)>,
    agents: Vec<protocol::AgentId>,
}

fn file_note_of(
    world: &World,
    hub: Entity,
    path: &str,
) -> Option<FileNote> {
    let profile = super::profile_shown(world, hub)?;
    let shown = &world.get::<Profile>(profile)?.0;
    let Some(Read::Got(history)) =
        world.resource::<Histories>().history(shown.id)
    else {
        return None;
    };
    let owners = lanes::owners(history);
    let changes = |commit: &&protocol::HistoryCommit| {
        commit.paths.iter().any(|changed| changed == path)
    };
    let on_main = |commit: &&protocol::HistoryCommit| {
        owners.get(&commit.id) == Some(&Owner::Main)
    };
    let now = now_ms();
    let last =
        history.commits.iter().filter(on_main).find(changes).map(
            |commit| (who(world, &commit.by), ago(now, commit.at)),
        );
    let newest =
        history.commits.iter().enumerate().find_map(|(at, c)| {
            let version =
                history.versions.iter().find(|v| v.commit == c.id)?;
            Some((at, version.name.clone()))
        });
    let missing_from = newest.and_then(|(at, name)| {
        history.commits[..at]
            .iter()
            .filter(on_main)
            .any(|commit| changes(&commit))
            .then_some(name)
    });
    let ahead = lanes::ahead(history)
        .into_iter()
        .filter(|(_, commits)| {
            history
                .commits
                .iter()
                .filter(|commit| commits.contains(&commit.id))
                .any(|commit| changes(&commit))
        })
        .map(|(agent, _)| {
            let name = agent_entity(world, agent).map_or_else(
                || format!("agent#{}", agent.0),
                |entity| shown_of(world, entity),
            );
            (name, Owner::Agent(agent))
        })
        .collect();
    Some(FileNote {
        last,
        missing_from,
        ahead,
        agents: shown.agents.clone(),
    })
}

/// What the history of the profile `hub` shows says of its file at
/// `path`: who changed it last and when, whether its newest version
/// lacks it, and which agents changed it since.
pub(in crate::hub) fn file_note(
    hub: Entity,
    path: String,
) -> AnyView {
    let mut histories = hamlet_core::roll::moved::<Histories>();
    let mut minute = None;
    keyed(
        derived(move |world: &World| file_note_of(world, hub, &path))
            .when(move |world: &World| {
                let now = now_ms() / 60_000;
                let ticked = minute != Some(now);
                minute = Some(now);
                histories(world) || ticked
            }),
        |note| match note {
            Some(note) => file_note_view(note.clone()),
            None => frame().boxed(),
        },
    )
    .boxed()
}

fn file_note_view(note: FileNote) -> AnyView {
    with_cx(move |cx| {
        let theme = cx.theme();
        let size = theme.text.small;
        let mut parts = Vec::new();
        let badge = |which: Glyph,
                     words: String,
                     kind: StatusKind| {
            let status = theme.palette.status.get(kind);
            row((
                glyph(which, size).tone(kind.tone()),
                label(words).size(size).tone(kind.tone()).wrap(false),
            ))
            .gap(3.0)
            .align(AlignItems::Center)
            .padding(UiRect::axes(px(5.0), px(0.0)))
            .border(1.0)
            .border_color(status.mark)
            .radius(4.0)
            .shrink(0.0)
            .boxed()
        };
        if let Some(version) = &note.missing_from {
            parts.push(badge(
                Glyph::Tag,
                format!("not in {version}"),
                StatusKind::Warning,
            ));
        }
        for (name, _) in &note.ahead {
            parts.push(badge(
                Glyph::Ahead,
                name.clone(),
                StatusKind::Attention,
            ));
        }
        if let Some((by, when)) = &note.last {
            parts.push(
                glyph(by.glyph, size)
                    .tint(Some(ink(theme, by.ink, &note.agents)))
                    .boxed(),
            );
            parts.push(
                label(when.clone())
                    .size(size)
                    .tone(Tone::Faint)
                    .wrap(false)
                    .boxed(),
            );
        }
        row(parts).gap(6.0).align(AlignItems::Center).shrink(0.0)
    })
    .boxed()
}
