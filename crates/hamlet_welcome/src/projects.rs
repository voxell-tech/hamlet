//! The projects of other programs brought in as hamlets (C35).

use std::collections::BTreeSet;
use std::time::SystemTime;

use bevy::app::{App, Update};
use bevy::ecs::entity::Entity;
use bevy::ecs::observer::On;
use bevy::ecs::query::With;
use bevy::ecs::resource::Resource;
use bevy::ecs::schedule::IntoScheduleConfigs;
use bevy::ecs::schedule::common_conditions::resource_changed;
use bevy::ecs::system::{Commands, Local, Query, Res, ResMut};
use bevy::ecs::world::{FromWorld, World};
use bevy::ui::{AlignItems, UiRect, px};
use hamlet_core::client::ViewFolder;
use hamlet_core::client::imports::{
    BringIn, FindProjects, Found, Imports, Project,
};
use hamlet_core::client::realm::HamletId;
use hamlet_core::desktop::choose::{Choose, Chosen, What};
use hamlet_core::fynix::tokens::Tone;
use hamlet_core::fynix::views::{
    BehaviorExt, FrameProps, button, checkbox, column, frame, label,
    overlay, row,
};
use hamlet_core::fynix::{
    Binding, ScopedExt, ViewExt, derived, each, every_frame, keyed,
    resource,
};
use hamlet_core::toasts::Toast;
use hamlet_core::ui::styles::{
    self, ICON, Looks, description, good_action, lettered, link_row,
    note, note_rules,
};
use hamlet_core::ui::theme::StatusKind;
use hamlet_core::ui::widgets::effects::Variant;
use hamlet_core::ui::widgets::ellipsis::one_line;
use hamlet_core::ui::widgets::icons::{Glyph, glyph};
use hamlet_core::ui::{AnyView, View, with_cx};
use hamlet_core::welcome::OpenProjects;

use super::Welcome;
use super::pages::{footed, over, sheet};

/// The file that marks the projects as offered on this machine.
const OFFERED: &str = "projects-offered";
/// How far in a project's conversations stand under it.
const INDENT: f32 = 32.0;

pub(super) fn plugin(app: &mut App) {
    app.init_resource::<Projects>()
        .init_resource::<Asker>()
        .add_observer(chosen)
        .add_observer(
            |_: On<OpenProjects>, mut commands: Commands| {
                commands.queue(open);
            },
        )
        .add_systems(
            Update,
            (
                offer,
                toast_failures.run_if(resource_changed::<Imports>),
                forget_gone.run_if(resource_changed::<Imports>),
            ),
        );
}

/// The card of projects and what is picked on it.
#[derive(Resource, Default)]
pub struct Projects {
    pub open: bool,
    /// The conversations picked, by their key. None to begin with:
    /// the chief ticks what to bring in.
    picked: BTreeSet<String>,
    /// The projects whose conversations are listed, by their key.
    unfolded: BTreeSet<String>,
    /// Every project is listed.
    all: bool,
}

/// Whom the dialog an export is chosen in answers.
#[derive(Resource)]
struct Asker(Entity);

impl FromWorld for Asker {
    fn from_world(world: &mut World) -> Self {
        Self(world.spawn_empty().id())
    }
}

/// A row of the list: a project or one of its conversations.
#[derive(Clone, PartialEq)]
enum Line {
    Project {
        key: String,
        name: String,
        detail: String,
        picked: bool,
        unfolded: bool,
    },
    Conversation {
        key: String,
        title: String,
        detail: String,
        picked: bool,
    },
}

/// What names a project among those found.
fn project_key(project: &Project) -> String {
    project
        .folder
        .clone()
        .unwrap_or_else(|| project.name.clone())
}

/// What names a conversation among those found.
fn key(found: &Found) -> String {
    format!("{}:{}", found.source.word(), found.session)
}

/// The conversations of `project`, by their keys.
fn keys(project: &Project) -> impl Iterator<Item = String> + '_ {
    project.conversations.iter().map(key)
}

/// Removes the picks of conversations a new list does not hold, so
/// the count and Bring In never speak of what is not there.
fn forget_gone(
    imports: Res<Imports>,
    mut projects: ResMut<Projects>,
) {
    let held = imports
        .projects
        .iter()
        .flat_map(keys)
        .collect::<std::collections::HashSet<_>>();
    if projects.picked.iter().any(|key| !held.contains(key)) {
        projects.picked.retain(|key| held.contains(key));
    }
}

/// Opens the card on the projects of this machine.
pub fn open(world: &mut World) {
    *world.resource_mut::<Projects>() = Projects {
        open: true,
        ..Projects::default()
    };
    world.trigger(FindProjects { file: None });
}

fn close(world: &mut World) {
    world.resource_mut::<Projects>().open = false;
    // Offered once: closed, it opens again only from Settings.
    if let Some(folder) = world.get_resource::<ViewFolder>() {
        let _ = std::fs::write(folder.0.join(OFFERED), "");
    }
}

/// Opens the card once, when setup ends on a realm with no hamlet.
fn offer(
    welcome: Res<Welcome>,
    folder: Option<Res<ViewFolder>>,
    hamlets: Query<(), With<HamletId>>,
    mut was_open: Local<bool>,
    mut commands: Commands,
) {
    let ended = *was_open && !welcome.open && !welcome.adding;
    *was_open = welcome.open && !welcome.adding;
    // The file is looked for only then, not every frame.
    if ended
        && hamlets.is_empty()
        && folder
            .is_some_and(|folder| !folder.0.join(OFFERED).exists())
    {
        commands.queue(open);
    }
}

fn choose(world: &mut World) {
    let asker = world.resource::<Asker>().0;
    world.trigger(Choose {
        asker,
        what: What::Files,
    });
}

fn chosen(
    chosen: On<Chosen>,
    asker: Res<Asker>,
    mut projects: ResMut<Projects>,
    mut commands: Commands,
) {
    if chosen.asker != asker.0 {
        return;
    }
    if let Some(file) = chosen.paths.first() {
        projects.all = true;
        commands.trigger(FindProjects {
            file: Some(file.clone()),
        });
    }
}

/// Picks every conversation of the project `project`, or none.
fn pick_project(world: &mut World, project: &str, on: bool) {
    let Some(all) = world
        .resource::<Imports>()
        .projects
        .iter()
        .find(|found| project_key(found) == project)
        .map(|found| keys(found).collect::<Vec<_>>())
    else {
        return;
    };
    let mut projects = world.resource_mut::<Projects>();
    if on {
        projects.picked.extend(all);
    } else {
        for key in all {
            projects.picked.remove::<String>(&key);
        }
    }
}

fn pick(world: &mut World, key: &str, on: bool) {
    let mut projects = world.resource_mut::<Projects>();
    if on {
        projects.picked.insert(key.to_owned());
    } else {
        projects.picked.remove(key);
    }
}

fn unfold(world: &mut World, project: &str) {
    let mut projects = world.resource_mut::<Projects>();
    if !projects.unfolded.remove(project) {
        projects.unfolded.insert(project.to_owned());
    }
}

/// Brings in each project with its picked conversations.
fn bring(world: &mut World) {
    let picked = world.resource::<Projects>().picked.clone();
    let projects = world
        .resource::<Imports>()
        .projects
        .iter()
        .filter_map(|project| {
            let conversations = project
                .conversations
                .iter()
                .filter(|found| picked.contains(&key(found)))
                .cloned()
                .collect::<Vec<_>>();
            (!conversations.is_empty()).then(|| Project {
                conversations,
                ..project.clone()
            })
        })
        .collect::<Vec<_>>();
    if !projects.is_empty() {
        world.trigger(BringIn { projects });
        // Failures are toasted once the card is closed.
        close(world);
    }
}

/// Toasts each project not brought in while the card is closed.
fn toast_failures(
    imports: Res<Imports>,
    projects: Res<Projects>,
    mut commands: Commands,
    mut told: Local<usize>,
) {
    // A new bringing in begins its outcomes again.
    if imports.outcomes.len() < *told {
        *told = 0;
    }
    if projects.open {
        *told = imports.outcomes.len();
        return;
    }
    for outcome in &imports.outcomes[*told..] {
        if let Err(why) = &outcome.said {
            commands.trigger(Toast {
                kind: StatusKind::Danger,
                head: format!("{} was not brought in", outcome.name),
                line: why.clone(),
            });
        }
    }
    *told = imports.outcomes.len();
}

/// When `at` was, as a row of a conversation says it.
fn when(at: SystemTime) -> String {
    jiff::Zoned::try_from(at)
        .map(|at| at.strftime("%-d %b, %H:%M").to_string())
        .unwrap_or_default()
}

fn lines(world: &World) -> Vec<Line> {
    let projects = world.resource::<Projects>();
    let home = std::env::home_dir();
    let mut lines = Vec::new();
    for project in &world.resource::<Imports>().projects {
        let project_key = project_key(project);
        let picked = project
            .conversations
            .iter()
            .filter(|found| projects.picked.contains(&key(found)))
            .count();
        if !projects.all && !project.is_suggested() && picked == 0 {
            continue;
        }
        let count = project.conversations.len();
        let mut detail = match count {
            1 => format!("{picked} of 1 conversation"),
            count => format!("{picked} of {count} conversations"),
        };
        if let Some(folder) = &project.folder {
            let shown = home
                .as_deref()
                .and_then(|home| {
                    std::path::Path::new(folder)
                        .strip_prefix(home)
                        .ok()
                })
                .map_or_else(
                    || folder.clone(),
                    |under| format!("~/{}", under.display()),
                );
            detail.push_str(&format!(" · {shown}"));
        }
        let unfolded = projects.unfolded.contains(&project_key);
        lines.push(Line::Project {
            key: project_key,
            name: project.name.clone(),
            detail,
            picked: picked > 0,
            unfolded,
        });
        if !unfolded {
            continue;
        }
        for found in &project.conversations {
            let key = key(found);
            lines.push(Line::Conversation {
                picked: projects.picked.contains(&key),
                key,
                title: found.title.clone(),
                detail: format!(
                    "{} · {}",
                    found.source.name(),
                    when(found.modified)
                ),
            });
        }
    }
    lines
}

fn line_view(line: &Line) -> AnyView {
    match line.clone() {
        Line::Project {
            key,
            name,
            detail,
            picked,
            unfolded,
        } => {
            let picking = key.clone();
            let folding = key;
            // Unturned, the chevron points up.
            let turn = if unfolded { 180.0 } else { 270.0 };
            row((
                checkbox(Binding::new(picked, move |world, on| {
                    pick_project(world, &picking, on);
                })),
                button(
                    row((
                        column((
                            one_line(label(name).bold(true)),
                            column((one_line(label(detail)),))
                                .rules(note_rules),
                        ))
                        .gap(2.0)
                        .grow(1.0)
                        .min_width(px(0.0)),
                        glyph(Glyph::Chevron, ICON)
                            .tone(Tone::Dim)
                            .rotation(turn),
                    ))
                    .gap(8.0)
                    .align(AlignItems::Center)
                    .grow(1.0),
                )
                .grow(1.0)
                .min_width(px(0.0))
                .padding(UiRect::all(px(4.0)))
                .rules(link_row)
                .tagged(Variant::Default)
                .on_activate(move |world| unfold(world, &folding)),
            ))
            .gap(8.0)
            .align(AlignItems::Center)
            .boxed()
        }
        Line::Conversation {
            key,
            title,
            detail,
            picked,
        } => row((
            checkbox(Binding::new(picked, move |world, on| {
                pick(world, &key, on);
            })),
            column((
                one_line(label(title)),
                column((one_line(label(detail)),)).rules(note_rules),
            ))
            .gap(2.0)
            .grow(1.0)
            .min_width(px(0.0)),
        ))
        .gap(12.0)
        .padding(UiRect::left(px(INDENT)))
        .align(AlignItems::Center)
        .boxed(),
    }
}

/// What the card says over the list.
fn status() -> AnyView {
    keyed(
        derived(|world: &World| {
            let imports = world.resource::<Imports>();
            let all = imports.projects.len();
            let picked = world.resource::<Projects>().picked.len();
            let found = match (&imports.unread, imports.looking) {
                (_, true) => "Looking…".to_owned(),
                (Some(why), false) => why.clone(),
                (None, false) if all == 0 => "No projects found \
                                              from the last 30 days."
                    .to_owned(),
                (None, false) => format!(
                    "{picked} conversations picked from {all} \
                     projects"
                ),
            };
            let busy = imports
                .bringing
                .as_ref()
                .map(|name| format!("Bringing in {name}…"));
            let said = imports
                .outcomes
                .iter()
                .map(|outcome| match &outcome.said {
                    Ok(words) => (
                        Tone::Success,
                        format!("{}: {words}", outcome.name),
                    ),
                    Err(why) => (
                        Tone::Critical,
                        format!("{}: {why}", outcome.name),
                    ),
                })
                .collect::<Vec<_>>();
            (found, busy, said)
        })
        .when(every_frame()),
        |(found, busy, said)| {
            let mut shown = vec![note(found.clone()).boxed()];
            if let Some(busy) = busy {
                shown.push(
                    label(busy.clone()).tone(Tone::Dim).boxed(),
                );
            }
            for (tone, words) in said {
                shown.push(label(words.clone()).tone(*tone).boxed());
            }
            column(shown).gap(4.0).boxed()
        },
    )
    .within(column(()))
    .boxed()
}

/// The way between the suggested projects and every one.
fn review() -> AnyView {
    keyed(resource::<Projects, _>(|projects| projects.all), |all| {
        let text = if *all { "Show Suggested" } else { "Review All" };
        lettered(text)
            .variant(Variant::Text)
            .on_activate(|world| {
                let mut projects = world.resource_mut::<Projects>();
                projects.all = !projects.all;
            })
            .boxed()
    })
    .within(footed())
    .boxed()
}

fn page() -> AnyView {
    let head = column((
        styles::title("Bring in your projects"),
        description(
            "Each project Claude Code, Codex or pi worked on \
             becomes a hamlet working on its folder, and each \
             conversation picked an agent that carries it on. Open \
             a project to pick its conversations.",
        ),
    ))
    .gap(4.0);
    let body = column((
        status(),
        each(
            derived(lines).when(every_frame()),
            |line: &Line| line.clone(),
            line_view,
        )
        .within(column(()).gap(8.0)),
    ))
    .gap(12.0);
    let bring = keyed(
        derived(|world: &World| {
            let imports = world.resource::<Imports>();
            // Those picked may be of the list being replaced.
            (
                world.resource::<Projects>().picked.len(),
                imports.is_busy() || imports.looking,
            )
        })
        .when(every_frame()),
        |(picked, busy)| match (*picked, *busy) {
            (_, true) | (0, _) => frame().boxed(),
            (_, false) => good_action(Glyph::Plus, "Bring In", bring),
        },
    )
    .within(footed())
    .boxed();
    sheet(
        head,
        body,
        vec![
            review(),
            lettered("From an Export File")
                .variant(Variant::Text)
                .on_activate(choose)
                .boxed(),
            lettered("Close")
                .variant(Variant::Text)
                .on_activate(close)
                .boxed(),
            bring,
        ],
    )
}

/// The card, over the window while it is open.
pub fn view() -> impl View {
    keyed(resource::<Projects, _>(|projects| projects.open), |open| {
        if !*open {
            return frame().boxed();
        }
        with_cx(|cx| over(cx, page())).boxed()
    })
    .within(overlay(()))
}
