//! The popup an agent's model, effort and tier are chosen in.

use std::cmp::Reverse;

use bevy::app::{App, Update};
use bevy::ecs::change_detection::DetectChangesMut;
use bevy::ecs::component::Component;
use bevy::ecs::entity::Entity;
use bevy::ecs::event::EntityEvent;
use bevy::ecs::hierarchy::{ChildOf, Children};
use bevy::ecs::observer::On;
use bevy::ecs::resource::Resource;
use bevy::ecs::system::{Query, ResMut};
use bevy::ecs::world::World;
use bevy::input::ButtonState;
use bevy::input::keyboard::{KeyCode, KeyboardInput};
use bevy::input_focus::tab_navigation::TabIndex;
use bevy::input_focus::{FocusCause, FocusedInput, InputFocus};
use bevy::math::Rect;
use bevy::text::EditableText;
use bevy::ui::{AlignItems, UiRect, percent, px};
use bevy::ui_widgets::popover::{
    PopoverAlign, PopoverPlacement, PopoverSide,
};
use hamlet_core::client::realm::{
    Account, Bylaws, Fast, Kind, LivesIn, OwnEffort, Parent,
    Settings, name_of,
};
use hamlet_core::fynix::shortcut::{
    CommandId, CommandSpec, Invoke, Layer, Scope, ScopeId, ScopeSpec,
    ShortcutAppExt,
};
use hamlet_core::fynix::tokens::{SurfaceTokens, Tone};
use hamlet_core::fynix::views::{
    BehaviorExt, FrameProps, TooltipExt, button, column, frame,
    label, menu_item, overlay, popup, row,
};
use hamlet_core::fynix::{
    Focused, ScopedExt, ViewExt, derived, every_frame, keyed, style,
};
use hamlet_core::protocol::{Effort, client as protocol};
use hamlet_core::remember::RememberAppExt;
use hamlet_core::ui::styles::{
    ICON, RailRow, description, hairline, note, radio, rail_icon,
    scroll_area, side_scroll, small_rules, upright,
};
use hamlet_core::ui::theme::HamletTheme;
use hamlet_core::ui::widgets::ellipsis::one_line;
use hamlet_core::ui::widgets::icons::{Glyph, glyph};
use hamlet_core::ui::widgets::keys::Keys;
use hamlet_core::ui::widgets::rect_of;
use hamlet_core::ui::widgets::switch::labelled_switch;
use hamlet_core::ui::{AnyView, Cx, View, kinds, with_cx};
use hamlet_settings::models::{
    Detail, ModelRow, Shelf, legend, mark, model_name, model_row,
    model_title, more_models, newest, over_rows, provider_name,
    provider_of, tag, title_of, version,
};
use serde::{Deserialize, Serialize};

use super::{Open, close};

/// The width of the providers down the side.
const RAIL: f32 = 40.0;

/// The least width of the search and its models.
const LIST: f32 = 230.0;

/// The width of the efforts and the tier.
const LEVELS: f32 = 190.0;

/// The room between the popup's parts, and about them.
const GAP: f32 = 8.0;
const PADDING: f32 = 16.0;

/// The popup's fixed height, so nothing moves under the pointer.
const TALL: f32 = 354.0;

/// The scope of the popup's keys, over the desks' own.
const MODELS: ScopeId = ScopeId("models");

pub(super) fn plugin(app: &mut App) {
    app.init_resource::<Picking>()
        .remember::<Favorites>("favorite_models")
        .remember::<LastSide>("model_side")
        .add_scope(ScopeSpec {
            id: MODELS,
            label: "Models",
            layer: Layer::Modal,
            active: None,
        })
        .add_observer(leave_search)
        .add_systems(Update, take_focus);
    for (id, label, key, run) in PICKED_BY_DIGIT {
        app.add_command(
            CommandSpec {
                id: CommandId(id),
                label,
                scope: MODELS,
                run,
                enabled: |_| true,
                repeat: false,
            },
            &[Keys::new(key).primary().chord()],
        );
    }
    for (id, label, key, run) in STEPS {
        app.add_command(
            CommandSpec {
                id: CommandId(id),
                label,
                scope: MODELS,
                run,
                enabled: |_| true,
                repeat: false,
            },
            &[Keys::new(key).chord()],
        );
    }
}

/// The keys that pick the first nine favourites.
const PICKED_BY_DIGIT: [(
    &str,
    &str,
    KeyCode,
    fn(&mut World, Invoke),
); 9] = [
    (
        "models.pick_1",
        "Favourite 1",
        KeyCode::Digit1,
        pick_at::<0>,
    ),
    (
        "models.pick_2",
        "Favourite 2",
        KeyCode::Digit2,
        pick_at::<1>,
    ),
    (
        "models.pick_3",
        "Favourite 3",
        KeyCode::Digit3,
        pick_at::<2>,
    ),
    (
        "models.pick_4",
        "Favourite 4",
        KeyCode::Digit4,
        pick_at::<3>,
    ),
    (
        "models.pick_5",
        "Favourite 5",
        KeyCode::Digit5,
        pick_at::<4>,
    ),
    (
        "models.pick_6",
        "Favourite 6",
        KeyCode::Digit6,
        pick_at::<5>,
    ),
    (
        "models.pick_7",
        "Favourite 7",
        KeyCode::Digit7,
        pick_at::<6>,
    ),
    (
        "models.pick_8",
        "Favourite 8",
        KeyCode::Digit8,
        pick_at::<7>,
    ),
    (
        "models.pick_9",
        "Favourite 9",
        KeyCode::Digit9,
        pick_at::<8>,
    ),
];

/// The arrows that move the focus between the popup's parts.
const STEPS: [(&str, &str, KeyCode, fn(&mut World, Invoke)); 2] = [
    (
        "models.left",
        "The part to the left",
        KeyCode::ArrowLeft,
        |world, _| step(world, -1),
    ),
    (
        "models.right",
        "The part to the right",
        KeyCode::ArrowRight,
        |world, _| step(world, 1),
    ),
];

/// The models the chief starred, by name, kept with the view.
#[derive(
    Resource, Default, Clone, PartialEq, Debug, Serialize, Deserialize,
)]
pub struct Favorites(pub Vec<String>);

/// The side of the popup the chief chose last, kept with the view.
#[derive(
    Resource, Default, Clone, PartialEq, Debug, Serialize, Deserialize,
)]
pub struct LastSide(pub String);

/// What the popup hangs from: the composer, or the chip alone.
#[derive(Component, Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) enum Hook {
    Chip,
    Composer,
}

/// The side of the popup chosen.
#[derive(Clone, PartialEq, Debug)]
enum Side {
    Favorites,
    Provider(String),
}

impl Side {
    /// The side `kept` names, as [`LastSide`] keeps it.
    fn of(kept: &str) -> Option<Self> {
        Some(match kept {
            "" => return None,
            "favorites" => Self::Favorites,
            provider => Self::Provider(provider.into()),
        })
    }

    fn kept(&self) -> String {
        match self {
            Self::Favorites => "favorites".into(),
            Self::Provider(provider) => provider.clone(),
        }
    }
}

/// The parts of the popup the arrows move between, left to right.
#[derive(Component, Clone, Copy, PartialEq, Eq, Debug)]
enum Part {
    Rail,
    Search,
    Levels,
}

const PARTS: [Part; 3] = [Part::Rail, Part::Search, Part::Levels];

/// On the efforts: the model they are of.
#[derive(Component)]
struct LevelsOf(String);

/// On the provider and effort chosen, which take their part's focus.
#[derive(Component)]
struct Chosen;

/// Where the focus is to go once it is there to take it.
#[derive(Clone, PartialEq, Debug)]
enum Want {
    Part(Part),
    /// The efforts of the model, once they are shown.
    Levels(String),
}

/// What is typed and chosen in the popup.
#[derive(Resource, Clone, PartialEq)]
pub(crate) struct Picking {
    search: String,
    side: Side,
    focus: Option<Want>,
    /// Whether a provider's older generations are listed too.
    more: bool,
}

impl Default for Picking {
    fn default() -> Self {
        Self {
            search: String::new(),
            side: Side::Favorites,
            focus: None,
            more: false,
        }
    }
}

/// Opens the popup of `agent`'s model with its search in focus.
pub fn open(world: &mut World, agent: Entity) {
    let last = world
        .get_resource::<LastSide>()
        .and_then(|last| Side::of(&last.0))
        .filter(|side| match side {
            Side::Favorites => !favourites(world).is_empty(),
            Side::Provider(id) => {
                providers(world).iter().any(|(at, _)| at == id)
            }
        });
    let side = if let Some(last) = last {
        last
    } else if world.resource::<Favorites>().0.is_empty() {
        let runs = now(world, agent).model;
        let providers = providers(world);
        providers
            .iter()
            .find(|(id, _)| id == provider_of(&runs))
            .or(providers.first())
            .map_or(Side::Favorites, |(id, _)| {
                Side::Provider(id.clone())
            })
    } else {
        Side::Favorites
    };
    *world.resource_mut::<Picking>() = Picking {
        search: String::new(),
        side,
        focus: Some(Want::Part(Part::Search)),
        more: false,
    };
    *world.resource_mut::<Open>() = Open::Model(agent);
}

/// Types `text` into the search of the popup open.
pub fn search(world: &mut World, text: &str) {
    world.resource_mut::<Picking>().search = text.to_string();
}

/// Every effort, weakest first.
const EFFORTS: [Effort; 7] = [
    Effort::Off,
    Effort::Minimal,
    Effort::Low,
    Effort::Medium,
    Effort::High,
    Effort::XHigh,
    Effort::Max,
];

/// An effort as a command names it.
const fn spelled(effort: Effort) -> &'static str {
    match effort {
        Effort::Off => "off",
        Effort::Minimal => "minimal",
        Effort::Low => "low",
        Effort::Medium => "medium",
        Effort::High => "high",
        Effort::XHigh => "xhigh",
        Effort::Max => "max",
    }
}

/// An effort in the chief's words.
pub(crate) const fn words(effort: Effort) -> &'static str {
    match effort {
        Effort::Off => "Off",
        Effort::Minimal => "Minimal",
        Effort::Low => "Low",
        Effort::Medium => "Medium",
        Effort::High => "High",
        Effort::XHigh => "Extra High",
        Effort::Max => "Max",
    }
}

/// How `agent` is named in a chief's command.
pub(super) fn address(world: &World, agent: Entity) -> String {
    match world.get::<Kind>(agent).map(|kind| kind.0) {
        Some(protocol::AgentKind::Hand) => "hand".into(),
        _ => name_of(world, agent),
    }
}

/// What `agent` runs now, and what it falls back to.
#[derive(Clone, PartialEq)]
struct Now {
    /// The model it runs, its own or the one it falls back to.
    model: String,
    /// The model it falls back to without one of its own.
    fallback: String,
    effort: Option<Effort>,
    /// The effort it falls back to without one of its own.
    realm_effort: Option<Effort>,
    fast: bool,
}

impl Now {
    /// The effort it thinks at on `card`, and its fallback.
    fn efforts(
        &self,
        card: Option<&protocol::Listed>,
    ) -> (Option<Effort>, Option<Effort>) {
        let fallback = self
            .realm_effort
            .or(card.and_then(|card| card.default_effort));
        (self.effort.or(fallback), fallback)
    }
}

/// The model of the agent whose popup is open, which no list hides.
fn now_model(world: &World) -> String {
    match world.get_resource::<Open>() {
        Some(Open::Model(agent)) => now(world, *agent).model,
        _ => String::new(),
    }
}

fn now(world: &World, agent: Entity) -> Now {
    let settings = world.get_resource::<Settings>();
    // The realm's default for its office, as the server reads it
    // (H29): a worker's worker model, an agent under a parent its
    // agent model, else the realm's model.
    let named = |pick: fn(&Settings) -> &str| {
        settings
            .map(pick)
            .filter(|model| !model.is_empty())
            .map(String::from)
    };
    let realm_model = named(|s| &s.0.model).unwrap_or_default();
    let office = match world.get::<Kind>(agent).map(|kind| kind.0) {
        Some(protocol::AgentKind::Worker) => {
            named(|s| &s.0.worker_model)
        }
        Some(protocol::AgentKind::Hamlet)
            if world.get::<Parent>(agent).is_some() =>
        {
            named(|s| &s.0.agent_model)
        }
        _ => None,
    }
    .unwrap_or(realm_model);
    let fallback = world
        .get::<LivesIn>(agent)
        .and_then(|lives| world.get::<Bylaws>(lives.0))
        .and_then(|limits| limits.0.model.clone())
        .unwrap_or(office);
    Now {
        model: world
            .get::<Account>(agent)
            .map(|account| account.model.clone())
            .filter(|model| !model.is_empty())
            .unwrap_or_else(|| fallback.clone()),
        fallback,
        effort: world.get::<OwnEffort>(agent).map(|own| own.0),
        realm_effort: settings.and_then(|settings| settings.0.effort),
        fast: world.get::<Fast>(agent).is_some(),
    }
}

/// The model `agent` runs, as the catalogue lists it.
pub(super) fn card_of(
    world: &World,
    agent: Entity,
) -> Option<protocol::Listed> {
    card(world, &now(world, agent).model)
}

/// The model `name` of the catalogue.
fn card(world: &World, name: &str) -> Option<protocol::Listed> {
    world
        .get_resource::<Shelf>()?
        .models
        .iter()
        .find(|model| model.name == name)
        .cloned()
}

/// Each provider of the catalogue, by its id and its name.
fn providers(world: &World) -> Vec<(String, String)> {
    let mut ids = world
        .get_resource::<Shelf>()
        .into_iter()
        .flat_map(|shelf| shelf.models.iter())
        .map(|model| provider_of(&model.name).to_string())
        .filter(|provider| !provider.is_empty())
        .collect::<Vec<_>>();
    ids.sort();
    ids.dedup();
    ids.into_iter()
        .map(|id| {
            let name = provider_name(world, &id);
            (id, name)
        })
        .collect()
}

/// How well `model` answers every word of `search`, best lowest.
/// Only a search over favourites matches the provider's name.
fn rank(
    world: &World,
    model: &str,
    search: &str,
    over_favorites: bool,
) -> Option<usize> {
    let names = [
        model_name(model).to_lowercase(),
        model_title(world, model).to_lowercase(),
    ];
    let whole = model.to_lowercase();
    let provider =
        provider_name(world, provider_of(model)).to_lowercase();
    // How well `word` answers `name`, best lowest.
    let answers = |name: &String, word: &str| {
        let starts_a_part = name
            .split(['-', '/', '.', '_', ' ', ':'])
            .any(|part| part.starts_with(word));
        if name == word {
            Some(0)
        } else if name.starts_with(word) {
            Some(1)
        } else if starts_a_part {
            Some(2)
        } else if name.contains(word) {
            Some(3)
        } else {
            None
        }
    };
    search.split_whitespace().try_fold(0, |sum, word| {
        let score = names
            .iter()
            .filter_map(|name| answers(name, word))
            .min()
            .or_else(|| {
                (whole.contains(word)
                    || (over_favorites && provider.contains(word)))
                .then_some(4)
            })?;
        Some(sum + score)
    })
}

/// The favourites the catalogue lists, in starred order.
fn favourites(world: &World) -> Vec<String> {
    let listed = |name: &&String| {
        world.get_resource::<Shelf>().is_some_and(|shelf| {
            shelf.models.iter().any(|model| model.name == **name)
        })
    };
    world
        .resource::<Favorites>()
        .0
        .iter()
        .filter(listed)
        .cloned()
        .collect()
}

/// The models the search finds of the side chosen, else those of
/// the side chosen: a provider's, or the favourites.
fn listed(world: &World) -> Vec<String> {
    let picking = world.resource::<Picking>();
    let search = picking.search.trim().to_lowercase();
    if !search.is_empty() {
        let over_favorites = matches!(picking.side, Side::Favorites);
        let names: Vec<String> = match &picking.side {
            Side::Favorites => favourites(world),
            Side::Provider(id) => of_provider(world, id),
        };
        let mut found = names
            .into_iter()
            .filter_map(|name| {
                let score =
                    rank(world, &name, &search, over_favorites)?;
                Some((score, name))
            })
            .collect::<Vec<_>>();
        found.sort_by_key(|(score, name)| {
            (*score, model_name(name).len())
        });
        return found.into_iter().map(|(_, name)| name).collect();
    }
    match &picking.side {
        Side::Favorites => favourites(world),
        Side::Provider(id) => {
            let models = of_provider(world, id);
            if picking.more {
                return models;
            }
            let newest = newest(world, &models, &[now_model(world)]);
            models
                .into_iter()
                .filter(|name| newest.contains(name))
                .collect()
        }
    }
}

/// The models of the provider `id`, its newest first.
fn of_provider(world: &World, id: &str) -> Vec<String> {
    let mut models = world
        .get_resource::<Shelf>()
        .into_iter()
        .flat_map(|shelf| shelf.models.iter())
        .map(|model| model.name.clone())
        .filter(|name| provider_of(name) == id)
        .collect::<Vec<_>>();
    models.sort_by_cached_key(|name| {
        Reverse(version(&model_title(world, name)))
    });
    models
}

/// Whether the provider side open has older generations than it
/// lists, else none; true once they are listed.
fn older(world: &World) -> Option<bool> {
    let picking = world.resource::<Picking>();
    let Side::Provider(id) = &picking.side else {
        return None;
    };
    if !picking.search.trim().is_empty() {
        return None;
    }
    let models = of_provider(world, id);
    let shown = newest(world, &models, &[now_model(world)]);
    (shown.len() < models.len()).then_some(picking.more)
}

/// Sets the model of `agent` to `model` and focuses its efforts.
fn choose(world: &mut World, agent: Entity, model: &str) {
    let to = address(world, agent);
    let given = if model == now(world, agent).fallback {
        "none"
    } else {
        model
    };
    crate::chat::command(world, format!("/model {to} {given}"));
    world.resource_mut::<Picking>().focus =
        Some(Want::Levels(model.to_string()));
}

fn pick_at<const N: usize>(world: &mut World, _: Invoke) {
    let Open::Model(agent) = *world.resource::<Open>() else {
        return;
    };
    if let Some(name) = favourites(world).get(N) {
        let name = name.clone();
        choose(world, agent, &name);
    }
}

fn set_effort(
    world: &mut World,
    agent: Entity,
    effort: Option<Effort>,
) {
    let to = address(world, agent);
    let effort = effort.map_or("none", spelled);
    crate::chat::command(world, format!("/effort {to} {effort}"));
}

/// The part the focus is in, the search when it is in none.
fn focused_part(world: &mut World) -> Part {
    let Some(mut at) = world.resource::<InputFocus>().get() else {
        return Part::Search;
    };
    loop {
        if let Some(part) = world.get::<Part>(at) {
            return *part;
        }
        match world.get::<ChildOf>(at) {
            Some(parent) => at = parent.parent(),
            None => return Part::Search,
        }
    }
}

/// Requests the focus in the part `by` places along from its own.
fn step(world: &mut World, by: isize) {
    let from = focused_part(world);
    let at = PARTS.iter().position(|part| *part == from).unwrap_or(1);
    let to = at.saturating_add_signed(by).min(PARTS.len() - 1);
    world.resource_mut::<Picking>().focus =
        Some(Want::Part(PARTS[to]));
}

/// Leaves the search with Left at its start or Right at its end.
fn leave_search(
    key: On<FocusedInput<KeyboardInput>>,
    texts: Query<&EditableText>,
    parents: Query<&ChildOf>,
    parts: Query<&Part>,
    mut picking: ResMut<Picking>,
) {
    let field = key.focused_entity;
    if key.event_target() != field
        || key.input.state != ButtonState::Pressed
    {
        return;
    }
    let in_search = parents
        .iter_ancestors(field)
        .any(|up| parts.get(up) == Ok(&Part::Search));
    let Ok(text) = texts.get(field) else {
        return;
    };
    if !in_search {
        return;
    }
    let caret = text.editor().raw_selection().text_range();
    let to = match key.input.key_code {
        KeyCode::ArrowLeft if caret == (0..0) => Part::Rail,
        KeyCode::ArrowRight
            if caret.start == text.value().to_string().len()
                && caret.is_empty() =>
        {
            Part::Levels
        }
        _ => return,
    };
    picking.focus = Some(Want::Part(to));
}

/// Sets the focus where it was requested once that is shown.
fn take_focus(world: &mut World) {
    let Some(want) = world.resource::<Picking>().focus.clone() else {
        return;
    };
    let root = match &want {
        Want::Part(part) => world
            .query::<(Entity, &Part)>()
            .iter(world)
            .find(|(_, at)| *at == part)
            .map(|(entity, _)| entity),
        Want::Levels(model) => world
            .query::<(Entity, &LevelsOf)>()
            .iter(world)
            .find(|(_, of)| of.0 == *model)
            .map(|(entity, _)| entity),
    };
    let Some(root) = root else {
        // A part not shown, such as a non-reasoning model's efforts.
        let shown =
            world.query::<&Part>().iter(world).next().is_some();
        if shown && matches!(want, Want::Part(_)) {
            world.resource_mut::<Picking>().focus = None;
        }
        return;
    };
    let mut under = vec![root];
    let mut first = None;
    let mut chosen = None;
    while let Some(node) = under.pop() {
        let world = &*world;
        if world.get::<Chosen>(node).is_some() {
            chosen = Some(node);
            break;
        }
        if first.is_none()
            && (world.get::<EditableText>(node).is_some()
                || world.get::<TabIndex>(node).is_some())
        {
            first = Some(node);
        }
        if let Some(children) = world.get::<Children>(node) {
            under.extend(children.iter().rev());
        }
    }
    let Some(node) = chosen.or(first) else {
        return;
    };
    world
        .resource_mut::<InputFocus>()
        .set(node, FocusCause::Navigated);
    world.resource_mut::<Picking>().focus = None;
}

/// The favourites and the providers down the popup's side.
fn rail() -> impl View {
    keyed(
        derived(|world: &World| {
            let picking = world.resource::<Picking>();
            let plans =
                world.get_resource::<hamlet_settings::plans::Plans>();
            // A plan that refuses or runs short says so beside its
            // provider.
            let providers = providers(world)
                .into_iter()
                .map(|(id, name)| {
                    let warns = plans
                        .and_then(|plans| plans.of(&id))
                        .and_then(|plan| {
                            hamlet_settings::plans::alert_of(
                                plan.reading.mood,
                            )
                            .map(
                                |kind| {
                                    (
                                        kind,
                                        plan.reading.sentence.clone(),
                                    )
                                },
                            )
                        });
                    (id, name, warns)
                })
                .collect::<Vec<_>>();
            (providers, picking.side.clone())
        })
        .when(every_frame()),
        |(providers, on)| {
            let tab = |side: Side, face: AnyView, name: String| {
                let chosen = *on == side;
                let state = if chosen {
                    RailRow::Chosen
                } else {
                    RailRow::Plain
                };
                let item = rail_icon(face, name, state).on_activate(
                    move |world| {
                        let mut picking =
                            world.resource_mut::<Picking>();
                        picking.side = side.clone();
                        picking.more = false;
                        picking.focus = Some(Want::Part(Part::Rail));
                        world
                            .resource_mut::<LastSide>()
                            .set_if_neq(LastSide(side.kept()));
                    },
                );
                if chosen {
                    item.tagged(Chosen).boxed()
                } else {
                    item.boxed()
                }
            };
            let mut tabs = vec![tab(
                Side::Favorites,
                glyph(Glyph::Star, ICON).boxed(),
                "Favourites".into(),
            )];
            tabs.push(
                with_cx(|cx| hairline(cx.theme().palette.hairline))
                    .boxed(),
            );
            for (id, name, warns) in providers {
                let face = match warns {
                    Some((kind, words)) => row((
                        mark(id, ICON),
                        hamlet_core::ui::styles::status_icon(
                            Glyph::Meter,
                            words.clone(),
                            *kind,
                        ),
                    ))
                    .gap(4.0)
                    .align(AlignItems::Center)
                    .boxed(),
                    None => mark(id, ICON),
                };
                tabs.push(tab(
                    Side::Provider(id.clone()),
                    face,
                    name.clone(),
                ));
            }
            row((
                side_scroll(RAIL, (column(tabs).gap(2.0),))
                    .tagged(Part::Rail),
                upright(),
            ))
            .gap(GAP)
            .align(AlignItems::Stretch)
            .boxed()
        },
    )
    .within(row(()))
}

/// A star that adds `name` to the favourites, or removes it.
fn star(name: String, at: Option<usize>) -> AnyView {
    let starred = at.is_some();
    let face = if starred {
        glyph(Glyph::Starred, ICON).tone(Tone::Body).opacity(1.0)
    } else {
        glyph(Glyph::Star, ICON).tone(Tone::Dim).opacity(0.5)
    };
    let said = match at.and_then(picks) {
        Some(keys) => {
            format!("Take off the favourites. {keys} picks it.")
        }
        None if starred => "Take off the favourites".to_string(),
        None => "Add to the favourites".to_string(),
    };
    button(face)
        .padding(UiRect::all(px(2.0)))
        .rules(hamlet_core::fynix::views::tint)
        .tooltip(move || note(said.clone()))
        .on_activate(move |world| {
            let mut favorites = world.resource_mut::<Favorites>();
            match favorites.0.iter().position(|kept| *kept == name) {
                Some(at) => {
                    favorites.0.remove(at);
                }
                None => favorites.0.push(name.clone()),
            }
        })
        .boxed()
}

/// The keys that pick the favourite at `at`.
fn picks(at: usize) -> Option<Keys> {
    let (_, _, key, _) = PICKED_BY_DIGIT.get(at)?;
    Some(Keys::new(*key).primary())
}

/// The keys that pick the favourite at `at`, as a small cap.
fn key_cap(at: usize) -> AnyView {
    match picks(at) {
        Some(keys) => kinds::chip((keys.view(),)).boxed(),
        None => frame().boxed(),
    }
}

/// What a list with no models in it says, and what to do about it.
fn nothing(title: &'static str, then: &'static str) -> AnyView {
    column((
        label(title).tone(Tone::Dim).bold(true).wrap(false),
        description(then),
    ))
    .gap(4.0)
    .padding(UiRect::axes(px(8.0), px(12.0)))
    .boxed()
}

/// The search and the models it finds.
fn models(agent: Entity, search: String) -> impl View {
    let search = hamlet_core::ui::widgets::search::search(
        "Search models",
        search,
        |world, text| {
            let mut picking = world.resource_mut::<Picking>();
            if picking.search != text {
                picking.search = text;
            }
        },
    );
    let list = keyed(
        derived(move |world: &World| {
            let picking = world.resource::<Picking>();
            let searching = !picking.search.trim().is_empty();
            (
                listed(world),
                now(world, agent),
                favourites(world),
                (!searching).then(|| picking.side.clone()),
                older(world),
                searching,
            )
        })
        .when(every_frame()),
        move |(models, now, favorites, side, older, searching)| {
            let searching = *searching;
            let side = if searching {
                side.clone().filter(|_| !favorites.is_empty())
            } else {
                side.clone()
            };
            if models.is_empty() {
                return match side {
                    None => nothing(
                        "No models found",
                        "Try another name, or part of one.",
                    ),
                    Some(Side::Favorites) => nothing(
                        "No favourites yet",
                        "Star a model to keep it here.",
                    ),
                    Some(Side::Provider(_)) => nothing(
                        "No models here",
                        "This provider lists no models yet.",
                    ),
                };
            }
            // A search of the favourites runs over every provider
            // they come from; a provider's search stays in it.
            let over = match side {
                None => {
                    over_rows("From every provider", Detail::Source)
                }
                Some(_) => frame().boxed(),
            };
            let side_shown = side.clone();
            let rows = models
                .iter()
                .map(|name| {
                    let at = favorites.iter().position(|f| f == name);
                    // Only favourites have keys.
                    let cap = match (&side_shown, at) {
                        (Some(Side::Favorites), Some(at)) => {
                            key_cap(at)
                        }
                        _ => frame().boxed(),
                    };
                    let end = row((cap, star(name.clone(), at)))
                        .gap(6.0)
                        .align(AlignItems::Center)
                        .boxed();
                    let picked = name.clone();
                    model_row(
                        ModelRow {
                            name: name.clone(),
                            picked: now.model == *name,
                            tag: (now.fallback == *name)
                                .then_some("Default"),
                            end: Some(end),
                            detail: Detail::Source,
                        },
                        move |world| choose(world, agent, &picked),
                    )
                })
                .collect::<Vec<_>>();
            let toggle = match *older {
                Some(more) => more_models(more, |world, more| {
                    world.resource_mut::<Picking>().more = more;
                }),
                None => frame().boxed(),
            };
            column((
                legend(Detail::Source),
                over,
                column(rows).gap(2.0),
                toggle,
            ))
            .gap(4.0)
            .width(percent(100.0))
            .boxed()
        },
    )
    .within(column(()).width(percent(100.0)));
    column((
        column((search,)).tagged(Part::Search),
        scroll_area((list,)),
    ))
    .gap(8.0)
    .width(px(LIST))
    .grow(1.0)
    .min_width(px(LIST))
}

/// The efforts the model can think at, its fallback tagged.
fn reasoning(agent: Entity) -> impl View {
    keyed(
        derived(move |world: &World| {
            let now = now(world, agent);
            let card = card(world, &now.model);
            (now, card)
        })
        .when(every_frame()),
        move |(now, card)| {
            let head = column((
                label("Reasoning")
                    .tone(Tone::Faint)
                    .bold(true)
                    .wrap(false)
                    .rules(small_rules),
                one_line(label(format!(
                    "for {}",
                    card.as_ref().map_or_else(
                        || model_name(&now.model).to_string(),
                        title_of,
                    )
                )))
                .rules(hamlet_core::ui::styles::note_rules),
            ))
            .gap(2.0)
            .padding(UiRect::axes(px(8.0), px(4.0)));
            let efforts = match card {
                Some(card) if !card.efforts.is_empty() => {
                    card.efforts.clone()
                }
                _ => EFFORTS.to_vec(),
            };
            if efforts == [Effort::Off] {
                return column((
                    head,
                    column((description(
                        "This model does not reason.",
                    ),))
                    .padding(UiRect::axes(px(8.0), px(4.0))),
                ))
                .gap(4.0)
                .boxed();
            }
            let (on, fallback) = now.efforts(card.as_ref());
            let levels = efforts
                .into_iter()
                .map(|effort| {
                    let is_fallback = fallback == Some(effort);
                    let default = if is_fallback {
                        tag("Default")
                    } else {
                        frame().boxed()
                    };
                    let item = menu_item(
                        row((
                            radio(on == Some(effort)),
                            label(words(effort)).wrap(false),
                            default,
                        ))
                        .gap(8.0)
                        .align(AlignItems::Center)
                        .width(percent(100.0)),
                    )
                    .rules(level_look)
                    .on_activate(move |world| {
                        let chosen = (!is_fallback).then_some(effort);
                        set_effort(world, agent, chosen);
                    });
                    if on == Some(effort) {
                        item.tagged(Chosen).boxed()
                    } else {
                        item.boxed()
                    }
                })
                .collect::<Vec<_>>();
            column((
                head,
                column(levels)
                    .gap(2.0)
                    .tagged(Part::Levels)
                    .tagged(LevelsOf(now.model.clone())),
            ))
            .gap(4.0)
            .boxed()
        },
    )
    .within(column(()))
}

/// An effort's style, highlighted under the pointer or the focus.
fn level_look(cx: &mut Cx) {
    style::<HamletTheme>()
        .when::<Focused>(|s| s.fill(SurfaceTokens::menu_hover))
        .apply(cx);
}

/// Standard or fast, for a model whose provider has a fast tier.
fn tier(agent: Entity) -> impl View {
    keyed(
        derived(move |world: &World| {
            let now = now(world, agent);
            let offered =
                card(world, &now.model).is_some_and(|card| card.fast);
            (offered, now.fast)
        })
        .when(every_frame()),
        move |(offered, fast)| {
            if !*offered {
                return frame().boxed();
            }
            let fast = *fast;
            column((
                with_cx(|cx| hairline(cx.theme().palette.hairline)),
                column((label("Speed")
                    .tone(Tone::Faint)
                    .bold(true)
                    .wrap(false)
                    .rules(small_rules),))
                .padding(UiRect::axes(px(8.0), px(0.0))),
                column((
                    labelled_switch(
                        "Fast",
                        fast,
                        move |world, on| {
                            let to = address(world, agent);
                            let on = if on { "on" } else { "off" };
                            crate::chat::command(
                                world,
                                format!("/fast {to} {on}"),
                            );
                        },
                    ),
                    description(
                        "Quicker replies, at a higher price.",
                    ),
                ))
                .gap(4.0)
                .padding(UiRect::horizontal(px(8.0))),
            ))
            .gap(8.0)
            .boxed()
        },
    )
    .within(column(()))
}

/// Above the composer, on its left edge, then its right.
fn above() -> Vec<PopoverPlacement> {
    use PopoverAlign::{End, Start};
    use PopoverSide::{Bottom, Top};
    [(Top, Start), (Top, End), (Bottom, Start), (Bottom, End)]
        .into_iter()
        .map(|(side, align)| PopoverPlacement {
            side,
            align,
            gap: 6.0,
        })
        .collect()
}

/// The composer's rect, in whole pixels so a fraction rebuilds
/// nothing.
fn hook(world: &World) -> Option<Rect> {
    let mut hooks = world.try_query::<(Entity, &Hook)>()?;
    let (chip, rect) = hooks
        .iter(world)
        .filter(|(_, hook)| **hook == Hook::Chip)
        .find_map(|(chip, _)| {
            let rect = rect_of(world, chip)?;
            (rect.width() > 0.0).then_some((chip, rect))
        })?;
    let rect = std::iter::successors(Some(chip), |at| {
        world.get::<ChildOf>(*at).map(ChildOf::parent)
    })
    .find(|at| world.get::<Hook>(*at) == Some(&Hook::Composer))
    .and_then(|bar| rect_of(world, bar))
    .unwrap_or(rect);
    Some(Rect::new(
        rect.min.x.round(),
        rect.min.y.round(),
        rect.max.x.round(),
        rect.max.y.round(),
    ))
}

/// The popup of `agent`'s model, over the composer.
pub(super) fn picker(agent: Entity) -> impl View {
    keyed(derived(hook).when(every_frame()), move |hook| {
        let Some(hook) = *hook else {
            return frame().boxed();
        };
        let fixed = RAIL + LEVELS + 2.0 + 5.0 * GAP + 2.0 * PADDING;
        let wide = hook.width().max(fixed + LIST);
        with_cx(move |cx| {
            let search =
                cx.world.resource::<Picking>().search.clone();
            let body = row((
                rail(),
                models(agent, search),
                upright(),
                side_scroll(
                    LEVELS,
                    (column((reasoning(agent), tier(agent)))
                        .gap(GAP),),
                )
                .shrink(0.0),
            ))
            .gap(GAP)
            .align(AlignItems::Stretch)
            .height(percent(100.0))
            .tagged(Scope(MODELS));
            popup(hook, (body,))
                .placements(above())
                .on_dismiss(|world, _| close(world))
                .width(px(wide))
                .height(px(TALL))
                .padding(UiRect::all(px(PADDING)))
        })
        .boxed()
    })
    .within(overlay(()))
}

/// On the name of the model in the composer's chip.
#[derive(Component)]
pub(crate) struct ChipName;

/// The composer's chip of the model `agent` runs.
pub(crate) fn chip(agent: Entity) -> impl View {
    keyed(
        derived(move |world: &World| {
            let now = now(world, agent);
            let card = card(world, &now.model);
            let reasons = card
                .as_ref()
                .is_none_or(|card| card.efforts != [Effort::Off]);
            let effort =
                now.efforts(card.as_ref()).0.filter(|_| reasons);
            let title = model_title(world, &now.model);
            (now, effort, title)
        })
        .when(every_frame()),
        |(now, effort, title)| {
            let name = if now.model.is_empty() {
                "Default model".to_string()
            } else {
                title.clone()
            };
            let mut parts = vec![
                mark(provider_of(&now.model), ICON),
                one_line(label(name)).tagged(ChipName).boxed(),
            ];
            if let Some(effort) = effort {
                parts.push(
                    label(format!("· {}", words(*effort)))
                        .wrap(false)
                        .tone(Tone::Dim)
                        .boxed(),
                );
            }
            if now.fast {
                parts.push(
                    glyph(Glyph::Fast, 12.0)
                        .tone(Tone::Accent)
                        .boxed(),
                );
            }
            let mut said = vec![if now.model.is_empty() {
                "The default model".to_string()
            } else {
                now.model.clone()
            }];
            if let Some(effort) = effort {
                said.push(format!("{} reasoning", words(*effort)));
            }
            if now.fast {
                said.push("fast".into());
            }
            let said = said.join(" · ");
            row(parts)
                .gap(6.0)
                .align(AlignItems::Center)
                .min_width(px(0.0))
                .tooltip(move || note(said.clone()))
                .boxed()
        },
    )
    .within(row(()).min_width(px(0.0)))
}

#[cfg(test)]
mod tests {
    use bevy::app::App;
    use bevy::input::keyboard::Key;
    use bevy::input_focus::InputDispatchPlugin;
    use bevy::math::Vec2;
    use bevy::window::{PrimaryWindow, Window};
    use hamlet_core::client::outbox::Outbox;
    use hamlet_core::client::realm;
    use hamlet_core::testing::press;

    use super::*;
    use crate::testing::panel_app;

    /// The part the focus is in, and whether the focus is anywhere.
    fn focus_in(app: &mut App) -> Option<Part> {
        let world = app.world_mut();
        world.resource::<InputFocus>().get()?;
        Some(focused_part(world))
    }

    fn arrow(app: &mut App, window: Entity, key: KeyCode) {
        let logical_key = match key {
            KeyCode::ArrowLeft => Key::ArrowLeft,
            _ => Key::ArrowRight,
        };
        app.world_mut().write_message(KeyboardInput {
            key_code: key,
            logical_key,
            state: ButtonState::Pressed,
            text: None,
            repeat: false,
            window,
        });
        app.update();
        app.world_mut().write_message(KeyboardInput {
            key_code: key,
            logical_key: Key::Unidentified(
                bevy::input::keyboard::NativeKey::Unidentified,
            ),
            state: ButtonState::Released,
            text: None,
            repeat: false,
            window,
        });
        app.update();
    }

    #[test]
    fn arrows_move_between_the_parts_and_a_pick_moves_to_its_efforts()
    {
        let (mut app, ada) = picking();
        app.add_plugins((
            bevy::input::InputPlugin,
            InputDispatchPlugin,
        ));
        let window = app
            .world_mut()
            .spawn((Window::default(), PrimaryWindow))
            .id();
        app.update();
        assert_eq!(
            focus_in(&mut app),
            Some(Part::Search),
            "on opening"
        );
        arrow(&mut app, window, KeyCode::ArrowRight);
        assert_eq!(focus_in(&mut app), Some(Part::Levels));
        arrow(&mut app, window, KeyCode::ArrowLeft);
        assert_eq!(focus_in(&mut app), Some(Part::Search));
        arrow(&mut app, window, KeyCode::ArrowLeft);
        assert_eq!(focus_in(&mut app), Some(Part::Rail));
        press(&mut app, "wren-large");
        // The server sets her model.
        app.world_mut().get_mut::<Account>(ada).unwrap().model =
            "lantern::wren-large".into();
        app.update();
        app.update();
        let world = app.world_mut();
        let focused = world.resource::<InputFocus>().get().unwrap();
        let levels = std::iter::successors(Some(focused), |at| {
            world.get::<ChildOf>(*at).map(ChildOf::parent)
        })
        .find_map(|at| world.get::<LevelsOf>(at))
        .map(|of| of.0.clone());
        assert_eq!(levels.as_deref(), Some("lantern::wren-large"));
    }

    #[test]
    fn the_rail_and_the_levels_scroll_and_the_rail_names_its_icons() {
        use bevy::ui::{Node, OverflowAxis};
        use hamlet_core::ui::widgets::spoken::Spoken;

        let (mut app, _) = picking();
        let world = app.world_mut();
        let under = |world: &World, root: Entity| {
            let mut found = vec![root];
            let mut at = 0;
            while at < found.len() {
                if let Some(children) =
                    world.get::<Children>(found[at])
                {
                    found.extend(children.iter());
                }
                at += 1;
            }
            found
        };
        let scrolls = |world: &World, nodes: &[Entity]| {
            nodes.iter().any(|node| {
                world.get::<Node>(*node).is_some_and(|node| {
                    node.overflow.y == OverflowAxis::Scroll
                })
            })
        };
        let rail = world
            .query::<(Entity, &Part)>()
            .iter(world)
            .find(|(_, part)| **part == Part::Rail)
            .map(|(entity, _)| entity)
            .expect("the rail is shown");
        let rail = under(world, rail);
        assert!(scrolls(world, &rail), "the rail scrolls");
        let names = rail
            .iter()
            .filter_map(|node| world.get::<Spoken>(*node))
            .map(|spoken| spoken.0.clone())
            .collect::<Vec<_>>();
        assert!(
            names.contains(&"Favourites".to_string()),
            "{names:?}"
        );
        assert!(names.len() >= 2, "a provider is named: {names:?}");
        let levels = world
            .query::<(Entity, &Part)>()
            .iter(world)
            .find(|(_, part)| **part == Part::Levels)
            .map(|(entity, _)| entity)
            .expect("the levels are shown");
        let mut up = vec![levels];
        while let Some(parent) =
            world.get::<ChildOf>(*up.last().unwrap())
        {
            up.push(parent.parent());
        }
        assert!(scrolls(world, &up), "the levels scroll");
    }

    /// The efforts' column fits its widest row, the tagged default,
    /// and a model's name.
    #[test]
    fn the_efforts_column_fits_its_tag_and_the_models_name() {
        use bevy::asset::{AssetApp, AssetPlugin};
        use bevy::camera::{
            Camera, Camera2d, ComputedCameraValues, RenderTargetInfo,
        };
        use bevy::image::{Image, TextureAtlasLayout};
        use bevy::math::UVec2;
        use bevy::text::TextPlugin;
        use bevy::ui::widget::Text;
        use bevy::ui::{
            ComputedNode, Node, UiGlobalTransform, UiPlugin,
        };
        use hamlet_core::ui::widgets::platform::install_fonts;

        let mut app = panel_app();
        app.add_plugins((
            AssetPlugin::default(),
            bevy::transform::TransformPlugin,
            bevy::input::InputPlugin,
            bevy::picking::PickingPlugin,
            bevy::picking::InteractionPlugin,
            TextPlugin,
            UiPlugin,
        ))
        .init_asset::<Image>()
        .init_asset::<TextureAtlasLayout>()
        .init_resource::<Shelf>();
        install_fonts(app.world_mut());
        app.world_mut().spawn((
            Camera2d,
            Camera {
                computed: ComputedCameraValues {
                    target_info: Some(RenderTargetInfo {
                        physical_size: UVec2::splat(1000),
                        scale_factor: 1.0,
                    }),
                    ..Default::default()
                },
                ..Default::default()
            },
        ));
        let name = "claude::claude-sonnet-5-6";
        app.world_mut().resource_mut::<Shelf>().models =
            vec![protocol::Listed {
                context: None,
                default_effort: Some(Effort::XHigh),
                efforts: EFFORTS.to_vec(),
                fast: false,
                images: None,
                name: name.into(),
                note: String::new(),
                price: None,
                priced: protocol::ListedPriced::Unknown,
                title: "Claude Sonnet 5.6".into(),
            }];
        let ada = realm::named(app.world_mut(), "agent#2").unwrap();
        app.world_mut().get_mut::<Account>(ada).unwrap().model =
            name.into();
        let column = app
            .world_mut()
            .spawn(Node {
                width: px(LEVELS),
                flex_direction: bevy::ui::FlexDirection::Column,
                ..Node::default()
            })
            .id();
        let view =
            hamlet_core::testing::mount(&mut app, reasoning(ada));
        app.world_mut().entity_mut(view).insert(ChildOf(column));
        for _ in 0..3 {
            app.update();
        }
        let world = app.world_mut();
        let texts = world
            .query::<(&Text, &ComputedNode, &UiGlobalTransform)>()
            .iter(world)
            .map(|(text, node, at)| {
                let end = at.translation.x + node.size.x / 2.0;
                let clipped = node.content_size.x > node.size.x + 0.5;
                (text.0.clone(), end, clipped)
            })
            .collect::<Vec<_>>();
        let found = |start: &str| {
            texts
                .iter()
                .find(|(text, ..)| text.starts_with(start))
                .unwrap_or_else(|| panic!("{start}: {texts:?}"))
        };
        for start in ["Default", "for Claude"] {
            let (text, end, clipped) = found(start);
            assert!(
                *end + 8.0 <= LEVELS && !clipped,
                "{text}: {end} {clipped}"
            );
        }
        assert_eq!(found("for ").0, "for Claude Sonnet 5.6");
    }

    /// The popup of `agent#2`'s model over a catalogue of two.
    fn picking() -> (App, Entity) {
        picking_of(&["lantern::wren-large", "lantern::wren-mini"])
    }

    /// The popup of `agent#2`'s model over `names`.
    fn picking_of(names: &[&str]) -> (App, Entity) {
        let mut app = panel_app();
        app.add_plugins(super::super::plugin)
            .add_observer(crate::chat::decreed)
            .init_resource::<Shelf>()
            .init_resource::<hamlet_society::pick::Asked>()
            .init_resource::<hamlet_society::pick::AskedGround>();
        let listed = |name: &str| protocol::Listed {
            context: None,
            default_effort: Some(Effort::Medium),
            efforts: vec![Effort::Low, Effort::Medium, Effort::High],
            fast: false,
            images: None,
            name: name.into(),
            note: String::new(),
            price: None,
            priced: protocol::ListedPriced::Unknown,
            title: String::new(),
        };
        app.world_mut().resource_mut::<Shelf>().models =
            names.iter().map(|name| listed(name)).collect();
        let ada = realm::named(app.world_mut(), "agent#2").unwrap();
        // The chip it hangs from, laid out.
        app.world_mut().spawn((
            Hook::Chip,
            bevy::ui::ComputedNode {
                size: Vec2::new(120.0, 24.0),
                ..bevy::ui::ComputedNode::DEFAULT
            },
            bevy::ui::UiGlobalTransform::default(),
        ));
        open(app.world_mut(), ada);
        hamlet_core::testing::mount(&mut app, super::super::view());
        app.update();
        (app, ada)
    }

    /// The side chosen in the popup.
    fn on_provider(app: &mut App, id: &str) {
        app.world_mut().resource_mut::<Picking>().side =
            Side::Provider(id.into());
    }

    #[test]
    fn a_provider_search_finds_only_its_own_models() {
        let (mut app, _) =
            picking_of(&["lantern::wren-large", "ember::wren-old"]);
        on_provider(&mut app, "lantern");
        search(app.world_mut(), "wren");
        app.update();
        assert_eq!(listed(app.world()), ["lantern::wren-large"]);
        // The provider's name does not match its models.
        search(app.world_mut(), "ember");
        app.update();
        assert!(listed(app.world()).is_empty());
        // Nor another provider's.
        on_provider(&mut app, "ember");
        app.update();
        assert_eq!(listed(app.world()), ["ember::wren-old"]);
    }

    #[test]
    fn a_favourites_search_finds_only_favourites() {
        let (mut app, _) =
            picking_of(&["lantern::wren-large", "ember::wren-old"]);
        app.world_mut().resource_mut::<Favorites>().0 =
            vec!["ember::wren-old".into()];
        search(app.world_mut(), "wren");
        app.update();
        assert_eq!(listed(app.world()), ["ember::wren-old"]);
    }

    #[test]
    fn a_favourites_key_picks_it_whatever_the_search_shows() {
        let (mut app, _) = picking();
        app.world_mut().resource_mut::<Favorites>().0 =
            vec!["lantern::wren-large".into()];
        search(app.world_mut(), "wren");
        app.update();
        assert_eq!(listed(app.world())[0], "lantern::wren-mini");
        hamlet_core::testing::clear_sent(&mut app);
        pick_at::<0>(app.world_mut(), Invoke::default());
        let said = app
            .world_mut()
            .resource_mut::<Outbox>()
            .drain()
            .filter_map(|message| match message {
                protocol::ClientMessage::Say(say) => Some(say.text),
                _ => None,
            })
            .collect::<Vec<_>>();
        assert_eq!(said, ["/model agent#2 lantern::wren-large"]);
    }
}
