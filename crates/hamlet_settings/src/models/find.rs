//! A model chosen by a small search: the model in use, which opens
//! to a search field and the few models it finds.

use bevy::app::{App, Update};
use bevy::ecs::component::Component;
use bevy::ecs::entity::Entity;
use bevy::ecs::hierarchy::Children;
use bevy::ecs::resource::Resource;
use bevy::ecs::world::World;
use bevy::input_focus::{FocusCause, InputFocus};
use bevy::text::EditableText;
use bevy::ui::{AlignItems, UiRect, percent, px};
use hamlet_core::client::realm::Providers;
use hamlet_core::fynix::tokens::Tone;
use hamlet_core::fynix::views::{
    self, BehaviorExt, FrameProps, column, label, row,
};
use hamlet_core::fynix::{ScopedExt, ViewExt, derived, keyed};
use hamlet_core::roll::{either, moved};
use hamlet_core::ui::styles::{ICON, Tipped, bare, link_row, note};
use hamlet_core::ui::widgets::effects::Variant;
use hamlet_core::ui::widgets::ellipsis::one_line;
use hamlet_core::ui::widgets::icons::{Glyph, glyph};
use hamlet_core::ui::{AnyView, View, built};

use super::{
    Detail, ModelRow, Shelf, mark, model_row, model_title, narrowed,
    newest, provider_of,
};

/// How many models the search lists at once.
const LISTED: usize = 6;

pub(super) fn plugin(app: &mut App) {
    app.init_resource::<Finding>().add_systems(Update, focus);
}

/// Which search is open, and what is typed in it. One at a time.
#[derive(Resource, Default)]
pub(crate) struct Finding {
    open: Option<&'static str>,
    text: String,
    focus: bool,
}

/// The root of an open search, where its field is focused.
#[derive(Component)]
struct Found;

fn open(world: &mut World, key: &'static str) {
    *world.resource_mut::<Finding>() = Finding {
        open: Some(key),
        text: String::new(),
        focus: true,
    };
}

fn close(world: &mut World) {
    *world.resource_mut::<Finding>() = Finding::default();
}

/// Puts the focus in the field of a search just opened.
fn focus(world: &mut World) {
    if !world.resource::<Finding>().focus {
        return;
    }
    let Some(root) = world
        .query_filtered::<Entity, bevy::ecs::query::With<Found>>()
        .iter(world)
        .next()
    else {
        return;
    };
    let mut under = vec![root];
    while let Some(node) = under.pop() {
        if world.get::<EditableText>(node).is_some() {
            world
                .resource_mut::<InputFocus>()
                .set(node, FocusCause::Navigated);
            world.resource_mut::<Finding>().focus = false;
            return;
        }
        if let Some(children) = world.get::<Children>(node) {
            under.extend(children.iter());
        }
    }
}

/// The models the search lists: those holding every word typed, else
/// the newest.
fn listed(world: &World, text: &str) -> Vec<String> {
    let Some(shelf) = world.get_resource::<Shelf>() else {
        return Vec::new();
    };
    let all = shelf
        .models
        .iter()
        .map(|model| model.name.clone())
        .collect::<Vec<_>>();
    if text.trim().is_empty() {
        let newest = newest(world, &all, &[]);
        return all
            .into_iter()
            .filter(|name| newest.contains(name))
            .take(LISTED)
            .collect();
    }
    let (names, _, _) = narrowed(all.iter(), text, 0);
    names.into_iter().take(LISTED).collect()
}

/// The model in use as a button that opens the search; `blank` says
/// what none stands for.
fn closed(
    key: &'static str,
    now: &str,
    blank: &'static str,
) -> AnyView {
    let face = if now.is_empty() {
        one_line(label(blank).tone(Tone::Dim)).boxed()
    } else {
        let name = now.to_string();
        row((
            mark(provider_of(now), 16.0),
            one_line(label(
                derived(move |world: &World| {
                    model_title(world, &name)
                })
                .when(either(moved::<Shelf>(), moved::<Providers>())),
            )),
        ))
        .gap(8.0)
        .align(AlignItems::Center)
        .min_width(px(0.0))
        .boxed()
    };
    views::button(
        row((face, glyph(Glyph::Chevron, ICON).tone(Tone::Dim)))
            .gap(8.0)
            .align(AlignItems::Center),
    )
    .padding(UiRect::axes(px(8.0), px(4.0)))
    .rules(link_row)
    .tagged(Variant::Text)
    .tip("Change the model")
    .on_activate(move |world| open(world, key))
    .boxed()
}

/// The field and the models it finds, with `blank` as the first when
/// the choice may be given up.
fn opened(
    now: String,
    blank: Option<&'static str>,
    write: impl Fn(&mut World, &str) + Send + Sync + Clone + 'static,
) -> AnyView {
    // Built once, keeping its focus and text.
    let field = built(|cx| {
        let text = cx.world.resource::<Finding>().text.clone();
        cx.build(hamlet_core::ui::widgets::search::search(
            "Search models",
            text,
            |world, text| {
                let mut finding = world.resource_mut::<Finding>();
                if finding.text != text {
                    finding.text = text;
                }
            },
        ))
    });
    let list = keyed(
        derived({
            let now = now.clone();
            move |world: &World| {
                let text = world.resource::<Finding>().text.clone();
                (listed(world, &text), now.clone())
            }
        })
        .when(either(moved::<Finding>(), moved::<Shelf>())),
        move |(names, now)| {
            let mut rows = Vec::<AnyView>::new();
            if let Some(blank) = blank {
                let write = write.clone();
                rows.push(
                    views::button(label(blank).tone(Tone::Dim))
                        .padding(UiRect::axes(px(8.0), px(4.0)))
                        .rules(link_row)
                        .tagged(Variant::Text)
                        .on_activate(move |world| {
                            write(world, "");
                            close(world);
                        })
                        .boxed(),
                );
            }
            if names.is_empty() {
                rows.push(
                    note("No model holds those words.").boxed(),
                );
            }
            rows.extend(names.iter().map(|name| {
                let (write, chosen) = (write.clone(), name.clone());
                model_row(
                    ModelRow {
                        name: name.clone(),
                        picked: *name == *now,
                        tag: None,
                        end: None,
                        detail: Detail::Source,
                    },
                    move |world| {
                        write(world, &chosen);
                        close(world);
                    },
                )
            }));
            column(rows).gap(2.0).width(percent(100.0)).boxed()
        },
    )
    .within(bare());
    column((
        row((
            row((field,)).grow(1.0).min_width(px(0.0)),
            hamlet_core::ui::styles::action(
                Glyph::Cross,
                "Close",
                close,
            ),
        ))
        .gap(4.0)
        .align(AlignItems::Center),
        list,
    ))
    .gap(4.0)
    .width(percent(100.0))
    .tagged(Found)
    .boxed()
}

/// A model of the catalogue chosen by a small search. `key` names it
/// among the others, since one is open at a time; `read` is the model
/// now chosen, empty for none, and `write` takes the one picked, or
/// an empty name when `blank`, the words for none, is chosen.
pub(crate) fn find(
    key: &'static str,
    blank: Option<&'static str>,
    read: impl Fn(&World) -> String + Send + Sync + 'static,
    write: impl Fn(&mut World, &str) + Send + Sync + Clone + 'static,
) -> impl View {
    let state = derived(move |world: &World| {
        let finding = world.resource::<Finding>();
        (read(world), finding.open == Some(key))
    })
    .when(either(
        moved::<Finding>(),
        either(
            moved::<Shelf>(),
            moved::<hamlet_core::client::realm::Settings>(),
        ),
    ));
    keyed(state, move |(now, shown)| {
        if *shown {
            opened(now.clone(), blank, write.clone())
        } else {
            closed(key, now, blank.unwrap_or("None"))
        }
    })
    .within(bare())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn one_search_is_open_at_a_time() {
        let mut world = World::new();
        world.init_resource::<Finding>();
        open(&mut world, "lead");
        world.resource_mut::<Finding>().text = "son".into();
        open(&mut world, "worker");
        let finding = world.resource::<Finding>();
        assert_eq!(finding.open, Some("worker"));
        assert!(finding.text.is_empty());
        close(&mut world);
        assert_eq!(world.resource::<Finding>().open, None);
    }
}
