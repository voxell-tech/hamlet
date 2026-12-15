//! The seller's desk, laid out as Settings lays out its pages: a
//! form to put an agent, a hamlet or tools up for sale, or to change
//! a listing, its cover and upload a new version of it, and the page
//! of what the chief sells and has bought, listed as the Hub lists
//! its hamlets.

use bevy::ecs::entity::Entity;
use bevy::ecs::query::{With, Without};
use bevy::ecs::resource::Resource;
use bevy::ecs::world::World;
use bevy::ui::{AlignItems, percent};
use bevy_fynix::tokens::Tone;
use bevy_fynix::views::{
    BehaviorExt, FrameProps, column, dropdown, label, row, scroll,
    text_field,
};
use bevy_fynix::{
    Binding, ScopedExt, ViewExt, derived, keyed, resource,
};
use hamlet_client::realm::{
    HamletAgent, Identity, Left, LivesIn, shown_of,
};
use hamlet_protocol::client::{AgentId, PackableTool, Packing};
use hamlet_ui::AnyView;
use hamlet_ui::styles::{
    Fills, ICON, action, bare, buttons, command, filling, headed,
    note, segmented_words, text_input,
};
use hamlet_ui::widgets::icons::{Glyph, glyph};
use hamlet_ui::widgets::platform::DisplayText;
use hamlet_ui::widgets::switch::labelled_switch;

use super::covers::{chosen, now_of};
use super::parts::{
    Line, crumb, mark as accent, nothing, outcome, page_head,
    problem, section, sections, setting, wide,
};
use super::wares::{open_lot, price as price_of};
use super::{account, trade};
use crate::bazaar::covers::{
    MOST_BYTES, MOST_SIDE, Pick, Picked, pick,
};
use crate::bazaar::listings::SELLERS_SHARE;
use crate::bazaar::market::deal::hamlets_of;
use crate::bazaar::market::lot::{
    Check, Draft, Kind, Lot, Me, Owned, Stage, Status, price_words,
    semver,
};
use crate::bazaar::market::sell::Step;
use crate::bazaar::market::{
    self, Housed, Market, Offer, Selling, ask_account, ask_rules,
    ask_tools,
};
use crate::roll::{agents_moved, either, hamlets_moved, moved};

/// The longest a title, a summary, a description and a kind of
/// hamlet may be, in letters, and the most tags and letters of each.
const TITLE: usize = 60;
const SUMMARY: usize = 140;
const DESCRIPTION: usize = 5000;
const HAMLET_KIND: usize = 60;
const TAGS: usize = 8;
const TAG: usize = 24;

/// The least a paid listing costs in cents until the bazaar says
/// otherwise, and the most it may.
const LEAST_CENTS: u32 = 99;
const MOST_CENTS: u32 = 50_000;

/// What the chief is doing at the seller's desk.
#[derive(Resource, Clone, PartialEq, Debug, Default)]
pub(crate) struct Desk {
    /// The desk's page open in place of the stall's, if one is.
    pub page: Option<Page>,
    pub form: Form,
}

/// A page of the desk.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) enum Page {
    Form,
    Yours,
}

/// The listing being put up or changed.
#[derive(Clone, PartialEq, Debug)]
pub(crate) struct Form {
    /// The listing changed; `None` for a new one.
    pub id: Option<String>,
    pub kind: Kind,
    pub title: String,
    pub summary: String,
    pub description: String,
    /// Separated by commas.
    pub tags: String,
    /// In dollars, empty or `0` for free.
    pub price: String,
    /// The newest version of the listing changed is out, so what is
    /// changed goes up as a new version.
    pub locked: bool,
    /// A new version is uploaded with it.
    pub upload: bool,
    /// What is sold, by its place among the choices of its kind.
    pub chosen: Vec<usize>,
    pub notes: bool,
    /// Empty for the bazaar's next.
    pub version: String,
    /// What kind of hamlet it is, for a hamlet.
    pub hamlet_kind: String,
    /// Why the form cannot be sent as it is.
    pub problem: Option<String>,
}

impl Default for Form {
    fn default() -> Self {
        Form {
            id: None,
            kind: Kind::Agent,
            title: String::new(),
            summary: String::new(),
            description: String::new(),
            tags: String::new(),
            price: String::new(),
            locked: false,
            upload: true,
            chosen: vec![0],
            notes: false,
            version: String::new(),
            hamlet_kind: String::new(),
            problem: None,
        }
    }
}

/// A field of the form.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Field {
    Title,
    Summary,
    Description,
    Tags,
    Price,
    Version,
    HamletKind,
}

impl Field {
    fn of(self, form: &mut Form) -> &mut String {
        match self {
            Field::Title => &mut form.title,
            Field::Summary => &mut form.summary,
            Field::Description => &mut form.description,
            Field::Tags => &mut form.tags,
            Field::Price => &mut form.price,
            Field::Version => &mut form.version,
            Field::HamletKind => &mut form.hamlet_kind,
        }
    }
}

/// Opens the form to put up a new listing of `kind`, or `lot` to
/// change it.
pub(crate) fn open_form(
    world: &mut World,
    kind: Kind,
    lot: Option<&Lot>,
) {
    let kind = lot.map_or(kind, |lot| lot.kind);
    let locked = lot.is_some_and(|lot| {
        world
            .resource::<Market>()
            .sold(&lot.id)
            .is_some_and(|sold| {
                sold.versions.first().is_some_and(|newest| {
                    newest.stage != Stage::Draft
                })
            })
    });
    let form = match lot {
        None => Form {
            kind,
            ..Form::default()
        },
        Some(lot) => Form {
            id: Some(lot.id.clone()),
            kind,
            title: lot.title.clone(),
            summary: lot.summary.clone(),
            description: lot.description.clone(),
            tags: lot.tags.join(", "),
            price: match lot.price_cents {
                0 => String::new(),
                cents => {
                    format!("{}.{:02}", cents / 100, cents % 100)
                }
            },
            locked,
            upload: lot.latest.is_none() || locked,
            ..Form::default()
        },
    };
    let mut desk = world.resource_mut::<Desk>();
    desk.form = form;
    desk.page = Some(Page::Form);
    world.resource_mut::<Selling>().0 = None;
    *world.resource_mut::<Pick>() = Pick::default();
    ask_rules(world);
    if kind == Kind::Tools {
        ask_tools(world);
    }
}

/// Opens the form to change the listing `id` of the chief's.
pub(crate) fn open_edit(world: &mut World, id: &str) {
    let lot = world.resource::<Market>().lot(id).cloned();
    if let Some(lot) = lot {
        open_form(world, lot.kind, Some(&lot));
    }
}

/// Opens the page of what the chief sells and has bought.
pub(crate) fn open_yours(world: &mut World) {
    world.resource_mut::<Desk>().page = Some(Page::Yours);
    ask_account(world);
}

fn close(world: &mut World) {
    world.resource_mut::<Desk>().page = None;
}

/// The desk's page open, if one is, else the stall's page `stall`
/// makes. `back` names the stall on the way back to it.
pub(crate) fn or(
    back: &'static str,
    stall: impl Fn() -> AnyView + Send + Sync + 'static,
) -> AnyView {
    let page = resource::<Desk, _>(|desk| desk.page);
    keyed(page, move |page| match page {
        Some(Page::Form) => form(back),
        Some(Page::Yours) => yours(back),
        None => stall(),
    })
    .within(filling())
    .boxed()
}

/// A living agent: its id, the name it is shown by and the name of
/// its hamlet.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Living {
    pub id: AgentId,
    pub name: String,
    pub hamlet: String,
}

/// The living agents of the realm, by hamlet then name.
fn agents_of(world: &World) -> Vec<Living> {
    let Some(mut query) = world.try_query_filtered::<(
        Entity,
        &Identity,
        &LivesIn,
    ), (With<HamletAgent>, Without<Left>)>() else {
        return Vec::new();
    };
    let mut all = query
        .iter(world)
        .map(|(agent, identity, lives)| Living {
            id: identity.0,
            name: shown_of(world, agent),
            hamlet: shown_of(world, lives.0),
        })
        .collect::<Vec<_>>();
    all.sort_by(|a, b| {
        (&a.hamlet, &a.name, a.id.0)
            .cmp(&(&b.hamlet, &b.name, b.id.0))
    });
    all
}

/// What can be sold as a listing of `kind`, by name: the living
/// `agents`, the `hamlets` by id and shown name, and the `tools`.
pub(crate) fn choices(
    agents: &[Living],
    hamlets: &[(String, String)],
    tools: &[PackableTool],
    kind: Kind,
) -> Vec<(String, Packing)> {
    match kind {
        Kind::Agent => agents
            .iter()
            .map(|agent| {
                (
                    format!("{} of {}", agent.name, agent.hamlet),
                    Packing::Agent {
                        agent: agent.id,
                        notes: false,
                    },
                )
            })
            .collect(),
        Kind::Hamlet => hamlets
            .iter()
            .map(|(id, shown)| {
                (
                    shown.clone(),
                    Packing::Hamlet {
                        hamlet: id.clone(),
                        kind: String::new(),
                        notes: false,
                    },
                )
            })
            .collect(),
        Kind::Tools => tools
            .iter()
            .map(|tool| {
                (
                    tool.name.clone(),
                    Packing::Tools {
                        tools: vec![tool.name.clone()],
                    },
                )
            })
            .collect(),
    }
}

/// The choices of the form's kind as the world stands.
fn choices_now(world: &World, kind: Kind) -> Vec<(String, Packing)> {
    let tools = match &world.resource::<Housed>().tools {
        Some(Ok(tools)) => tools.clone(),
        _ => Vec::new(),
    };
    choices(&agents_of(world), &hamlets_of(world), &tools, kind)
}

/// The price typed, in cents, or why it is not one; `least` is the
/// least a paid listing may cost.
pub(crate) fn cents(price: &str, least: u32) -> Result<u32, String> {
    let price = price.trim().trim_start_matches('$');
    if price.is_empty() {
        return Ok(0);
    }
    let dollars = price
        .parse::<f64>()
        .ok()
        .filter(|dollars| dollars.is_finite() && *dollars >= 0.0)
        .ok_or(
            "Write the price as a number of dollars, such as 4.99.",
        )?;
    match (dollars * 100.0).round() as u32 {
        0 => Ok(0),
        cents if (least..=MOST_CENTS).contains(&cents) => Ok(cents),
        _ => Err(format!(
            "Make it free, or price it from {} to {}.",
            price_words(least),
            price_words(MOST_CENTS)
        )),
    }
}

/// The tags typed, or why they are not.
pub(crate) fn tags(typed: &str) -> Result<Vec<String>, String> {
    let mut all = Vec::<String>::new();
    for tag in typed.split(',') {
        let tag = tag.trim().to_lowercase();
        if tag.is_empty() || all.contains(&tag) {
            continue;
        }
        if tag.chars().count() > TAG {
            return Err(format!(
                "Shorten each tag to at most {TAG} letters."
            ));
        }
        all.push(tag);
    }
    if all.len() > TAGS {
        return Err(format!("Give it at most {TAGS} tags."));
    }
    Ok(all)
}

/// What `form` packs among `choices`, or why there is nothing.
fn wares(
    form: &Form,
    choices: &[(String, Packing)],
    hamlet_kind: &str,
) -> Result<Packing, String> {
    let mut chosen = form
        .chosen
        .iter()
        .filter_map(|at| choices.get(*at))
        .map(|(_, wares)| wares.clone());
    let notes = form.notes;
    match chosen.next() {
        None => Err("Choose what you sell.".into()),
        Some(Packing::Tools { mut tools }) => {
            for more in chosen {
                if let Packing::Tools { tools: more } = more {
                    tools.extend(more);
                }
            }
            Ok(Packing::Tools { tools })
        }
        Some(Packing::Hamlet { hamlet, .. }) => Ok(Packing::Hamlet {
            hamlet,
            kind: hamlet_kind.to_string(),
            notes,
        }),
        Some(Packing::Agent { agent, .. }) => {
            Ok(Packing::Agent { agent, notes })
        }
    }
}

/// What `form` sends, its wares among `choices`, or why it cannot be
/// sent; `least` is the least a paid listing may cost and `me` the
/// one who sells, if they are known.
pub(crate) fn offer(
    form: &Form,
    choices: &[(String, Packing)],
    me: Option<&Me>,
    least: u32,
    publish: bool,
) -> Result<Offer, String> {
    let title = form.title.trim();
    let summary = form.summary.trim();
    let hamlet_kind = form.hamlet_kind.trim();
    if title.is_empty() || title.chars().count() > TITLE {
        return Err(format!(
            "Give it a title of at most {TITLE} letters."
        ));
    }
    if summary.is_empty() || summary.chars().count() > SUMMARY {
        return Err(format!(
            "Write a summary, a line of at most {SUMMARY} letters."
        ));
    }
    if form.description.chars().count() > DESCRIPTION {
        return Err(format!(
            "Shorten the description to at most {DESCRIPTION} \
             letters."
        ));
    }
    if form.upload
        && form.kind == Kind::Hamlet
        && (hamlet_kind.is_empty()
            || hamlet_kind.chars().count() > HAMLET_KIND)
    {
        return Err(format!(
            "Say what kind of hamlet it is, in at most \
             {HAMLET_KIND} letters."
        ));
    }
    let price_cents = cents(&form.price, least)?;
    if publish && let Some(me) = me {
        if !me.has_terms {
            return Err("Agree to the seller terms before you put \
                        anything up for sale: choose Read the \
                        seller terms, under Seller."
                .into());
        }
        if price_cents > 0 && !me.payouts.can_charge() {
            return Err("To sell for a price, set up payouts \
                        first, under Seller, or make it free."
                .into());
        }
    }
    let version = form.version.trim();
    if !version.is_empty() && semver(version).is_none() {
        return Err("Write the version as three numbers, such as \
                    1.0.0, or leave it empty for the next."
            .into());
    }
    let wares = match form.upload {
        false => None,
        true => Some(wares(form, choices, hamlet_kind)?),
    };
    if form.id.is_none() && wares.is_none() {
        return Err("Choose what you sell.".into());
    }
    Ok(Offer {
        id: form.id.clone(),
        draft: Draft {
            kind: form.kind,
            title: title.to_string(),
            summary: summary.to_string(),
            description: form.description.trim().to_string(),
            tags: tags(&form.tags)?,
            price_cents,
        },
        wares,
        version: version.to_string(),
        cover: None,
        publish,
    })
}

fn send(world: &mut World, publish: bool) {
    let market = world.resource::<Market>();
    let me = market.me.clone();
    let least = market
        .rules
        .as_ref()
        .map_or(LEAST_CENTS, |rules| rules.min_price_cents);
    if publish && me.as_ref().is_some_and(|me| !me.has_terms) {
        // The seller terms come first, as publishing needs them.
        world.resource_mut::<Desk>().form.problem = None;
        return market::read_terms(world);
    }
    let form = world.resource::<Desk>().form.clone();
    let choices = choices_now(world, form.kind);
    let cover = match &world.resource::<Pick>().state {
        Picked::Nothing => Ok::<_, String>(None),
        Picked::Got(picture) => Ok(Some((
            picture.bytes.clone(),
            picture.media.to_string(),
        ))),
        Picked::Fetching => Err("Wait for the cover to come, or \
                                 clear where it is."
            .into()),
        Picked::Failed(_) => Err("The cover could not be had: \
                                  clear where it is, or give \
                                  another."
            .into()),
    };
    let offered = offer(&form, &choices, me.as_ref(), least, publish)
        .and_then(|offer| {
            Ok(Offer {
                cover: cover?,
                ..offer
            })
        });
    match offered {
        Ok(offer) => {
            world.resource_mut::<Desk>().form.problem = None;
            market::sell(world, offer);
        }
        Err(why) => {
            world.resource_mut::<Desk>().form.problem = Some(why);
        }
    }
}

fn edit(world: &mut World, change: impl FnOnce(&mut Form)) {
    change(&mut world.resource_mut::<Desk>().form);
}

/// A field of the form: its name, the words in it and its hint.
fn line(
    name: &'static str,
    which: Field,
    hint: &'static str,
) -> AnyView {
    let value = resource::<Desk, _>(move |desk| {
        let mut form = desk.form.clone();
        which.of(&mut form).clone()
    });
    let typed = text_field(Binding::new(
        value,
        move |world: &mut World, typed: String| {
            edit(world, |form| *which.of(form) = typed);
        },
    ))
    .rules(text_input)
    .boxed();
    setting(name, typed, (!hint.is_empty()).then(|| hint.to_string()))
}

/// A part of the form under its head, as Settings heads the parts of
/// a page: its icon and its name, over `settings`.
fn part_of(
    which: Glyph,
    title: &'static str,
    settings: Vec<AnyView>,
) -> AnyView {
    let mut all = vec![
        headed(
            glyph(which, ICON),
            label(title)
                .size(12.0)
                .bold(true)
                .tone(Tone::Faint)
                .tagged(DisplayText),
        )
        .boxed(),
    ];
    all.extend(settings);
    column(all).gap(12.0).boxed()
}

/// A page of the desk: the way back to the stall `back`, then `body`
/// in a scroll.
fn desk_page(
    back: &'static str,
    here: &str,
    body: AnyView,
) -> AnyView {
    column((
        crumb(back, close, here.to_string()),
        scroll((body,)).fills_height(),
    ))
    .gap(14.0)
    .fills_height()
    .boxed()
}

/// The form to put up or change a listing, as Settings lays out a
/// page: its head, its parts each under a section name, and the
/// buttons that send it at its end.
fn form(back: &'static str) -> AnyView {
    let now = derived(|world: &World| {
        let form = &world.resource::<Desk>().form;
        let changed = form.id.as_ref().map(|id| {
            world
                .resource::<Market>()
                .lot(id)
                .map_or(String::new(), |lot| lot.title.clone())
        });
        (changed, form.kind)
    })
    .when(either(moved::<Desk>(), moved::<Market>()));
    keyed(now, move |(changed, kind)| {
        let editing = changed.is_some();
        let (here, head, about) = match (changed, kind) {
            (Some(title), _) => (
                "Change",
                format!("Change {title}"),
                "Change how it is listed, or upload a new version \
                 of it.",
            ),
            (None, kind) => {
                let head = match kind {
                    Kind::Agent => "Sell an agent",
                    Kind::Hamlet => "Sell a hamlet",
                    Kind::Tools => "Sell tools",
                };
                (
                    "Sell",
                    head.to_string(),
                    "Put up what you made, for other chiefs to buy \
                     at the bazaar.",
                )
            }
        };
        let mut parts = vec![
            page_head(
                &head,
                note(about).boxed(),
                String::new(),
                None,
            ),
            part_of(
                Glyph::Lower,
                "What you sell",
                vec![kinds(), sold()],
            ),
            part_of(
                Glyph::Rename,
                "How it is listed",
                vec![
                    line(
                        "Title",
                        Field::Title,
                        "What it is called, in at most 60 letters.",
                    ),
                    line(
                        "Summary",
                        Field::Summary,
                        "What it does, in one line of at most 140 \
                         letters, on its row.",
                    ),
                    line(
                        "Description",
                        Field::Description,
                        "All a buyer should know, on its page under \
                         the summary.",
                    ),
                    line(
                        "Tags",
                        Field::Tags,
                        "Words it is found by, separated by commas, \
                         at most 8.",
                    ),
                ],
            ),
            part_of(Glyph::Picture, "Cover", vec![cover()]),
            part_of(Glyph::Coins, "Price", vec![price()]),
            part_of(
                Glyph::Profile,
                "Seller",
                vec![account::seller()],
            ),
        ];
        // Where it stands, and why the checks rejected it, first.
        if editing {
            parts.insert(
                1,
                part_of(
                    Glyph::Book,
                    "On the shelves",
                    vec![shelves()],
                ),
            );
        }
        parts.push(footer());
        parts.push(trade::account("to put it up."));
        desk_page(back, here, sections(parts))
    })
    .within(filling())
    .boxed()
}

/// The kind of listing put up, while it is a new one.
fn kinds() -> AnyView {
    keyed(
        resource::<Desk, _>(|desk| {
            (desk.form.id.is_some(), desk.form.kind)
        }),
        |(editing, now)| {
            if *editing {
                return nothing();
            }
            let all = [Kind::Agent, Kind::Hamlet, Kind::Tools];
            let at =
                all.iter().position(|kind| kind == now).unwrap_or(0);
            let pick = segmented_words(
                ["An agent", "A hamlet", "Tools"],
                at,
                move |world, at| {
                    let kind = all[at];
                    if kind == Kind::Tools {
                        ask_tools(world);
                    }
                    edit(world, |form| {
                        form.kind = kind;
                        form.chosen = vec![0];
                    });
                },
            );
            setting("Kind", pick.boxed(), None)
        },
    )
    .within(bare())
    .boxed()
}

/// What the choice of what is sold is drawn from.
#[derive(Clone, PartialEq)]
struct Choosing {
    kind: Kind,
    editing: bool,
    locked: bool,
    upload: bool,
    names: Vec<String>,
    chosen: Vec<usize>,
    notes: bool,
    /// Why the tools could not be had, for tools.
    problem: Option<String>,
}

/// A switch with its words beside it.
fn switch(
    words: impl Into<String>,
    on: bool,
    set: impl Fn(&mut World, bool) + Send + Sync + 'static,
) -> AnyView {
    labelled_switch(words.into(), on, set).boxed()
}

/// The choice of what is packed as the listing's version.
fn sold() -> AnyView {
    let now = derived(|world: &World| {
        let form = &world.resource::<Desk>().form;
        let problem =
            match (&world.resource::<Housed>().tools, form.kind) {
                (Some(Err(why)), Kind::Tools) => Some(why.clone()),
                _ => None,
            };
        Choosing {
            kind: form.kind,
            editing: form.id.is_some(),
            locked: form.locked,
            upload: form.upload,
            names: choices_now(world, form.kind)
                .into_iter()
                .map(|(name, _)| name)
                .collect(),
            chosen: form.chosen.clone(),
            notes: form.notes,
            problem,
        }
    })
    .when(either(
        either(moved::<Desk>(), hamlets_moved()),
        either(agents_moved(), moved::<Housed>()),
    ));
    keyed(now, |now| {
        let mut parts = Vec::new();
        if now.editing && !now.locked {
            parts.push(switch(
                "Upload a new version",
                now.upload,
                |world, on| {
                    edit(world, |form| form.upload = on);
                },
            ));
        }
        if now.locked {
            parts.push(
                note(
                    "Its newest version is out, so what you change \
                     goes up as a new version: choose what you sell \
                     again.",
                )
                .boxed(),
            );
        }
        if !now.upload {
            return column(parts).gap(12.0).boxed();
        }
        if now.names.is_empty() {
            parts.push(match (now.kind, &now.problem) {
                (_, Some(why)) => problem(format!(
                    "The tools could not be had: {why}"
                )),
                (Kind::Agent, _) => {
                    note("The realm has no agents to sell.").boxed()
                }
                (Kind::Hamlet, _) => {
                    note("The realm has no hamlets to sell.").boxed()
                }
                (Kind::Tools, _) => note(
                    "No tool added by hand can be sold: a folder \
                     with a manifest.json in the realm's tools, its \
                     name in lowercase letters, digits, - and _.",
                )
                .boxed(),
            });
            return column(parts).gap(12.0).boxed();
        }
        match now.kind {
            Kind::Tools => {
                let tools = now
                    .names
                    .iter()
                    .enumerate()
                    .map(|(at, name)| {
                        switch(
                            name.clone(),
                            now.chosen.contains(&at),
                            move |world, on| {
                                edit(world, |form| {
                                    form.chosen
                                        .retain(|kept| *kept != at);
                                    if on {
                                        form.chosen.push(at);
                                        form.chosen.sort_unstable();
                                    }
                                });
                            },
                        )
                    })
                    .collect::<Vec<_>>();
                parts.push(setting(
                    "The tools",
                    column(tools).gap(6.0).boxed(),
                    None,
                ));
            }
            kind => {
                parts.push(setting(
                    match kind {
                        Kind::Agent => "The agent",
                        _ => "The hamlet",
                    },
                    wide(
                        dropdown(
                            now.names.clone(),
                            Binding::new(
                                resource::<Desk, _>(|desk| {
                                    desk.form
                                        .chosen
                                        .first()
                                        .copied()
                                        .unwrap_or(0)
                                }),
                                |world: &mut World, at: usize| {
                                    edit(world, |form| {
                                        form.chosen = vec![at];
                                    });
                                },
                            ),
                            Glyph::Chevron.image(ICON),
                        )
                        .width(percent(100.0))
                        .max_width(percent(100.0)),
                    ),
                    None,
                ));
                if kind == Kind::Hamlet {
                    parts.push(line(
                        "Kind of hamlet",
                        Field::HamletKind,
                        "What kind of hamlet it is, in a few words, \
                         at most 60 letters.",
                    ));
                }
                parts.push(setting(
                    "Its notes",
                    switch(
                        "Include its notes",
                        now.notes,
                        |world, on| {
                            edit(world, |form| form.notes = on);
                        },
                    ),
                    Some(
                        "Notes are what an agent remembers. Read \
                         them before you sell: anything private in \
                         them goes to every buyer."
                            .into(),
                    ),
                ));
            }
        }
        parts.push(line(
            "Version",
            Field::Version,
            "Three numbers, such as 1.0.0, higher than the last; \
             empty for the next.",
        ));
        column(parts).gap(12.0).width(percent(100.0)).boxed()
    })
    .within(bare().width(percent(100.0)))
    .boxed()
}

/// What the desk shows of the cover.
#[derive(Clone, PartialEq, Debug)]
enum Covering {
    None,
    /// The listing changed keeps the cover it has.
    Kept,
    Fetching,
    /// A picture came, of this size.
    Got(String),
    Failed(String),
}

/// The cover chosen by the file or the address of a picture, shown as
/// it will be.
fn cover() -> AnyView {
    let from = text_field(Binding::new(
        resource::<Pick, _>(|pick| pick.from.clone()),
        |world: &mut World, from: String| pick(world, from),
    ))
    .rules(text_input)
    .boxed();
    let hint = format!(
        "The path of a picture on this computer, or its address on \
         the web: a PNG, JPEG or WebP of at most {} KB and \
         {MOST_SIDE} pixels a side; 640 by 360 pixels shows best.",
        MOST_BYTES / 1024
    );
    let now = derived(|world: &World| {
        match &world.resource::<Pick>().state {
            Picked::Nothing if now_of(world).is_some() => {
                Covering::Kept
            }
            Picked::Nothing => Covering::None,
            Picked::Fetching => Covering::Fetching,
            Picked::Got(picture) => Covering::Got(format!(
                "{} by {} pixels, {} KB.",
                picture.size.x,
                picture.size.y,
                picture.bytes.len().div_ceil(1024)
            )),
            Picked::Failed(why) => Covering::Failed(why.clone()),
        }
    })
    .when(either(
        either(moved::<Pick>(), moved::<Desk>()),
        moved::<Market>(),
    ));
    let state = keyed(now, |now| match now {
        Covering::None => nothing(),
        Covering::Kept => column((
            chosen(),
            note("Its cover now. Give another picture to change it."),
        ))
        .gap(6.0)
        .boxed(),
        Covering::Fetching => note("Fetching it...").boxed(),
        Covering::Got(size) => column((
            chosen(),
            row((
                column((note(size.clone()),)).fills_width(),
                command("Clear", |world| pick(world, String::new())),
            ))
            .gap(12.0)
            .align(AlignItems::Center),
        ))
        .gap(6.0)
        .boxed(),
        Covering::Failed(why) => {
            problem(format!("{why} Give another picture."))
        }
    })
    .within(bare());
    column((setting("Picture", from, Some(hint)), state.boxed()))
        .gap(12.0)
        .boxed()
}

/// The price, what the seller is paid of it, and what stops it being
/// paid.
fn price() -> AnyView {
    let now = derived(|world: &World| {
        let form = &world.resource::<Desk>().form;
        let market = world.resource::<Market>();
        let least = market
            .rules
            .as_ref()
            .map_or(LEAST_CENTS, |rules| rules.min_price_cents);
        (
            cents(&form.price, least),
            market.me.as_ref().map(|me| me.payouts.can_charge()),
        )
    })
    .when(either(moved::<Desk>(), moved::<Market>()));
    let state = keyed(now, |(cents, can)| payout_words(cents, *can))
        .within(bare());
    column((
        line(
            "Price in dollars",
            Field::Price,
            "Such as 4.99. Leave it empty, or 0, to give it for \
             free.",
        ),
        state.boxed(),
    ))
    .gap(12.0)
    .boxed()
}

/// What a price comes to for its seller, and what is left to do
/// before it is paid, `can` saying whether the bazaar can take
/// payments for them, if it knows.
fn payout_words(
    cents: &Result<u32, String>,
    can: Option<bool>,
) -> AnyView {
    let words = match cents {
        Err(why) => return problem(why.clone()),
        Ok(0) => return nothing(),
        Ok(cents) => format!(
            "You receive {} of each sale, {SELLERS_SHARE}%.",
            price_words(cents * SELLERS_SHARE / 100)
        ),
    };
    let mut parts = vec![note(words).boxed()];
    if can == Some(false) {
        parts.push(
            note(
                "To be paid, set up payouts under Seller below, or \
                 make it free.",
            )
            .boxed(),
        );
    }
    column(parts).gap(6.0).boxed()
}

/// How the listing changed stands on the shelves and with the
/// bazaar's checks, and the ways to take it off the shelves, put it
/// back, or have a person look at a version the checks rejected.
fn shelves() -> AnyView {
    let now = derived(|world: &World| {
        let id = world.resource::<Desk>().form.id.clone()?;
        let market = world.resource::<Market>();
        let lot = market.lot(&id)?.clone();
        let check =
            market.sold(&id).and_then(|sold| sold.check.clone());
        Some((lot, check))
    })
    .when(either(moved::<Desk>(), moved::<Market>()));
    keyed(now, |now| match now {
        Some((lot, check)) => standing(lot, check.as_ref()),
        None => nothing(),
    })
    .within(bare())
    .boxed()
}

/// Where `lot` the chief sells stands, as [`shelves`] shows it, with
/// the checks of its newest version.
fn standing(lot: &Lot, check: Option<&Check>) -> AnyView {
    let mut parts = vec![note(status_words(lot)).boxed()];
    // What went wrong with it, as the bazaar says.
    parts.extend(
        lot.status_reason
            .as_ref()
            .filter(|why| !why.is_empty())
            .map(|why| problem(format!("The bazaar says: {why}"))),
    );
    let id = lot.id.clone();
    match lot.status {
        Status::Listed => parts.push(
            row((action(
                Glyph::Cross,
                "Take it off the shelves",
                move |world| market::shelve(world, &id, false),
            ),))
            .boxed(),
        ),
        Status::Unlisted => parts.push(
            row((action(
                Glyph::Plus,
                "Put it back on the shelves",
                move |world| market::shelve(world, &id, true),
            ),))
            .boxed(),
        ),
        Status::Draft | Status::Removed => {}
    }
    if let Some(check) = check {
        parts.extend(checks(&lot.id, check));
    }
    column(parts).gap(6.0).boxed()
}

/// What the bazaar's checks of a version say: that they run, or why
/// they said no, and the way to have a person look at it.
fn checks(id: &str, check: &Check) -> Vec<AnyView> {
    let version = &check.version;
    if check.is_running() {
        return vec![
            note(format!(
                "Version {version} is being checked. Buyers get it \
                 once it passes, and the version before until then."
            ))
            .boxed(),
        ];
    }
    if !check.has_failed() {
        return Vec::new();
    }
    let mut parts = vec![problem(format!(
        "Version {version} did not pass the bazaar's checks:"
    ))];
    parts.extend(
        check.reasons.iter().map(|why| note(why.clone()).boxed()),
    );
    match check.human_review {
        None => {
            let id = id.to_string();
            parts.push(
                note(
                    "Fix it and upload a new version, or, if the \
                     checks are wrong, ask a person at the bazaar \
                     to look at it.",
                )
                .boxed(),
            );
            parts.push(
                row((action(
                    Glyph::Talk,
                    "Ask a human",
                    move |world| market::ask_human(world, &id),
                ),))
                .boxed(),
            );
        }
        Some(review) if !review.decided => parts.push(
            note(
                "Waiting for a person at the bazaar to look at it. \
                 We email you what they decide.",
            )
            .boxed(),
        ),
        Some(_) => parts.push(
            note(
                "A person at the bazaar looked at it and did not \
                 approve it. Fix it and upload a new version.",
            )
            .boxed(),
        ),
    }
    parts
}

/// Where `lot` the chief sells stands, in a few words.
fn status_words(lot: &Lot) -> String {
    let version = match lot.version() {
        "" => "no version yet".to_string(),
        version => format!("version {version}"),
    };
    format!(
        "{}, {version}, {} own it.",
        lot.status.words(),
        lot.owners
    )
}

/// The end of the form, as Settings has its footer: what sending does
/// over the buttons that send it, then how sending goes and what came
/// of it.
fn footer() -> AnyView {
    let now = derived(|world: &World| {
        let desk = world.resource::<Desk>();
        let step = world
            .resource::<Selling>()
            .0
            .as_ref()
            .map(|sale| sale.step.clone());
        (desk.form.problem.clone(), step, desk.form.id.is_some())
    })
    .when(either(moved::<Desk>(), moved::<Selling>()));
    keyed(now, |(problem_now, step, editing)| {
        let going = match step {
            Some(Step::Packing(_)) => Some("Packing it..."),
            Some(Step::Saving) => Some("Sending it to the bazaar..."),
            Some(Step::Uploading) => Some("Uploading it..."),
            Some(Step::Covering) => Some("Sending its cover..."),
            Some(Step::Publishing) => {
                Some("Putting it on the shelves...")
            }
            _ => None,
        };
        let mut pressed = Vec::new();
        let mut parts = Vec::new();
        match going {
            Some(going) => parts.push(note(going).boxed()),
            None => {
                parts.push(
                    note(
                        "A draft is kept at the bazaar, off the \
                         shelves, until you list it.",
                    )
                    .boxed(),
                );
                pressed.push(action(
                    Glyph::Coins,
                    "Put up for sale",
                    |world| send(world, true),
                ));
                pressed.push(action(
                    Glyph::Notes,
                    if *editing {
                        "Save the changes"
                    } else {
                        "Save as a draft"
                    },
                    |world| send(world, false),
                ));
            }
        }
        if let Some(Step::Done(..)) = step {
            pressed.push(action(Glyph::Book, "Yours", open_yours));
        }
        if !pressed.is_empty() {
            parts.push(buttons(pressed).boxed());
        }
        parts.extend(problem_now.clone().map(problem));
        match step {
            Some(Step::Done(title, status)) => {
                let words = match status {
                    Status::Listed => {
                        format!("{title} is on the shelves.")
                    }
                    _ => format!(
                        "{title} is saved. It is not on the shelves \
                         yet."
                    ),
                };
                parts.push(outcome(words, false));
            }
            Some(Step::Failed(why)) => {
                parts.push(problem(why.clone()));
            }
            _ => {}
        }
        column(parts).gap(8.0).boxed()
    })
    .within(bare())
    .boxed()
}

/// What the chief sells and has bought, as the Hub lists its
/// hamlets: a row each, which opens it.
fn yours(back: &'static str) -> AnyView {
    let now = derived(|world: &World| {
        let market = world.resource::<Market>();
        let bought = market
            .library
            .iter()
            .map(|owned| {
                (owned.clone(), kept_words(market, &owned.listing))
            })
            .collect::<Vec<_>>();
        (
            market
                .mine
                .iter()
                .map(|sold| sold.listing.clone())
                .collect::<Vec<_>>(),
            bought,
            market.user().map(|user| {
                user.username
                    .clone()
                    .filter(|name| !name.trim().is_empty())
                    .unwrap_or_else(|| user.email.clone())
            }),
        )
    })
    .when(moved::<Market>());
    let body = keyed(now, |(mine, bought, who)| {
        let about = match who {
            Some(who) => {
                format!("What {who} sells and has bought.")
            }
            None => "What you sell and have bought, once you sign \
                     in."
            .into(),
        };
        let mut parts = vec![page_head(
            "Yours",
            note(about).boxed(),
            String::new(),
            None,
        )];
        if who.is_some() {
            let selling = match mine.is_empty() {
                true => note(
                    "You sell nothing yet. Sell an agent, Sell a \
                     hamlet or Sell tools puts up what you made.",
                )
                .boxed(),
                false => column(
                    mine.iter().map(sold_row).collect::<Vec<_>>(),
                )
                .gap(2.0)
                .boxed(),
            };
            let owned = match bought.is_empty() {
                true => note("You have bought nothing yet.").boxed(),
                false => column(
                    bought
                        .iter()
                        .map(|(owned, kept)| bought_row(owned, kept))
                        .collect::<Vec<_>>(),
                )
                .gap(2.0)
                .boxed(),
            };
            parts.push(section("For sale by you", selling));
            parts.push(section("Bought by you", owned));
        }
        parts.push(trade::account("to see what you sell and own."));
        sections(parts)
    })
    .within(bare());
    desk_page(back, "Yours", body.boxed())
}

/// How the bought `lot` stands in the realm, in a few words, if it is
/// installed.
fn kept_words(market: &Market, lot: &Lot) -> Option<String> {
    let kept = market.bought.get(&lot.id)?;
    let latest = lot.version();
    Some(match semver(latest) > semver(&kept.version) {
        true => format!("Version {latest} is out"),
        false => format!("Installed, version {}", kept.version),
    })
}

/// One listing the chief bought, which opens its page, where it is
/// installed; `kept` says how it stands in the realm.
fn bought_row(owned: &Owned, kept: &Option<String>) -> AnyView {
    let lot = &owned.listing;
    let opened = lot.clone();
    Line {
        name: lot.title.clone(),
        price: String::new(),
        purpose: lot.summary.clone(),
        meta: format!(
            "{}, by {}, owned since {}",
            lot.kind.name(),
            lot.seller.shown(),
            owned.since.get(..10).unwrap_or(&owned.since)
        ),
        mark: kept.as_deref().map(accent),
    }
    .view(move |world| open_lot(world, &opened))
}

/// One listing the chief sells, which opens it to be changed.
fn sold_row(lot: &Lot) -> AnyView {
    let id = lot.id.clone();
    Line {
        name: lot.title.clone(),
        price: price_of(lot.price_cents),
        purpose: lot.summary.clone(),
        meta: status_words(lot),
        mark: None,
    }
    .view(move |world| open_edit(world, &id))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::bazaar::market::lot::Payouts;

    fn tool(name: &str) -> PackableTool {
        PackableTool {
            description: format!("{name} does it."),
            name: name.into(),
        }
    }

    fn me(can: bool) -> Me {
        Me {
            has_terms: true,
            payouts: Payouts {
                connected: can,
                charges_enabled: can,
                payouts_enabled: can,
            },
            ..Me::default()
        }
    }

    #[test]
    fn a_form_offers_what_is_chosen_and_refuses_a_price_unpaid() {
        let all = choices(
            &[],
            &[],
            &[tool("a"), tool("b"), tool("c")],
            Kind::Tools,
        );
        assert_eq!(all[0].0, "a");
        let form = Form {
            kind: Kind::Tools,
            title: "Cal".into(),
            summary: "Dates.".into(),
            price: "4.99".into(),
            chosen: vec![0, 2],
            ..Form::default()
        };
        let unpaid = me(false);
        assert!(
            offer(&form, &all, Some(&unpaid), LEAST_CENTS, true)
                .is_err()
        );
        let offered =
            offer(&form, &all, Some(&unpaid), LEAST_CENTS, false)
                .unwrap();
        assert_eq!(
            offered.wares,
            Some(Packing::Tools {
                tools: vec!["a".into(), "c".into()]
            })
        );
        assert_eq!(offered.draft.price_cents, 499);
        let none = Form {
            chosen: Vec::new(),
            ..form
        };
        let paid = me(true);
        assert!(
            offer(&none, &all, Some(&paid), LEAST_CENTS, true)
                .is_err()
        );
    }

    #[test]
    fn an_agent_or_a_hamlet_is_packed_with_its_notes_as_chosen() {
        let agents = [Living {
            id: AgentId(2),
            name: "ada".into(),
            hamlet: "The Mill".into(),
        }];
        let hamlets = [("mill".to_string(), "The Mill".to_string())];
        let sold = choices(&agents, &hamlets, &[], Kind::Agent);
        assert_eq!(sold[0].0, "ada of The Mill");
        let form = Form {
            title: "Ada".into(),
            summary: "Mills.".into(),
            notes: true,
            ..Form::default()
        };
        let offered =
            offer(&form, &sold, None, LEAST_CENTS, true).unwrap();
        assert_eq!(
            offered.wares,
            Some(Packing::Agent {
                agent: AgentId(2),
                notes: true
            })
        );
        let sold = choices(&agents, &hamlets, &[], Kind::Hamlet);
        let form = Form {
            kind: Kind::Hamlet,
            hamlet_kind: "Flour mill".into(),
            ..form
        };
        let offered =
            offer(&form, &sold, None, LEAST_CENTS, true).unwrap();
        assert_eq!(
            offered.wares,
            Some(Packing::Hamlet {
                hamlet: "mill".into(),
                kind: "Flour mill".into(),
                notes: true
            })
        );
    }

    #[test]
    fn putting_up_for_sale_opens_the_seller_terms_first() {
        let mut world = World::new();
        let mut market = Market::new(market::client::server());
        market.token = Some("hms_1".into());
        market.me = Some(Me {
            has_terms: false,
            ..Me::default()
        });
        world.insert_resource(market);
        world.init_resource::<Desk>();
        world.init_resource::<market::Entry>();
        send(&mut world, true);
        assert_eq!(
            world.resource::<market::Entry>().sheet,
            Some(market::Sheet::Terms)
        );
    }

    #[test]
    fn a_price_is_free_or_within_the_bazaar_s_bounds() {
        assert_eq!(cents("", LEAST_CENTS), Ok(0));
        assert_eq!(cents("$4.99", LEAST_CENTS), Ok(499));
        assert!(cents("0.10", LEAST_CENTS).is_err());
        assert!(cents("five", LEAST_CENTS).is_err());
        assert_eq!(tags("Maps, maps, Ink").unwrap(), ["maps", "ink"]);
        let many =
            (0..9).map(|n| format!("t{n}")).collect::<Vec<_>>();
        assert!(tags(&many.join(",")).is_err());
    }
}
