//! A new listing: what kind it is, as a card each, then which of the
//! realm's agents, hamlets or tools it sells, searched for, then
//! Continue, which packs it and uploads it as a draft.

use bevy::ecs::component::Component;
use bevy::ecs::hierarchy::Children;
use bevy::ecs::query::With;
use bevy::ecs::system::{Query, ResMut};
use bevy::ecs::world::World;
use bevy::text::EditableText;
use bevy::ui::{AlignItems, UiRect, px};
use bevy_fynix::tokens::Tone;
use bevy_fynix::views::{
    BehaviorExt, FrameProps, button, column, label, row, scroll,
    text_field,
};
use bevy_fynix::{
    Binding, ScopedExt, ViewExt, derived, keyed, resource,
};
use hamlet_protocol::client::Packing;
use hamlet_ui::AnyView;
use hamlet_ui::styles::{
    Fills, bare, buttons, card_choice, command, good_action, note,
    text_input,
};
use hamlet_ui::widgets::effects::Variant;
use hamlet_ui::widgets::icons::Glyph;
use hamlet_ui::widgets::platform::{DisplayText, Wraps};

use super::items::{Item, items_of};
use super::look::{dimmed, grid, idle, initial, plain_pill};
use super::{Desk, Room, open_list, takes};
use crate::bazaar::market::lot::{Kind, price_words};
use crate::bazaar::market::sell::Step;
use crate::bazaar::market::{
    Housed, Market, Offer, Selling, ask_tools, sell,
};
use crate::bazaar::view::parts::{crumb, problem, section};
use crate::roll::{agents_moved, either, hamlets_moved, moved};

/// The longest a listing's first title is, in letters.
const TITLE: usize = 60;

/// The field the realm's items are searched in.
#[derive(Component)]
pub(super) struct Search;

/// The new listing's page.
pub(super) fn page() -> AnyView {
    let body = column((kinds(), items()))
        .gap(20.0)
        .padding(UiRect::bottom(px(12.0)));
    column((
        crumb("Yours", open_list, "New listing".into()),
        scroll((body,)).fills_height(),
        foot(),
    ))
    .gap(14.0)
    .fills_height()
    .boxed()
}

/// The kinds of listing, a card each.
fn kinds() -> AnyView {
    let now = derived(|world: &World| {
        let rules = world.resource::<Market>().rules.clone();
        let narrow = world.resource::<Room>().narrow;
        (world.resource::<Desk>().new.kind, rules, narrow)
    })
    .when(either(
        either(moved::<Desk>(), moved::<Market>()),
        moved::<Room>(),
    ));
    let cards = keyed(now, |(chosen, rules, narrow)| {
        let offer = |kind| {
            rules
                .as_ref()
                .and_then(|rules| {
                    rules.kinds.iter().find(|one| one.kind == kind)
                })
                .copied()
        };
        let open = |kind| match offer(kind) {
            Some(offer) => offer.is_open,
            None => kind != Kind::Tools,
        };
        let card = |kind, name, about| {
            let lit = *chosen == Some(kind);
            let fee = offer(kind).map(|one| one.verify_cents);
            match open(kind) {
                true => kind_card(kind, name, about, fee, lit),
                false => dimmed(card_body(
                    name,
                    about,
                    note("Coming soon").boxed(),
                )),
            }
        };
        let cards = vec![
            card(
                Kind::Agent,
                "Agent",
                "One of your agents, with its skills and character.",
            ),
            card(
                Kind::Hamlet,
                "Hamlet",
                "A whole hamlet, with its agents.",
            ),
            card(Kind::Tools, "Tools", "Tools other agents can use."),
        ];
        grid(cards, if *narrow { 1 } else { 3 })
    })
    .within(bare());
    section("What you sell", cards.boxed())
}

/// A kind's card: its name, what it is and its fee to verify.
fn kind_card(
    kind: Kind,
    name: &'static str,
    about: &'static str,
    fee: Option<u32>,
    lit: bool,
) -> AnyView {
    let fee = match fee {
        Some(cents) => {
            format!("+ optional verification {}", price_words(cents))
        }
        None => "+ optional verification".to_string(),
    };
    let body = card_body(
        name,
        about,
        label(fee).size(12.0).tone(Tone::Accent).boxed(),
    );
    button(body)
        .grow(1.0)
        .rules(card_choice(lit))
        .tagged(Variant::Default)
        .on_activate(move |world: &mut World| {
            let mut desk = world.resource_mut::<Desk>();
            desk.new.kind = Some(kind);
            desk.new.picked.clear();
            if kind == Kind::Tools {
                ask_tools(world);
            }
        })
        .boxed()
}

fn card_body(
    name: &'static str,
    about: &'static str,
    foot: AnyView,
) -> AnyView {
    column((
        label(name).size(13.0).bold(true).tagged(DisplayText),
        label(about).size(12.0).bold(false).tone(Tone::Dim),
        foot,
    ))
    .gap(6.0)
    .boxed()
}

/// The realm's items of the kind chosen, searched, a card each.
fn items() -> AnyView {
    let now = derived(|world: &World| {
        let desk = world.resource::<Desk>();
        let kind =
            desk.new.kind.filter(|kind| takes(world, *kind))?;
        let words = desk.new.search.trim().to_lowercase();
        let all = items_of(world, kind)
            .into_iter()
            .filter(|item| item.name.to_lowercase().contains(&words))
            .collect::<Vec<_>>();
        let narrow = world.resource::<Room>().narrow;
        let problem = match &world.resource::<Housed>().tools {
            Some(Err(why)) if kind == Kind::Tools => {
                Some(why.clone())
            }
            _ => None,
        };
        Some((
            kind,
            all,
            desk.new.picked.clone(),
            words,
            narrow,
            problem,
        ))
    })
    .when(either(
        either(
            either(moved::<Desk>(), moved::<Market>()),
            either(hamlets_moved(), agents_moved()),
        ),
        either(moved::<Room>(), moved::<Housed>()),
    ));
    let cards = keyed(now, |now| {
        let Some((kind, all, picked, words, narrow, why)) = now
        else {
            return bare().boxed();
        };
        let noun = kind.name().to_lowercase();
        let cards = match (all.is_empty(), why) {
            (true, Some(why)) => {
                problem(format!("The tools could not be had: {why}"))
            }
            (true, None) if words.is_empty() => match kind {
                Kind::Tools => note(
                    "No tool added by hand can be sold: a folder \
                     with a manifest.json in the realm's tools, its \
                     name in lowercase letters, digits, - and _.",
                )
                .boxed(),
                _ => note(format!(
                    "Your realm has no {noun}s to sell."
                ))
                .boxed(),
            },
            (true, None) => {
                note(format!("No {noun}s match \"{words}\".")).boxed()
            }
            (false, _) => grid(
                all.iter()
                    .map(|item| {
                        item_card(
                            item,
                            *kind,
                            picked.contains(&item.key),
                        )
                    })
                    .collect(),
                if *narrow { 1 } else { 2 },
            ),
        };
        column((cards,)).gap(0.0).boxed()
    })
    .within(bare());
    let shown = derived(|world: &World| {
        let kind = world.resource::<Desk>().new.kind;
        kind.filter(|kind| takes(world, *kind))
    })
    .when(either(moved::<Desk>(), moved::<Market>()));
    let search = keyed(shown, |kind| {
        let Some(kind) = kind else {
            return bare().boxed();
        };
        let noun = kind.name().to_lowercase();
        let field = text_field(Binding::new(
            resource::<Desk, _>(|desk| desk.new.search.clone()),
            |world: &mut World, words: String| {
                world.resource_mut::<Desk>().new.search = words;
            },
        ))
        .rules(text_input)
        .tagged(Search);
        let head = match kind {
            Kind::Hamlet => "Which hamlet",
            Kind::Tools => "Which tools",
            Kind::Agent => "Which agent",
        };
        section(
            head,
            column((
                field,
                note(format!("Search your {noun}s by name.")),
            ))
            .gap(6.0)
            .boxed(),
        )
    })
    .within(bare());
    column((search, cards)).gap(10.0).boxed()
}

/// An item's card: its initial, name, what it is and its counts.
fn item_card(item: &Item, kind: Kind, lit: bool) -> AnyView {
    let mut facts = item
        .counts
        .iter()
        .map(|count| plain_pill(count.clone()))
        .collect::<Vec<_>>();
    if item.listed {
        facts.push(plain_pill("already listed"));
    }
    let body = row((
        initial(&item.name, 36.0),
        column((
            label(item.name.clone()).size(13.0).bold(true),
            label(item.about.clone())
                .size(12.0)
                .bold(false)
                .tone(Tone::Dim),
            row(facts).gap(6.0).tagged(Wraps),
        ))
        .gap(4.0)
        .fills_width(),
    ))
    .gap(10.0)
    .grow(1.0);
    if item.listed {
        return dimmed(body.boxed());
    }
    let key = item.key.clone();
    button(body)
        .grow(1.0)
        .rules(card_choice(lit))
        .tagged(Variant::Default)
        .on_activate(move |world: &mut World| {
            let picked = &mut world.resource_mut::<Desk>().new.picked;
            match (kind, picked.iter().position(|one| *one == key)) {
                (Kind::Tools, Some(at)) => {
                    picked.remove(at);
                }
                (Kind::Tools, None) => picked.push(key.clone()),
                _ => *picked = vec![key.clone()],
            }
        })
        .boxed()
}

/// The foot of the page: how the sale goes, and Continue.
fn foot() -> AnyView {
    let now = derived(|world: &World| {
        let desk = world.resource::<Desk>();
        let step = world
            .resource::<Selling>()
            .0
            .as_ref()
            .filter(|_| desk.selling)
            .map(|sale| sale.step.clone());
        (!desk.new.picked.is_empty(), step, desk.problem.clone())
    })
    .when(either(moved::<Desk>(), moved::<Selling>()));
    keyed(now, |(picked, step, problem_now)| {
        let going = match step {
            Some(Step::Packing(_)) => Some("Packing it..."),
            Some(Step::Creating) => Some("Making the listing..."),
            Some(Step::Uploading) => Some("Uploading it..."),
            _ => None,
        };
        let words = match going {
            Some(going) => note(going).boxed(),
            None if *picked => note(
                "It is packed and kept as a draft when you continue.",
            )
            .boxed(),
            None => bare().boxed(),
        };
        let mut pressed = vec![command("Cancel", open_list).boxed()];
        pressed.push(match (picked, going) {
            (true, None) => {
                good_action(Glyph::Into, "Continue", carry_on)
            }
            _ => idle("Continue", None),
        });
        let mut parts = vec![
            row((column((words,)).fills_width(), buttons(pressed)))
                .gap(12.0)
                .align(AlignItems::Center)
                .tagged(Wraps)
                .boxed(),
        ];
        if let Some(Step::Failed(why)) = step {
            parts.push(problem(why.clone()));
        }
        parts.extend(problem_now.clone().map(problem));
        column(parts).gap(6.0).boxed()
    })
    .within(bare())
    .boxed()
}

/// Packs what was chosen and uploads it as a new listing's draft.
fn carry_on(world: &mut World) {
    let desk = world.resource::<Desk>();
    let Some(kind) = desk.new.kind else {
        return;
    };
    let keys = desk.new.picked.clone();
    let chosen = items_of(world, kind)
        .into_iter()
        .filter(|item| keys.contains(&item.key))
        .collect::<Vec<_>>();
    let Some(first) = chosen.first() else {
        world.resource_mut::<Desk>().problem =
            Some("It is no longer in your realm.".into());
        return;
    };
    let wares = match kind {
        Kind::Tools => Packing::Tools {
            tools: chosen
                .iter()
                .flat_map(|item| match &item.wares {
                    Packing::Tools { tools } => tools.clone(),
                    _ => Vec::new(),
                })
                .collect(),
        },
        _ => first.wares.clone(),
    };
    let title = first.name.chars().take(TITLE).collect::<String>();
    let key = first.key.clone();
    let mut desk = world.resource_mut::<Desk>();
    desk.selling = true;
    desk.making = Some(key);
    desk.problem = None;
    sell(
        world,
        Offer {
            id: None,
            kind,
            title,
            wares,
        },
    );
}

/// Follows what the realm's items are searched for as it is typed.
pub(super) fn searching(
    fields: Query<&Children, With<Search>>,
    texts: Query<&EditableText>,
    mut desk: ResMut<Desk>,
) {
    let typed = fields
        .iter()
        .flat_map(|children| children.iter())
        .find_map(|child| texts.get(*child).ok());
    if let Some(text) = typed
        && text.value() != desk.new.search.as_str()
    {
        desk.new.search = text.value().to_string();
    }
}
