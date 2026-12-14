//! Model choices sent as the chief's edits of limits.

use bevy::ecs::entity::Entity;
use bevy::ecs::world::World;
use bevy::ui::percent;
use bevy_fynix::views::{FrameProps, column, dropdown};
use bevy_fynix::{Binding, ViewExt, keyed};
use hamlet_client::realm::{Bylaws, Settings};
use hamlet_protocol::{Effort, client as protocol};
use hamlet_ui::styles::{bare, close, description, group, section};
use hamlet_ui::widgets::icons::Glyph;
use hamlet_ui::{View, built};

use super::{Defaults, Shelf, edit, model_name, newest};
use crate::roll::{agents_moved, either, hamlets_moved, moved};

pub(super) fn home_default(world: &World) -> String {
    world
        .get_resource::<Settings>()
        .map(|settings| settings.0.model.clone())
        .unwrap_or_default()
}

/// The realm's default, the newest generation of the catalogue, and
/// `now`.
pub(super) fn home_defaults(world: &World) -> Defaults {
    let settings = world.get_resource::<Settings>().map(|s| &s.0);
    Defaults {
        lead: settings.map(|s| s.model.clone()).unwrap_or_default(),
        agent: settings
            .map(|s| s.agent_model.clone())
            .unwrap_or_default(),
        worker: settings
            .map(|s| s.worker_model.clone())
            .unwrap_or_default(),
    }
}

fn offered(
    world: &World,
    models: &[protocol::Listed],
    default: &str,
    now: &str,
) -> Vec<String> {
    let all = models
        .iter()
        .map(|model| model.name.clone())
        .collect::<Vec<_>>();
    let newest = newest(world, &all, &[now.to_string()]);
    // The newest of each family first, then the rest, which a
    // dropdown can only show by listing them.
    let (first, rest): (Vec<_>, Vec<_>) = models
        .iter()
        .map(|model| model.name.as_str())
        .partition(|name| newest.contains(*name));
    let mut names = vec![default.to_string()];
    for name in first.into_iter().chain([now]).chain(rest) {
        if !names.iter().any(|known| known == name) {
            names.push(name.to_string());
        }
    }
    names.retain(|name| !name.is_empty());
    names
}

fn chooser(
    read: impl Fn(&World) -> String + Send + Sync + 'static,
    write: impl Fn(&mut World, &str) + Send + Sync + Clone + 'static,
) -> impl View {
    let options = bevy_fynix::derived(move |world: &World| {
        let now = read(world);
        let names = world
            .get_resource::<Shelf>()
            .map(|shelf| {
                offered(
                    world,
                    &shelf.models,
                    &home_default(world),
                    &now,
                )
            })
            .unwrap_or_default();
        (names, now)
    })
    .when(either(
        either(agents_moved(), hamlets_moved()),
        either(moved::<Shelf>(), moved::<Settings>()),
    ));
    keyed(options, move |(names, now)| {
        let at = names
            .iter()
            .position(|name| name == now)
            .unwrap_or(names.len());
        let (names, write, was) =
            (names.clone(), write.clone(), now.clone());
        dropdown(
            names
                .iter()
                .map(|name| model_name(name).to_string())
                .collect::<Vec<_>>(),
            Binding::new(at, move |world, chosen: usize| {
                if let Some(picked) =
                    names.get(chosen).filter(|picked| **picked != was)
                {
                    write(world, picked);
                }
            }),
            Glyph::Chevron.image(hamlet_ui::styles::ICON),
        )
        .width(percent(100.0))
        .max_width(percent(100.0))
        .boxed()
    })
    .within(bare())
}

fn whole(
    world: &mut World,
    hamlet: Entity,
    change: impl FnOnce(&mut protocol::Limits),
) {
    let Some(mut limits) =
        world.get::<Bylaws>(hamlet).map(|limits| limits.0.clone())
    else {
        return;
    };
    let Some(place) = world
        .get::<hamlet_client::realm::HamletId>(hamlet)
        .map(|place| place.0.clone())
    else {
        return;
    };
    change(&mut limits);
    let whole = crate::limits::whole_of(&limits);
    edit(world, |id| {
        protocol::Edit::Limits(protocol::EditLimits::Whole {
            id,
            hamlet: Some(place),
            reason: None,
            whole,
        })
    });
}

/// The efforts a chief can choose with their words, `unset` naming
/// none.
pub(crate) const fn efforts(
    unset: &'static str,
) -> [(Option<Effort>, &'static str); 8] {
    [
        (None, unset),
        (Some(Effort::Off), "Off"),
        (Some(Effort::Minimal), "Minimal"),
        (Some(Effort::Low), "Low"),
        (Some(Effort::Medium), "Medium"),
        (Some(Effort::High), "High"),
        (Some(Effort::XHigh), "Extra High"),
        (Some(Effort::Max), "Max"),
    ]
}

pub(crate) fn of_hamlet(hamlet: Entity) -> impl View {
    built(move |cx| {
        if cx.world.get::<Bylaws>(hamlet).is_none() {
            return cx.build(column(()));
        }
        let default = chooser(
            move |world| {
                world
                    .get::<Bylaws>(hamlet)
                    .and_then(|limits| limits.0.model.clone())
                    .unwrap_or_else(|| home_default(world))
            },
            move |world, model| {
                let chosen = (model != home_default(world))
                    .then(|| model.to_string());
                whole(world, hamlet, |limits| limits.model = chosen);
            },
        );
        cx.build(group((
            crate::overview::heading(
                Glyph::Chip,
                "Model this hamlet runs",
            ),
            super::problem(),
            close((section("Its default model"), default)),
            description(
                "Used when neither you nor the lead chose a model.",
            ),
        )))
    })
}
