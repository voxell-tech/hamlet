//! The server's endpoints and model catalogue in Settings.

use bevy::ecs::world::World;
use bevy::ui::{AlignItems, px};
use hamlet_core::client::outbox::Outbox;
use hamlet_core::client::realm::{Providers, Settings};
use hamlet_core::fynix::views::{self, FrameProps, label, row};
use hamlet_core::fynix::{ViewExt, derived, keyed, resource};
use hamlet_core::protocol::client as protocol;
use hamlet_core::roll::{either, moved};
use hamlet_core::ui::styles::{
    Fills, ICON, action, bad_action, bare, beside, close,
    description, good_action, group, list, note,
};
use hamlet_core::ui::widgets::icons::Glyph;
use hamlet_core::ui::{AnyView, View};
use hamlet_core::welcome::OpenWelcome;

use super::{Asked, Role, SHOWN, Shelf, edit, mark};

fn remove(world: &mut World, name: &str) {
    let endpoints = world
        .resource::<Settings>()
        .0
        .endpoints
        .iter()
        .filter(|endpoint| endpoint.name != name)
        .map(|endpoint| protocol::Endpoint {
            name: endpoint.name.clone(),
            base_url: endpoint.base_url.clone(),
        })
        .collect();
    edit(world, |id| protocol::Edit::Settings {
        id,
        set: protocol::EditSettingsSet {
            endpoints: Some(endpoints),
            ..protocol::EditSettingsSet::default()
        },
    });
}

/// What a Remove takes away: an endpoint the chief added, or a
/// provider's sign-in or key.
#[derive(Clone)]
enum Gone {
    Endpoint(String),
    Provider(String),
}

impl Gone {
    /// The key `Shelf::removing` holds while its confirm is open.
    fn key(&self) -> String {
        match self {
            Self::Endpoint(name) => format!("endpoint:{name}"),
            Self::Provider(id) => id.clone(),
        }
    }

    fn take(&self, world: &mut World) {
        match self {
            Self::Endpoint(name) => {
                remove(world, name);
                world.resource_mut::<Shelf>().removing = None;
            }
            Self::Provider(id) => super::forget(world, id.clone()),
        }
    }
}

/// One endpoint or provider: its mark and name, a line under them,
/// Remove, which asks first, and `below`.
fn source(
    mark_of: &str,
    name: &str,
    under: Option<String>,
    gone: Gone,
    below: AnyView,
) -> AnyView {
    let (armed, asked) = (gone.key(), gone.key());
    let named = name.to_string();
    let (warning, plan) = match &gone {
        Gone::Endpoint(_) => (
            "Hamlet forgets its address and key.",
            views::frame().boxed(),
        ),
        Gone::Provider(id) => (
            "Hamlet forgets its sign-in or key.",
            crate::plans::plan_name(id.clone()),
        ),
    };
    close((
        beside((
            row((
                mark(mark_of, ICON),
                label(name.to_string()).bold(true),
                plan,
            ))
            .gap(8.0)
            .align(AlignItems::Center)
            .fills_width(),
            bad_action(Glyph::Gone, "Remove", move |world| {
                world.resource_mut::<Shelf>().removing =
                    Some(armed.clone());
            }),
        )),
        under.map_or_else(
            || views::frame().boxed(),
            |under| note(under).boxed(),
        ),
        keyed(
            resource::<Shelf, _>(move |shelf| {
                shelf.removing.as_deref() == Some(&*asked)
            }),
            move |asking| {
                if !*asking {
                    return views::frame().boxed();
                }
                let gone = gone.clone();
                close((
                    note(format!(
                        "Remove {named}? {warning} Agents on its \
                         models stop until you add it again."
                    )),
                    hamlet_core::ui::styles::buttons(vec![
                        bad_action(
                            Glyph::Gone,
                            "Yes, remove",
                            move |world| gone.take(world),
                        )
                        .boxed(),
                        action(Glyph::Back, "Keep", |world| {
                            world.resource_mut::<Shelf>().removing =
                                None;
                        })
                        .boxed(),
                    ]),
                ))
                .boxed()
            },
        )
        .within(bare()),
        below,
    ))
    .boxed()
}

/// An endpoint the chief added, such as a model server on this
/// machine, drawn as every provider is.
fn endpoint(endpoint: &protocol::SettingsViewEndpoints) -> AnyView {
    let key = if endpoint.key { "key set" } else { "no key" };
    source(
        &endpoint.name,
        &endpoint.name,
        Some(format!("{} · {key}", endpoint.base_url)),
        Gone::Endpoint(endpoint.name.clone()),
        views::frame().boxed(),
    )
}

/// A provider the server holds a sign-in or key for, over its plan's
/// limits once it reported them.
fn configured(id: &str, name: &str) -> AnyView {
    source(
        id,
        name,
        None,
        Gone::Provider(id.to_string()),
        crate::plans::of_provider(id.to_string()),
    )
}

/// The server's endpoints, configured providers and login entry.
pub fn endpoints() -> impl View {
    let sources = derived(|world: &World| {
        (
            world.resource::<Settings>().0.endpoints.clone(),
            world
                .resource::<Providers>()
                .0
                .iter()
                .filter(|provider| provider.configured)
                .map(|provider| {
                    (provider.id.clone(), provider.name.clone())
                })
                .collect::<Vec<_>>(),
        )
    })
    .when(either(moved::<Settings>(), moved::<Providers>()));
    let sources = keyed(sources, |(endpoints, providers)| {
        list(
            endpoints
                .iter()
                .map(endpoint)
                .chain(
                    providers
                        .iter()
                        .map(|(id, name)| configured(id, name)),
                )
                .collect::<Vec<_>>(),
        )
        .boxed()
    })
    .within(bare());
    group((
        description("Credentials stay on the server."),
        super::problem(),
        sources,
        row((good_action(Glyph::Plus, "Add Provider", |world| {
            world.trigger(OpenWelcome::AddProvider);
        }),)),
        super::connection::connection_test(),
    ))
}

/// Page `page` of the names holding every word of `narrow`, and the
/// pages.
pub fn narrowed<N: AsRef<str>>(
    names: impl Iterator<Item = N>,
    narrow: &str,
    page: usize,
) -> (Vec<String>, usize, usize) {
    let words = narrow.to_lowercase();
    let names = names
        .filter(|name| {
            let name = name.as_ref().to_lowercase();
            words.split_whitespace().all(|word| name.contains(word))
        })
        .map(|name| name.as_ref().to_string())
        .collect::<Vec<_>>();
    let pages = names.len().div_ceil(SHOWN).max(1);
    let page = page.min(pages - 1);
    let shown = names.into_iter().skip(page * SHOWN).take(SHOWN);
    (shown.collect(), page, pages)
}

/// Makes `model` the default of `role`; none for an agent or a worker
/// gives up its own. The lead's is the realm's, which the Hand speaks
/// with, and is checked once saved.
fn save_role(world: &mut World, role: Role, model: &str) {
    let id = world.resource_mut::<Outbox>().send(|id| {
        let model = Some(model.to_string());
        let set = match role {
            Role::Lead => protocol::EditSettingsSet {
                model,
                ..protocol::EditSettingsSet::default()
            },
            Role::Agent => protocol::EditSettingsSet {
                agent_model: model,
                ..protocol::EditSettingsSet::default()
            },
            Role::Worker => protocol::EditSettingsSet {
                worker_model: model,
                ..protocol::EditSettingsSet::default()
            },
        };
        protocol::ClientMessage::Edit(protocol::Edit::Settings {
            id,
            set,
        })
    });
    let asked = match role {
        Role::Lead => Asked::Default,
        Role::Agent | Role::Worker => Asked::Edit,
    };
    world.resource_mut::<Shelf>().requests.insert(id, asked);
}

/// The models the realm runs by default, each by a small search.
pub fn defaults() -> AnyView {
    let pick = |role: Role| {
        move |world: &mut World, model: &str| {
            save_role(world, role, model);
        }
    };
    let line = |words: &'static str, role: Role, blank| {
        beside((
            note(words),
            row((super::find::find(
                match role {
                    Role::Lead => "lead",
                    Role::Agent => "agent",
                    Role::Worker => "worker",
                },
                blank,
                move |world: &World| {
                    let settings = &world.resource::<Settings>().0;
                    match role {
                        Role::Lead => settings.model.clone(),
                        Role::Agent => settings.agent_model.clone(),
                        Role::Worker => settings.worker_model.clone(),
                    }
                },
                pick(role),
            ),))
            .grow(1.0)
            .min_width(px(0.0)),
        ))
    };
    group((
        line("Leads and the Hand", Role::Lead, None),
        line("Agents", Role::Agent, Some("Same as the lead")),
        line("Workers", Role::Worker, Some("Its starter's")),
    ))
    .boxed()
}
