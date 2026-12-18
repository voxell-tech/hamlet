//! The Hub's thread: the chat with one agent, over a composer.

use bevy::app::{App, PostUpdate, Update};
use bevy::ecs::component::Component;
use bevy::ecs::entity::Entity;
use bevy::ecs::hierarchy::{ChildOf, Children};
use bevy::ecs::query::{Has, With, Without};
use bevy::ecs::schedule::IntoScheduleConfigs;
use bevy::ecs::system::{Commands, Query, Res};
use bevy::ecs::world::World;
use bevy::ui::{
    AlignItems, ComputedNode, Node, Overflow, PositionType, UiRect,
    UiSystems, Val, percent, px,
};
use bevy_fynix::tokens::Tone;
use bevy_fynix::views::{
    BehaviorExt, Button, FrameProps, TooltipExt, button, column,
    frame, icon, label, menu_button, row, scroll,
};
use bevy_fynix::{
    ScopedExt, Signal, ViewExt, component, derived, every_frame,
    keyed, style,
};
use hamlet_client::messages::Compact;
use hamlet_client::realm::{
    Activity, Busy, Doing, HamletAgent, Kind, Left, LivesIn, Parent,
    Profile, id_of, name_of, shown_of,
};
use hamlet_desktop::choose::What;
use hamlet_protocol::client as protocol;
use hamlet_realm::pick::Thing;
use hamlet_ui::kinds::card;
use hamlet_ui::styles::{
    Fills, ICON, Looks, Tipped, action, bare, card_name, choice,
    crumb, crumb_here, crumb_slash, crumbs, filling, hairline,
    icon_button, more_button, note, note_rules, page_head,
    scroll_area, status_icon, title, transparent,
};
use hamlet_ui::theme::{HamletTheme, Themed};
use hamlet_ui::widgets::edges::faded;
use hamlet_ui::widgets::effects::Variant;
use hamlet_ui::widgets::ellipsis::one_line;
use hamlet_ui::widgets::icons::{Glyph, glyph, share_ring};
use hamlet_ui::widgets::tabs::{self, Spread};
use hamlet_ui::{AnyView, Cx, View, built, with_cx};

use super::{Showing, details, look_at, show};
use crate::convo::Convo;
use crate::menu::rect_of;
use crate::profile_tag::{ProfileTag, learned_mark, learned_words};
use crate::roll::rolled;
use crate::screens::wait;
use crate::standing::Standing;
use crate::world_menu::ChipName;
use crate::{chat, words, world_menu};

/// The tabs between the chat and the details of `hub`'s thread.
fn sheets_of(
    hub: Entity,
) -> [((Entity, Sheet), Glyph, &'static str); 2] {
    [
        ((hub, Sheet::Chat), Glyph::Talk, "Chat"),
        ((hub, Sheet::Details), Glyph::Sliders, "Details"),
    ]
}

pub(super) fn plugin(app: &mut App) {
    app.add_systems(Update, mark_open_chips)
        .add_systems(PostUpdate, crowd.after(UiSystems::Layout));
    crate::dictation::keys(app, super::visits::KEYS);
}

/// What a Hub's thread page shows.
#[derive(Component, Clone, Copy, Default, PartialEq, Eq, Debug)]
pub enum Sheet {
    #[default]
    Chat,
    Details,
}

/// The system prompt of an agent, as it was last read for a Hub.
#[derive(Component, Default, PartialEq)]
pub struct Briefing {
    pub agent: Option<Entity>,
    pub prompt: Vec<protocol::PromptSection>,
    /// Why it could not be read.
    pub failed: Option<String>,
    /// Whether it went to the clipboard since it was read.
    pub copied: bool,
}

impl Briefing {
    /// The prompt as the model reads it, in one text.
    fn whole(&self) -> String {
        self.prompt
            .iter()
            .map(|section| section.text.as_str())
            .collect::<Vec<_>>()
            .join("\n\n")
    }
}

/// An agent's purpose cut short, whole under the pointer.
pub(super) fn said(purpose: String) -> AnyView {
    let shown =
        crate::hover::short(&purpose, crate::hover::PURPOSE_SHOWN);
    if shown == purpose {
        return dim(purpose).boxed();
    }
    label(shown)
        .tone(Tone::Dim)
        .tooltip(move || {
            column((note(purpose.clone()),)).max_width(px(320.0))
        })
        .boxed()
}

pub(super) fn dim(text: impl Into<String>) -> impl View {
    label(text.into()).tone(Tone::Dim)
}

/// What `agent` is called in the path.
fn called(world: &World, agent: Entity) -> String {
    if world.get::<Kind>(agent).map(|kind| kind.0)
        == Some(protocol::AgentKind::Hand)
    {
        return "The Hand".into();
    }
    shown_of(world, agent)
}

/// A name in the path that follows what it names, so a rename shows
/// at once without the path being built again.
fn live(
    read: impl Fn(&World) -> String + Send + Sync + 'static,
) -> Signal<String> {
    derived(read).when(every_frame())
}

/// The steps above `agent` in the chain of command, in `hub`.
fn above(world: &World, hub: Entity, agent: Entity) -> Vec<AnyView> {
    let hamlet = world.get::<LivesIn>(agent).map(|l| l.0);
    let mut parts = vec![
        crumb("Realm", move |world| show(world, hub, Showing::Realm))
            .boxed(),
        crumb_slash().boxed(),
    ];
    if let Some(hamlet) = hamlet {
        parts.push(
            crumb(
                live(move |world| name_of(world, hamlet)),
                move |world| {
                    look_at(world, hub, Thing::Common(hamlet));
                    show(world, hub, Showing::Hamlet(hamlet));
                },
            )
            .boxed(),
        );
        parts.push(crumb_slash().boxed());
    }
    let mut parents = Vec::new();
    let mut at = agent;
    while let Some(parent) =
        world.get::<Parent>(at).and_then(|parent| {
            hamlet_client::realm::agent(world, parent.0)
        })
    {
        let same = world.get::<LivesIn>(parent).map(|l| l.0);
        if parents.contains(&parent)
            || hamlet.is_none()
            || same != hamlet
        {
            break;
        }
        parents.insert(0, parent);
        at = parent;
    }
    for ancestor in parents {
        parts.push(
            crumb(
                live(move |world| called(world, ancestor)),
                move |world| {
                    super::talk_in(world, hub, ancestor);
                },
            )
            .boxed(),
        );
        parts.push(crumb_slash().boxed());
    }
    parts
}

/// The path to `hub`'s thread, then the page `under` it, or else the
/// agent's state, which wraps with the path.
fn path(
    hub: Entity,
    agent: Entity,
    under: Option<&'static str>,
) -> impl View {
    built(move |cx| {
        let world = &*cx.world;
        let mut parts = above(world, hub, agent);
        parts.push(match under {
            None => crate::naming::name_crumb(agent, move |world| {
                called(world, agent)
            }),
            Some(_) => crumb(
                live(move |world| called(world, agent)),
                move |world| {
                    show(world, hub, Showing::Thread);
                },
            )
            .boxed(),
        });
        if under.is_none()
            && let Some(tag) = ProfileTag::of(world, agent)
        {
            let profile = tag.profile;
            parts.push(
                label("of").wrap(false).rules(note_rules).boxed(),
            );
            parts.push(
                crumb(
                    derived(move |world: &World| {
                        world
                            .get::<Profile>(profile)
                            .map(|s| s.0.name.clone())
                            .unwrap_or_default()
                    })
                    .when(every_frame()),
                    move |world| super::open_profile(world, profile),
                )
                .boxed(),
            );
        }
        match under {
            Some(page) => {
                parts.push(crumb_slash().boxed());
                parts.push(crumb_here(page).boxed());
            }
            // The mark wraps with the part before it, never alone.
            None => {
                if let Some(last) = parts.pop() {
                    parts.push(
                        row(vec![last, state(agent).boxed()])
                            .gap(cx.theme().space.gap)
                            .align(AlignItems::Center)
                            .min_width(px(0.0))
                            .boxed(),
                    );
                }
            }
        }
        cx.build(crumbs(parts))
    })
}

/// What `agent` works on, none while the server's activity is at
/// rest: it is busy with a turn that has not begun, or with another
/// conversation, and "At rest" would contradict its mark.
fn doing_words(world: &World, agent: Entity) -> String {
    world
        .get::<Activity>(agent)
        .filter(|activity| activity.doing != Doing::Unknown)
        .map(|activity| {
            hamlet_client::names::say(world, &activity.words)
        })
        .unwrap_or_default()
}

/// Its state, by its name, and what it works on while it works.
fn state(agent: Entity) -> impl View {
    let standing = move |world: &World| Standing::of(world, agent);
    let mark = keyed(rolled(standing), |standing| {
        status_icon(
            standing.glyph(),
            standing.word(),
            standing.kind(),
        )
        .boxed()
    })
    .within(row(()).gap(0.0));
    let doing = label(rolled(move |world| {
        if standing(world) != Standing::Works {
            return String::new();
        }
        doing_words(world, agent)
    }))
    .tone(Tone::Dim);
    // The mark of what it learned that its profile lacks.
    let learned = keyed(
        rolled(move |world| {
            ProfileTag::of(world, agent)
                .filter(|tag| tag.learned)
                .map(|tag| learned_words(&tag.name))
        }),
        |words| match words {
            Some(words) => {
                let words = words.clone();
                row((learned_mark(),))
                    .padding(UiRect::horizontal(px(4.0)))
                    .tooltip(move || note(words.clone()))
                    .boxed()
            }
            None => frame().boxed(),
        },
    )
    .within(row(()).gap(0.0));
    // The mark of a finished turn the chief has not read.
    let unread = keyed(
        derived(move |world: &World| {
            crate::unread::is_unread(world, agent)
        })
        .when(every_frame()),
        |&on| match on {
            true => crate::unread::dot()
                .tooltip(|| note(crate::unread::words()))
                .boxed(),
            false => frame().boxed(),
        },
    )
    .within(row(()).gap(0.0));
    row((
        mark,
        learned,
        unread,
        column((one_line(doing),)).min_width(px(0.0)),
    ))
    .gap(4.0)
    .align(AlignItems::Center)
    .min_width(px(0.0))
}

/// The common actions on `agent` as buttons, the rest in a menu.
fn quick(world: &World, agent: Entity) -> Vec<AnyView> {
    let kind = world.get::<Kind>(agent).map(|kind| kind.0);
    let living = world.get::<Left>(agent).is_none();
    let mut buttons = Vec::new();
    if living
        && kind == Some(protocol::AgentKind::Hamlet)
        && hamlet_client::realm::Actions::is_allowed(
            world,
            "add-agent",
        )
    {
        buttons.push(icon_button(
            Glyph::Plus,
            "Add Agent Under It",
            move |world| world_menu::ask_add_agent(world, agent),
        ));
    }
    buttons
}

fn header(hub: Entity, agent: Entity) -> impl View {
    built(move |cx| {
        // Gone while empty.
        let thing = if cx.world.get::<Kind>(agent).map(|kind| kind.0)
            == Some(protocol::AgentKind::Hand)
        {
            Thing::Hand
        } else {
            Thing::Agent(agent)
        };
        let more = keyed(
            derived(move |world: &World| {
                world_menu::has_items(world, thing)
            })
            .when(every_frame()),
            move |&any| {
                if !any {
                    return frame().boxed();
                }
                more_button(
                    "Adding agents, channels, merging and ending it",
                    move |world| {
                        world_menu::open_for(world, thing);
                    },
                )
                .boxed()
            },
        )
        .within(bare());
        let quick = quick(cx.world, agent);
        let address = name_of(cx.world, agent);
        let space = &cx.theme().space;
        let (gap, section) = (space.gap, space.section);
        cx.build(
            column((
                // As wide as the header, so it wraps only when the
                // header is too narrow for it.
                path(hub, agent, None)
                    .tooltip(move || note(address.clone())),
                row((
                    column((tabs::strip(
                        &sheets_of(hub),
                        Spread::Packed,
                        |world, (hub, sheet)| {
                            if let Some(mut now) =
                                world.get_mut::<Sheet>(hub)
                            {
                                *now = sheet;
                            }
                        },
                    ),))
                    .grow(1.0)
                    .min_width(px(0.0)),
                    row(quick)
                        .gap(gap / 2.0)
                        .align(AlignItems::Center),
                    more,
                ))
                .gap(gap)
                .align(AlignItems::Center),
            ))
            .gap(section),
        )
    })
}

/// On the chip of the model of the agent it holds.
#[derive(Component, Clone, Copy)]
struct ModelChip(Entity);

/// On the chip of the model while its popup is open.
#[derive(Component)]
struct ChipOpen;

/// The chip of the model, effort and tier, which opens their popup.
fn model_chip(agent: Entity) -> impl View {
    picker_chip(
        row((world_menu::chip(agent), glyph(Glyph::Chevron, 12.0)))
            .gap(6.0)
            .align(AlignItems::Center)
            .min_width(px(0.0)),
        |chip| {
            chip.min_width(px(0.0))
                .max_width(percent(100.0))
                .overflow(Overflow::clip_x())
        },
    )
    .tagged(world_menu::Hook::Chip)
    .tagged(ModelChip(agent))
    .on_activate(move |world| {
        world_menu::ask_model(world, agent);
    })
}

/// Marks the chip of the model whose popup is open.
fn mark_open_chips(
    open: Option<Res<world_menu::Open>>,
    chips: Query<(Entity, &ModelChip, Has<ChipOpen>)>,
    mut commands: Commands,
) {
    for (chip, of, marked) in &chips {
        let wanted = open.as_deref().is_some_and(|open| {
            *open == world_menu::Open::Model(of.0)
        });
        if wanted && !marked {
            commands.entity(chip).try_insert(ChipOpen);
        } else if !wanted && marked {
            commands.entity(chip).try_remove::<ChipOpen>();
        }
    }
}

/// A button of the composer's toolbar that shows `content` as a chip,
/// picked while [`ChipOpen`].
fn picker_chip<C: View + 'static>(
    content: C,
    shape: impl FnOnce(Button<C>) -> Button<C>,
) -> impl View + BehaviorExt + TooltipExt {
    shape(button(content))
        .padding(UiRect::axes(px(8.0), px(0.0)))
        .rules(chip_style)
        .tagged(Variant::Text)
}

/// The style of a chip of the composer, picked while [`ChipOpen`].
fn chip_style(cx: &mut Cx) {
    choice(false)(cx);
    style::<HamletTheme>()
        .frame(|f, t| {
            f.fill(t.palette.button)
                .border_color(transparent(t.palette.border))
        })
        .when::<ChipOpen>(|s| {
            s.frame(|f, t| {
                f.fill(t.palette.selected)
                    .border_color(t.palette.accent_fill)
            })
            .tone(Tone::Body)
        })
        .apply(cx);
}

/// The hamlet `agent` lives in, when it is an agent of one: only
/// those have permissions of their own.
fn hamlet_of(world: &World, agent: Entity) -> Option<Entity> {
    world.get::<HamletAgent>(agent)?;
    Some(world.get::<LivesIn>(agent)?.0)
}

/// On the words of the permissions chip in the composer's toolbar.
#[derive(Component)]
struct ModeWords;

/// On the chip of the permissions of the agent it holds.
#[derive(Component, Clone, Copy)]
struct PermissionsChip(Entity);

/// The chip of `agent`'s permissions, which opens their popup.
fn mode_chip(agent: Entity, bar: Entity) -> impl View {
    keyed(
        derived(move |world: &World| {
            hamlet_of(world, agent).is_some()
        })
        .when(every_frame()),
        move |&own| {
            if !own {
                return frame().boxed();
            }
            let shown = keyed(
                component::<Toolbar, _>(bar, |toolbar| {
                    toolbar.is_none_or(|toolbar| {
                        toolbar.fold != Fold::Tight
                    })
                }),
                move |&shown| match shown {
                    true => row((label(
                        derived(move |world: &World| {
                            world_menu::label_of(
                                world_menu::permissions_of(
                                    world, agent,
                                ),
                            )
                            .to_string()
                        })
                        .when(every_frame()),
                    )
                    .wrap(false),))
                    .padding(UiRect::left(px(6.0)))
                    .tagged(ModeWords)
                    .boxed(),
                    false => frame().boxed(),
                },
            )
            .within(row(()).gap(0.0));
            let face = keyed(
                derived(move |world: &World| {
                    world_menu::permissions_of(world, agent)
                })
                .when(every_frame()),
                |&access| {
                    glyph(world_menu::glyph_of(access), 12.0).boxed()
                },
            )
            .within(row(()));
            picker_chip(
                row((face, shown)).gap(0.0).align(AlignItems::Center),
                |chip| chip,
            )
            .tagged(PermissionsChip(agent))
            .tooltip(move || {
                note(
                    derived(move |world: &World| {
                        let now =
                            world_menu::permissions_of(world, agent);
                        format!(
                            "{}. {}",
                            world_menu::label_of(now),
                            words::PERMISSIONS
                        )
                    })
                    .when(every_frame()),
                )
            })
            .on_activate(move |world| {
                open_permissions(world, agent);
            })
            .boxed()
        },
    )
    .within(bare())
}

/// Opens the popup of `agent`'s permissions over their chip.
fn open_permissions(world: &mut World, agent: Entity) {
    let chip = world
        .try_query::<(Entity, &PermissionsChip)>()
        .and_then(|mut chips| {
            chips
                .iter(world)
                .find(|(_, of)| of.0 == agent)
                .map(|(chip, _)| chip)
        });
    if let Some(anchor) = chip.and_then(|chip| rect_of(world, chip)) {
        world_menu::show_permissions(world, agent, anchor);
    }
}

/// The side of the round send and stop buttons.
const ROUND: f32 = 30.0;

/// On the round button that stops the agent.
#[derive(Component)]
struct Stopping;

/// Send, or Stop while the agent works.
fn send_or_stop(hub: Entity, agent: Entity) -> impl View {
    keyed(
        derived(move |world: &World| {
            world.get::<Busy>(agent).is_some()
        })
        .when(every_frame()),
        move |busy| {
            let round = |face: AnyView| {
                button(face)
                    .width(px(ROUND))
                    .height(px(ROUND))
                    .padding(UiRect::all(px(0.0)))
                    .radius(ROUND / 2.0)
            };
            if *busy {
                let square = with_cx(|cx| {
                    frame()
                        .width(px(10.0))
                        .height(px(10.0))
                        .radius(2.0)
                        .fill(cx.theme().palette.red)
                });
                round(square.boxed())
                    .variant(Variant::Danger)
                    .tagged(Stopping)
                    .tip("Stop")
                    .on_activate(move |world| {
                        let request = world_menu::stop(world, agent);
                        chat::replied(world, hub, request);
                    })
                    .boxed()
            } else {
                round(glyph(Glyph::Send, 16.0).boxed())
                    .variant(Variant::Primary)
                    .tip("Send")
                    .on_activate(move |world| {
                        chat::send_typed(world, hub);
                    })
                    .boxed()
            }
        },
    )
    .within(bare())
}

/// On the ring of how much of the context the chat of a Hub holds.
#[derive(Component)]
struct ContextRing(Entity);

/// The ring of how much of the context the chat of `hub` holds,
/// spinning while it is compacted; pressed, it tells more and offers
/// to compact.
fn context_ring(hub: Entity, agent: Entity) -> impl View {
    let shown = derived(move |world: &World| {
        (!chat::has_no_model(world, agent))
            .then(|| world_menu::ContextUse::of(world, hub))
    })
    .when(every_frame());
    keyed(shown, move |held| {
        let Some(held) = *held else {
            return frame().boxed();
        };
        let tip = match held.compacting {
            true => "Compacting the earlier messages".to_string(),
            false => format!("{}: {}", held.heading(), held.tokens()),
        };
        with_cx(move |cx| {
            let side = cx.theme().space.row;
            button(ring_face(held))
                .width(px(side))
                .height(px(side))
                .padding(UiRect::all(px(0.0)))
                .radius(side / 2.0)
                .variant(Variant::Text)
                .tagged(ContextRing(hub))
                .tooltip({
                    let tip = tip.clone();
                    move || note(tip.clone())
                })
                .on_activate(move |world| open_context(world, hub))
        })
        .boxed()
    })
    .within(bare().shrink(0.0))
}

/// The face of the ring: the share held over the full ring, or a
/// spinning ring while compacting.
fn ring_face(held: world_menu::ContextUse) -> AnyView {
    if held.compacting {
        return glyph(Glyph::Progress, ICON)
            .tone(Tone::Warning)
            .boxed();
    }
    let share = held.share().unwrap_or(0.0);
    with_cx(move |cx| {
        let theme = cx.theme();
        let track = icon(share_ring(1.0, ICON))
            .size(ICON)
            .tint(Some(world_menu::track(theme)));
        let arc = icon(share_ring(share, ICON))
            .size(ICON)
            .tint(Some(world_menu::fill(held.tone(), theme)));
        row((
            track,
            column((arc,))
                .position(PositionType::Absolute)
                .inset(UiRect::all(px(0.0))),
        ))
    })
    .boxed()
}

/// Opens the popup of the context of `hub`'s chat over its ring.
pub fn open_context(world: &mut World, hub: Entity) {
    let ring = world.try_query::<(Entity, &ContextRing)>().and_then(
        |mut rings| {
            rings
                .iter(world)
                .find(|(_, of)| of.0 == hub)
                .map(|(ring, _)| ring)
        },
    );
    if let Some(anchor) = ring.and_then(|ring| rect_of(world, ring)) {
        world_menu::show_context(world, hub, anchor);
    }
}

/// Summarizes the earlier part of the conversation of the chat `hub`
/// shows now.
pub(crate) fn compact_in(world: &mut World, hub: Entity) {
    let Some(agent) =
        world.get::<Convo>(hub).map(|convo| convo.agent)
    else {
        return;
    };
    if let Some(request) = compact_now(world, agent) {
        chat::asked_in(world, request, hub);
    }
}

/// Summarizes the earlier part of `agent`'s conversation now.
pub(crate) fn compact_now(
    world: &mut World,
    agent: Entity,
) -> Option<protocol::RequestId> {
    let to = id_of(world, agent)?;
    let request = protocol::RequestId::new();
    world.trigger(Compact {
        request: request.clone(),
        to,
    });
    Some(request)
}

/// The least width of the model's name before the toolbar folds.
const LEAST_NAME: f32 = 64.0;

/// The spare room that brings a folded part of the toolbar back.
const SLACK: f32 = 8.0;

/// On the composer's toolbar: what of it is folded away to fit it.
#[derive(Component, Default)]
struct Toolbar {
    fold: Fold,
    /// The room the mode's words take, as last shown.
    mode_words: f32,
}

/// What of the composer's toolbar is folded away to fit it.
#[derive(Clone, Copy, Default, PartialEq, Eq, Debug)]
enum Fold {
    #[default]
    Nothing,
    /// The icon buttons stand in one "More" button.
    Icons,
    /// The mode's chip shows its icon alone too.
    Tight,
}

/// What the toolbar's icon buttons do, as "More" offers them.
#[derive(Clone, Copy)]
enum ToolbarAction {
    Images,
    Files,
    Folder,
}

impl ToolbarAction {
    fn words(self) -> &'static str {
        match self {
            ToolbarAction::Images => "Attach Images",
            ToolbarAction::Files => "Attach Files",
            ToolbarAction::Folder => "Attach a Folder",
        }
    }

    fn run(self, world: &mut World, hub: Entity) {
        match self {
            ToolbarAction::Images => {
                chat::attach::choose(world, hub, What::Images);
            }
            ToolbarAction::Files => {
                chat::attach::choose(world, hub, What::Files);
            }
            ToolbarAction::Folder => {
                chat::attach::choose(world, hub, What::Folders);
            }
        }
    }
}

/// The "More" button that holds the toolbar's icon buttons.
fn more(hub: Entity) -> impl View {
    keyed(
        derived(move |world: &World| {
            chat::attach::sees_images(world, hub)
        })
        .when(every_frame()),
        move |&sees| {
            let actions = [
                (sees, ToolbarAction::Images),
                (true, ToolbarAction::Files),
                (true, ToolbarAction::Folder),
            ]
            .into_iter()
            .filter_map(|(shown, action)| shown.then_some(action))
            .collect::<Vec<_>>();
            let words = actions.iter().map(|action| action.words());
            let words = words.collect::<Vec<_>>();
            with_cx(move |cx| {
                let side = cx.theme().space.row;
                let actions = actions.clone();
                menu_button("", words.clone(), move |world, at| {
                    if let Some(action) = actions.get(at) {
                        action.run(world, hub);
                    }
                })
                .icon(Glyph::More.image(ICON))
                .width(px(side))
                .height(px(side))
                .padding(UiRect::all(px(0.0)))
                .radius(side / 2.0)
                .tooltip(|| note("More"))
            })
            .boxed()
        },
    )
    .within(bare())
}

/// Folds the composer's toolbar until the model's chip fits.
fn crowd(
    theme: Themed,
    mut toolbars: Query<(&mut Toolbar, &ComputedNode, &Children)>,
    rows: Query<&Children>,
    mut nodes: Query<(&ComputedNode, &mut Node), Without<ChipName>>,
    names: Query<(Entity, &ComputedNode, &Node), With<ChipName>>,
    words: Query<(Entity, &ComputedNode), With<ModeWords>>,
    parents: Query<&ChildOf>,
) {
    let width = |node: &ComputedNode| {
        node.size().x * node.inverse_scale_factor()
    };
    let gap = chat::TOOL_GAP * theme.space.gap;
    // Three attach buttons fold into one "More".
    let icons = 2.0 * (theme.space.row + gap);
    for (mut toolbar, node, inner) in &mut toolbars {
        let room = width(node);
        let Some(parts) =
            inner.first().and_then(|row| rows.get(*row).ok())
        else {
            continue;
        };
        let [chip, mode, spacer, ..] = parts[..] else {
            continue;
        };
        if room <= 0.0 {
            continue;
        }
        let of = |part: Entity| {
            nodes.get(part).map_or(0.0, |(node, _)| width(node))
        };
        let others = parts
            .iter()
            .filter(|part| ![chip, spacer].contains(part))
            .map(|part| of(*part))
            .sum::<f32>()
            + gap * (parts.len() - 1) as f32;
        let (now, whole) = names
            .iter()
            .find(|(name, ..)| {
                parents
                    .iter_ancestors(*name)
                    .any(|above| above == chip)
            })
            .map_or((0.0, 0.0), |(_, shown, ui)| {
                let now = width(shown);
                match ui.width {
                    Val::Px(whole) => (now, whole),
                    _ => (now, now),
                }
            });
        if let Some((_, shown)) = words.iter().find(|(words, _)| {
            parents.iter_ancestors(*words).any(|above| above == mode)
        }) && toolbar.mode_words != width(shown)
        {
            toolbar.mode_words = width(shown);
        }
        // The chip with its name cut to its least.
        let least = of(chip) - now + whole.min(LEAST_NAME);
        let left = room - others;
        let short = left < least - 0.5;
        // Spare room keeps a toolbar at the edge from flickering.
        let fits = |more: f32| left - more >= least + SLACK;
        let fold = match toolbar.fold {
            Fold::Nothing if short => Fold::Icons,
            Fold::Icons if short => Fold::Tight,
            Fold::Icons if fits(icons) => Fold::Nothing,
            Fold::Tight if fits(toolbar.mode_words) => Fold::Icons,
            fold => fold,
        };
        if toolbar.fold != fold {
            toolbar.fold = fold;
        }
        let most = Val::Px(match fold {
            Fold::Tight => left.max(0.0),
            Fold::Nothing | Fold::Icons => left.max(least),
        });
        if let Ok((_, mut ui)) = nodes.get_mut(chip)
            && ui.max_width != most
        {
            ui.max_width = most;
        }
    }
}

/// The toolbar of `hub`'s composer, under its field.
fn chips(hub: Entity, agent: Entity) -> impl View {
    AnyView::new(move |cx: &mut Cx| {
        let gap = chat::TOOL_GAP * cx.theme().space.gap;
        let bar = cx.build(
            bare()
                .width(percent(100.0))
                .min_width(px(0.0))
                .tagged(Toolbar::default()),
        );
        let tools = keyed(
            component::<Toolbar, _>(bar, |toolbar| {
                toolbar.is_some_and(|toolbar| {
                    toolbar.fold != Fold::Nothing
                })
            }),
            move |&folded| match folded {
                true => more(hub).boxed(),
                false => chat::attach::control(hub).boxed(),
            },
        )
        .within(bare().shrink(0.0));
        cx.under(bar, |cx| {
            let mut parts = vec![
                model_or_setup(agent).boxed(),
                row((mode_chip(agent, bar),)).shrink(0.0).boxed(),
                frame().grow(1.0).boxed(),
                tools.boxed(),
            ];
            parts.extend(crate::dictation::button(hub));
            parts.push(context_ring(hub, agent).boxed());
            parts.push(
                row((send_or_stop(hub, agent),)).shrink(0.0).boxed(),
            );
            cx.build(
                row(parts)
                    .gap(gap)
                    .align(AlignItems::Center)
                    .width(percent(100.0))
                    .min_width(px(0.0))
                    .overflow(Overflow::clip_x()),
            )
        });
        bar
    })
}

/// The chip of the agent's model, or the way to set one up.
fn model_or_setup(agent: Entity) -> impl View {
    keyed(
        derived(move |world: &World| {
            chat::has_no_model(world, agent)
        })
        .when(every_frame()),
        move |&none| {
            if !none {
                return model_chip(agent).boxed();
            }
            button(
                row((
                    glyph(Glyph::Chip, 12.0).tone(Tone::Critical),
                    label("Set Up a Model").wrap(false),
                ))
                .gap(6.0)
                .align(AlignItems::Center),
            )
            .padding(UiRect::axes(px(8.0), px(0.0)))
            .rules(chip_style)
            .tagged(Variant::Text)
            .tooltip(|| {
                note("No model is set up yet, so nothing can answer")
            })
            .on_activate(crate::welcome::again)
            .boxed()
        },
    )
    .within(bare().shrink(0.0))
}

/// The chat `hub` shows and the agent it is with.
fn seated(hub: Entity) -> Signal<(Entity, Entity)> {
    component::<Convo, _>(hub, |convo| {
        convo
            .map_or((Entity::PLACEHOLDER, Entity::PLACEHOLDER), |c| {
                (c.chat, c.agent)
            })
    })
}

/// `hub`'s transcript, what waits on the chief, and the composer.
fn talk(hub: Entity) -> AnyView {
    let bar = keyed(seated(hub), move |&(_, agent)| {
        chat::message_bar(hub, chips(hub, agent)).boxed()
    })
    .within(bare());
    with_cx(move |cx| {
        let space = &cx.theme().space;
        let (gap, widest) = (space.gap, px(space.thread_width));
        column((chat::transcript(hub), wait::in_chat(hub), bar))
            .fills_height()
            .gap(gap)
            .width(percent(100.0))
            .max_width(widest)
            .margin(UiRect::horizontal(Val::Auto))
    })
    .boxed()
}

/// `hub`'s thread with the agent the chat is with.
pub(super) fn living(hub: Entity) -> impl View {
    let about = keyed(seated(hub), move |&(_, agent)| {
        header(hub, agent).boxed()
    })
    .within(bare());
    let body = keyed(
        component::<Sheet, _>(hub, |sheet| {
            sheet == Some(&Sheet::Details)
        }),
        move |open| match open {
            true => keyed(seated(hub), move |&(_, agent)| {
                details::sheet(hub, agent).boxed()
            })
            .within(filling())
            .boxed(),
            false => talk(hub),
        },
    )
    .within(filling());
    with_cx(move |cx| {
        column((about, body))
            .fills_height()
            .gap(cx.theme().space.gap)
    })
}

/// Reads the prompt of `hub`'s chat agent and turns `hub`'s page to
/// it.
pub(crate) fn show_prompt(world: &mut World, hub: Entity) {
    brief(world, hub);
    show(world, hub, Showing::Prompt);
}

/// Reads the prompt of `hub`'s chat agent for its Prompt page.
pub(super) fn brief(world: &mut World, hub: Entity) {
    let agent = crate::convo::agent_of(world, hub);
    world.entity_mut(hub).insert(Briefing {
        agent: Some(agent),
        ..Briefing::default()
    });
    super::papers::prompt(world, hub, agent);
}

/// Leaves the prompt of an agent a Hub's chat is no longer with.
pub(super) fn leave_prompt(
    mut hubs: Query<(&Convo, &Briefing, &mut Showing)>,
) {
    for (convo, briefing, mut showing) in &mut hubs {
        if *showing == Showing::Prompt
            && briefing.agent != Some(convo.agent)
        {
            *showing = Showing::Thread;
        }
    }
}

/// The prompt's page in `hub` about the agent its chat is with.
fn aside(hub: Entity, body: impl View + 'static) -> impl View {
    let head = keyed(
        component::<Convo, _>(hub, |convo| {
            convo.map_or(Entity::PLACEHOLDER, |convo| convo.agent)
        }),
        move |agent| {
            let name = with_cx(move |cx| {
                row((title("Prompt"), frame().grow(1.0), copy(hub)))
                    .gap(cx.theme().space.gap)
                    .align(AlignItems::Center)
                    .width(percent(100.0))
            });
            page_head(path(hub, *agent, Some("Prompt")), name).boxed()
        },
    )
    .within(bare());
    with_cx(move |cx| {
        column((head, body))
            .fills_height()
            .gap(cx.theme().space.section)
    })
}

/// What heads each section of a prompt, by the server's names.
const SOURCES: [(&str, &str); 10] = [
    ("charter", "Charter"),
    ("machine", "This computer"),
    ("project", "The project"),
    ("character", "Character"),
    ("memory", "Memory"),
    ("skills", "Skills"),
    ("place", "Its place"),
    ("realm", "The realm"),
    ("profiles", "Profiles it may add agents of"),
    ("errand", "Errand"),
];

/// What heads the section `name`.
fn source(name: &str) -> &str {
    SOURCES
        .iter()
        .find(|(known, _)| *known == name)
        .map_or(name, |(_, heading)| heading)
}

/// Puts the whole prompt `hub` shows on the clipboard.
fn copy_prompt(world: &mut World, hub: Entity) {
    let Some(text) = world.get::<Briefing>(hub).map(Briefing::whole)
    else {
        return;
    };
    let Some(mut clipboard) =
        world.get_resource_mut::<bevy::clipboard::Clipboard>()
    else {
        return;
    };
    match clipboard.set_text(text) {
        Ok(()) => {
            if let Some(mut briefing) = world.get_mut::<Briefing>(hub)
            {
                briefing.copied = true;
            }
        }
        Err(e) => {
            bevy::log::warn!("could not copy the prompt: {e:?}");
        }
    }
}

/// The prompt's sections under headings, or why it was not read.
fn prompt_sections(
    prompt: &[protocol::PromptSection],
    failed: Option<&str>,
) -> AnyView {
    if let Some(why) = failed {
        return label(format!("The prompt could not be read: {why}"))
            .tone(Tone::Critical)
            .boxed();
    }
    let sections = prompt
        .iter()
        .map(|section| {
            let name = source(&section.name).to_string();
            // Not Markdown, which would run the lines together.
            let text = hamlet_ui::markdown::page(
                &section.text.replace('\n', "  \n"),
                Tone::Body,
            )
            .boxed();
            column((card_name(name, Tone::Body), text))
                .gap(6.0)
                .boxed()
        })
        .collect::<Vec<_>>();
    // Clear of the scroll bar, which is drawn over the right edge.
    with_cx(move |cx| {
        let line = cx.theme().palette.hairline;
        let gap = cx.theme().space.panel;
        let mut parts = Vec::new();
        for section in sections {
            if !parts.is_empty() {
                parts.push(hairline(line).boxed());
            }
            parts.push(section);
        }
        let page = faded(
            scroll((column(parts).gap(gap),))
                .overflow(Overflow::scroll_x())
                .width(percent(100.0)),
        );
        column((card((page,)),))
            .padding(UiRect::right(px(12.0)))
            .min_width(px(0.0))
    })
    .boxed()
}

/// The way to copy the prompt `hub` shows, once it is read.
fn copy(hub: Entity) -> impl View {
    keyed(
        component::<Briefing, _>(hub, |b| {
            b.map_or((true, false), |b| {
                (b.prompt.is_empty(), b.copied)
            })
        }),
        move |(empty, copied)| {
            let copy =
                move |world: &mut World| copy_prompt(world, hub);
            match (empty, copied) {
                (true, _) => frame().boxed(),
                (false, true) => action(Glyph::Check, "Copied", copy),
                (false, false) => action(Glyph::Notes, "Copy", copy),
            }
        },
    )
    .within(bare())
}

/// The whole of the agent's prompt, part by part, in `hub`.
pub(super) fn prompt_page(hub: Entity) -> impl View {
    let shown = keyed(
        component::<Briefing, _>(hub, |b| {
            b.map(|b| (b.prompt.clone(), b.failed.clone()))
                .unwrap_or_default()
        }),
        |(prompt, failed)| prompt_sections(prompt, failed.as_deref()),
    )
    .within(bare());
    aside(hub, scroll_area((shown,)))
}

#[cfg(test)]
mod tests {
    use bevy::app::App;
    use hamlet_client::outbox::Outbox;

    use super::*;
    use crate::testing::{panel_app, press, words};

    #[test]
    fn a_busy_agent_never_says_it_is_at_rest() {
        let mut app = hub_app();
        let ada = crate::testing::seat_ada(&mut app);
        let world = app.world_mut();
        world.entity_mut(ada).insert((
            Busy,
            Activity {
                doing: Doing::Unknown,
                words: "At rest".into(),
                ..Default::default()
            },
        ));
        assert_eq!(doing_words(world, ada), "");
        world.entity_mut(ada).insert(Activity {
            doing: Doing::Run,
            words: "Running a command".into(),
            ..Default::default()
        });
        assert_eq!(doing_words(world, ada), "Running a command");
    }

    fn hub_app() -> App {
        let mut app = panel_app();
        app.add_plugins((
            chat::plugin,
            crate::hub::plugin,
            wait::plugin,
        ));
        app
    }

    fn ada_app() -> (App, Entity) {
        let mut app = hub_app();
        let ada = crate::testing::seat_ada(&mut app);
        app.insert_resource(hamlet_realm::pick::Selected(Some(
            Thing::Agent(ada),
        )));
        let hub = crate::testing::hub(&mut app);
        app.world_mut()
            .entity_mut(hub)
            .insert((Showing::Thread, Sheet::Details));
        app.update();
        bevy_fynix::mount::<HamletTheme>(
            app.world_mut(),
            super::super::screen(hub),
        );
        app.update();
        (app, hub)
    }

    fn request(app: &App, what: &str) -> serde_json::Value {
        app.world()
            .resource::<Outbox>()
            .iter()
            .map(|message| serde_json::to_value(message).unwrap())
            .filter(|message| message["what"] == what)
            .last()
            .unwrap_or_else(|| panic!("no read {what}"))
    }

    fn has_span(app: &mut App, text: &str) -> bool {
        app.world_mut()
            .query::<&bevy::text::TextSpan>()
            .iter(app.world())
            .any(|span| span.0 == text)
    }

    fn receive(app: &mut App, message: serde_json::Value) {
        hamlet_client::receive(
            app.world_mut(),
            serde_json::from_value(message).unwrap(),
        );
        app.update();
    }

    #[test]
    fn edits_of_the_character_and_of_a_memory_file_return_to_where_they_began()
     {
        use bevy::ecs::observer::On;
        use bevy::ecs::resource::Resource;
        use bevy::ecs::system::ResMut;
        use hamlet_desktop::editor::{Edit, Edited};
        use serde_json::json;
        #[derive(Resource, Default)]
        struct Edits(Vec<Edit>);
        let (mut app, hub) = ada_app();
        app.init_resource::<Edits>().add_observer(
            |edit: On<Edit>, mut edits: ResMut<Edits>| {
                edits.0.push(edit.event().clone());
            },
        );
        let papers = request(&app, "papers");
        receive(
            &mut app,
            json!({"type": "read", "to": papers["id"], "papers": {"memory": [{"path": "farm/pears.md", "description": "", "text": "Pears"}], "learned": [], "character": "", "skills": []}}),
        );
        press(&mut app, "Edit");
        let read = request(&app, "papers");
        assert_eq!(read["full"], true);
        let text = "character ".repeat(1000);
        receive(
            &mut app,
            json!({"type": "read", "to": read["id"], "papers": {"memory": [], "learned": [], "character": text, "skills": []}}),
        );
        let edit =
            app.world().resource::<Edits>().0.last().unwrap().clone();
        assert_eq!(edit.text, text);
        app.world_mut().trigger(Edited {
            key: edit.key.clone(),
            text: "Saved character".into(),
        });
        app.update();
        let sent = app
            .world()
            .resource::<Outbox>()
            .iter()
            .map(|m| serde_json::to_value(m).unwrap())
            .find(|m| m["type"] == "edit")
            .unwrap();
        assert_eq!(sent["doc"], "character");
        assert_eq!(sent["profile"], json!(2));
        assert_eq!(sent["text"], "Saved character");
        receive(
            &mut app,
            json!({"type": "reply", "to": sent["id"], "kind": "error", "text": "Character rejected"}),
        );
        assert!(
            words(&mut app)
                .iter()
                .any(|text| text == "Character rejected")
        );
        // A memory file is removed by sending no text.
        super::super::papers::edit_memory(
            app.world_mut(),
            hub,
            "farm/pears.md".into(),
        );
        let read = request(&app, "papers");
        receive(
            &mut app,
            json!({"type": "read", "to": read["id"], "papers": {"memory": [{"path": "farm/pears.md", "description": "", "text": "Whole pears"}], "learned": [], "character": "", "skills": []}}),
        );
        let edit =
            app.world().resource::<Edits>().0.last().unwrap().clone();
        assert_eq!(edit.text, "Whole pears");
        app.world_mut().trigger(Edited {
            key: edit.key,
            text: "Ripe pears".into(),
        });
        app.update();
        let sent = app
            .world()
            .resource::<Outbox>()
            .iter()
            .map(|m| serde_json::to_value(m).unwrap())
            .filter(|m| m["doc"] == "memory")
            .last()
            .unwrap();
        assert_eq!(sent["of"], json!({"agent": 2}));
        assert_eq!(sent["path"], "farm/pears.md");
        assert_eq!(sent["text"], "Ripe pears");
        super::super::papers::remove_memory(
            app.world_mut(),
            hub,
            "farm/pears.md".into(),
        );
        let removal = app
            .world()
            .resource::<Outbox>()
            .iter()
            .map(|m| serde_json::to_value(m).unwrap())
            .filter(|m| m["doc"] == "memory")
            .last()
            .unwrap();
        assert_eq!(removal["text"], "");
    }

    fn select_scout(app: &mut App) {
        use hamlet_client::chats::Chat;
        let mut state = hamlet_testing::realm::state();
        state
            .agents
            .push(hamlet_testing::realm::agent(3, "home", false));
        hamlet_client::receive(
            app.world_mut(),
            protocol::ServerMessage::State(state),
        );
        let agent =
            hamlet_client::realm::named(app.world_mut(), "agent#3")
                .unwrap();
        let to = protocol::AgentId(3);
        let chat = app
            .world_mut()
            .spawn(Chat(protocol::ChatRef { with: to }))
            .id();
        let hub = crate::testing::hub(app);
        app.world_mut().entity_mut(hub).insert(Convo {
            chat,
            agent,
            with: Some("agent#3".into()),
        });
        app.update();
    }

    #[test]
    fn late_reads_cannot_fill_the_next_agents_pages() {
        use serde_json::json;
        let (mut app, hub) = ada_app();
        let papers = request(&app, "papers");
        show_prompt(app.world_mut(), hub);
        let prompt = request(&app, "prompt");
        select_scout(&mut app);
        let scout = request(&app, "papers");
        assert_eq!(scout["of"], json!({"agent": 3}));
        receive(
            &mut app,
            json!({"type": "read", "to": scout["id"], "papers": {"memory": [{"path": "notes.md", "description": "", "text": "Scout notes"}], "learned": [], "character": "Scout character", "skills": []}}),
        );
        receive(
            &mut app,
            json!({"type": "read", "to": papers["id"], "papers": {"memory": [{"path": "notes.md", "description": "", "text": "Wrong notes"}], "learned": [], "character": "Wrong character", "skills": []}}),
        );
        receive(
            &mut app,
            json!({"type": "read", "to": prompt["id"], "prompt": [{"name": "charter", "text": "Wrong prompt"}]}),
        );
        // The prompt page is left for the thread of the next agent.
        assert_eq!(
            *app.world().get::<Showing>(hub).unwrap(),
            Showing::Thread
        );
        assert!(has_span(&mut app, "Scout character"));
        assert!(!has_span(&mut app, "Wrong character"));
        press(&mut app, "notes.md");
        app.update();
        assert!(has_span(&mut app, "Scout notes"));
        assert!(!has_span(&mut app, "Wrong notes"));
        assert!(
            app.world()
                .get::<Briefing>(hub)
                .unwrap()
                .prompt
                .is_empty()
        );
    }
}
