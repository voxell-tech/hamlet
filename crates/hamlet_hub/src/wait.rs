//! What waits for the chief, with the answers each takes.

use std::collections::HashSet;

use bevy::app::{App, PreUpdate};
use bevy::ecs::component::Component;
use bevy::ecs::entity::Entity;
use bevy::ecs::lifecycle::RemovedComponents;
use bevy::ecs::observer::On;
use bevy::ecs::query::Changed;
use bevy::ecs::resource::Resource;
use bevy::ecs::schedule::IntoScheduleConfigs;
use bevy::ecs::system::{Commands, Local, Query, Res, ResMut};
use bevy::ecs::world::World;
use bevy::time::Time;
use bevy::ui::{AlignItems, Display, percent, px};
use hamlet_core::client::chats::{Chat, Entry, Transcript};
use hamlet_core::client::devices::ThisDevice;
use hamlet_core::client::messages::Answer;
use hamlet_core::client::realm::{self, Kind, Parent, Purpose};
use hamlet_core::client::waits::{
    Choice, ChoiceExt, RaisedBy, Waiting,
};
use hamlet_core::fynix::views::{
    BehaviorExt, FrameProps, TooltipExt, column, frame, label, row,
};
use hamlet_core::fynix::{
    ViewExt, component, derived, each, keyed, resource,
};
use hamlet_core::panels::PanelSystems;
use hamlet_core::protocol::client::{
    AgentKind, Change, Lasting, Questions, RequestId, WaitDanger,
    WaitDetail,
};
use hamlet_core::roll::{either, moved};
use hamlet_core::ui::kinds::card;
use hamlet_core::ui::styles::{
    Looks, bare, buttons, command_block, description, marked,
    marked_wrapping, note, scroll_area, status_icon, status_mark,
};
use hamlet_core::ui::theme::StatusKind;
use hamlet_core::ui::widgets::effects::Variant;
use hamlet_core::ui::widgets::icons::Glyph;
use hamlet_core::ui::widgets::platform::MonoText;
use hamlet_core::ui::{AnyView, Cx, View, built, with_cx};
use hamlet_society::pick::{TagAnswered, TagOpened};
use hamlet_society::standing::Standing;

use crate::age::Age;
use crate::convo::{Convo, talk_at};
use crate::hub::{Sheet, Showing};
use crate::{asking, chat};

/// Seconds between two refreshes of the time each has waited.
const TICK: f32 = 10.0;

/// The most of the chat's height, in percent, a wait takes before it
/// scrolls.
const TALLEST: f32 = 45.0;

pub fn plugin(app: &mut App) {
    app.init_resource::<Queue>()
        .init_resource::<Unfolded>()
        .init_resource::<Detailed>()
        .add_observer(tag_answered)
        .add_observer(tag_opened)
        .add_systems(
            PreUpdate,
            (keep_queue, follow).in_set(PanelSystems::Bind),
        );
}

/// Everything that waits for the chief, oldest first.
#[derive(Resource, Default, PartialEq)]
pub struct Queue(Vec<Need>);

impl Queue {
    pub fn len(&self) -> usize {
        self.0.len()
    }

    pub fn is_empty(&self) -> bool {
        self.0.is_empty()
    }
}

/// The requests opened in full on the realm's page.
#[derive(Resource, Default)]
struct Unfolded(HashSet<Entity>);

/// The waits whose details are shown.
#[derive(Resource, Default)]
struct Detailed(HashSet<Entity>);

/// What the agent of a Hub's chat waits on from the chief, oldest
/// first.
#[derive(Component, Default, PartialEq)]
pub struct ChatWaits {
    waits: Vec<Entity>,
    /// The one turned to, else the oldest is shown.
    shown: Option<Entity>,
}

impl ChatWaits {
    pub fn holds(&self, wait: Entity) -> bool {
        self.waits.contains(&wait)
    }

    /// The wait shown, its place among them and how many there are.
    fn on_show(&self) -> Option<(Entity, usize, usize)> {
        let at = self
            .shown
            .and_then(|shown| {
                self.waits.iter().position(|&wait| wait == shown)
            })
            .unwrap_or(0);
        Some((*self.waits.get(at)?, at, self.waits.len()))
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct Need {
    pub entity: Entity,
    pub detail: WaitDetail,
    /// What who raised it is shown by.
    pub shown: String,
    about: String,
    pub line: String,
    /// How long it has waited, short: `now`, `5m`.
    pub waited: String,
    asked: u64,
    pub answers: Vec<Choice>,
    change: Option<Change>,
    chat: Option<hamlet_core::protocol::client::ChatRef>,
}

impl Need {
    pub fn of(entity: Entity, waiting: &Waiting) -> Self {
        let waited =
            Age::of(crate::clock::now_ms(), waiting.since).short();
        Self {
            entity,
            detail: waiting.detail.clone(),
            shown: waiting.shown.clone(),
            about: waiting.about.clone(),
            line: waiting.line(80),
            waited,
            asked: waiting.asked,
            answers: waiting.answers.clone(),
            change: waiting.change.clone(),
            chat: waiting.chat.clone(),
        }
    }
}

/// Synchronizes the [`Queue`] with the waits.
fn keep_queue(
    time: Res<Time>,
    waiting: Query<(Entity, &Waiting)>,
    moved: Query<(), Changed<Waiting>>,
    mut answered: RemovedComponents<Waiting>,
    mut queue: ResMut<Queue>,
    mut unfolded: ResMut<Unfolded>,
    mut detailed: ResMut<Detailed>,
    mut due: Local<f32>,
) {
    let now = time.elapsed_secs();
    let ticked = !queue.0.is_empty() && now >= *due;
    let lost = answered.read().count() > 0;
    if !lost && moved.is_empty() && !ticked {
        return;
    }
    *due = now + TICK;
    let mut rows = waiting.iter().collect::<Vec<_>>();
    rows.sort_by_key(|(_, w)| (w.since, w.id.as_str()));
    let needs = rows
        .into_iter()
        .map(|(entity, waiting)| Need::of(entity, waiting))
        .collect::<Vec<_>>();
    if queue.0 != needs {
        unfolded.0.retain(|wait| waiting.contains(*wait));
        detailed.0.retain(|wait| waiting.contains(*wait));
        queue.0 = needs;
    }
}

/// Synchronizes each Hub's [`ChatWaits`] with its chat.
pub fn follow(
    chats: Query<&Chat>,
    waiting: Query<(Entity, &Waiting, Option<&RaisedBy>)>,
    mut hubs: Query<(&Convo, &mut ChatWaits)>,
) {
    for (convo, mut chat_waits) in &mut hubs {
        let chat = chats.get(convo.chat).ok().map(|chat| &chat.0);
        let mut found = waiting
            .iter()
            .filter(|(_, waits, by)| {
                (waits.chat.is_some() && waits.chat.as_ref() == chat)
                    || by.is_some_and(|by| by.0 == convo.agent)
            })
            .map(|(wait, waits, _)| {
                (waits.since, waits.id.as_str(), wait)
            })
            .collect::<Vec<_>>();
        found.sort();
        let waits = found
            .into_iter()
            .map(|(.., wait)| wait)
            .collect::<Vec<_>>();
        let shown =
            chat_waits.shown.filter(|shown| waits.contains(shown));
        if chat_waits.waits != waits || chat_waits.shown != shown {
            *chat_waits = ChatWaits { waits, shown };
        }
    }
}

/// Shows the wait at `at` over `hub`'s message bar.
fn turn(world: &mut World, hub: Entity, at: usize) {
    let Some(mut chat_waits) = world.get_mut::<ChatWaits>(hub) else {
        return;
    };
    if let Some(&wait) = chat_waits.waits.get(at) {
        chat_waits.shown = Some(wait);
    }
}

/// Sends the chief's answer to `need`, or opens its chat for a reply:
/// in `hub` when the card is in one, else in the following Hub.
fn answer(
    world: &mut World,
    hub: Option<Entity>,
    need: &Need,
    choice: Choice,
) {
    if choice == Choice::Reply {
        if let Some(chat) = &need.chat {
            match hub {
                Some(hub) => {
                    if let Some(agent) =
                        realm::agent(world, chat.with)
                    {
                        crate::hub::talk_in(world, hub, agent);
                    }
                }
                None => talk_at(world, chat.with),
            }
        }
        return;
    }
    world.trigger(Answer {
        wait: need.entity,
        request: RequestId::new(),
        choice,
        text: None,
    });
    world.flush();
}

/// Answers a check or a cross on a tag in the world.
pub(crate) fn tag_answered(
    answered: On<TagAnswered>,
    waiting: Query<&Waiting>,
    mut commands: Commands,
) {
    let TagAnswered { item, agree } = *answered.event();
    let choice = waiting
        .get(item)
        .ok()
        .and_then(|need| Choice::quick(&need.answers, agree));
    if let Some(choice) = choice {
        commands.trigger(Answer {
            wait: item,
            request: RequestId::new(),
            choice,
            text: None,
        });
    }
}

/// A click on a tag's paper shows where it is answered in full.
pub(crate) fn tag_opened(
    opened: On<TagOpened>,
    mut commands: Commands,
) {
    let wait = opened.item;
    commands.queue(move |world: &mut World| open(world, wait));
}

/// Turns the Hub to where `wait` is answered.
pub fn open(world: &mut World, wait: Entity) {
    let Some(waiting) = world.get::<Waiting>(wait) else {
        return;
    };
    let profile = match &waiting.detail {
        WaitDetail::Newcomer { profile } => {
            realm::profile(world, *profile)
        }
        _ => None,
    };
    let asker = realm::named(world, &waiting.by);
    let Some(hub) = crate::hub::bring_following(world) else {
        return;
    };
    match (profile, asker) {
        (Some(profile), _) => {
            crate::hub::show(world, hub, Showing::Profile(profile));
        }
        (None, Some(agent)) => {
            crate::convo::talk_to(world, agent);
            world.entity_mut(hub).insert(Sheet::Chat);
            if let Some(mut chat_waits) =
                world.get_mut::<ChatWaits>(hub)
            {
                chat_waits.shown = Some(wait);
            }
        }
        (None, None) => crate::hub::show(world, hub, Showing::Realm),
    }
}

/// The buttons of the answers `need` takes, on a card in `hub` or
/// outside any.
pub fn answers(hub: Option<Entity>, need: &Need) -> AnyView {
    let need = need.clone();
    built(move |cx| {
        let full = ThisDevice::can_full(cx.world);
        let mut need = need.clone();
        // A device that may only chat can reply in the chat.
        if !full {
            need.answers.retain(|choice| *choice == Choice::Reply);
        }
        let buttons = answer_buttons(hub, &need);
        if full || need.answers.is_empty() && need.chat.is_none() {
            return cx.build(buttons);
        }
        cx.build(column((
            note("Answering needs a device with Full access."),
            buttons,
        )))
    })
    .boxed()
}

fn answer_buttons(hub: Option<Entity>, need: &Need) -> AnyView {
    let (refusing, agreeing): (Vec<usize>, Vec<usize>) =
        (0..need.answers.len()).partition(|&at| {
            matches!(
                need.answers[at],
                Choice::Deny | Choice::Withdraw | Choice::Dismiss
            )
        });
    let mut parts: Vec<AnyView> = refusing
        .into_iter()
        .map(|at| button(hub, need, at))
        .collect();
    let agreeing: Vec<AnyView> = agreeing
        .into_iter()
        .map(|at| button(hub, need, at))
        .collect();
    parts.push(buttons(agreeing).boxed());
    buttons(parts).boxed()
}

/// The button for the answer at `at` of `need`, or nothing.
fn button(hub: Option<Entity>, need: &Need, at: usize) -> AnyView {
    let Some(choice) = need.answers.get(at).cloned() else {
        return frame().boxed();
    };
    let always = lasting_words(need);
    use Glyph::{Check, CheckAll, Cross, Restore, Talk};
    let done = Variant::Tinted(StatusKind::Success);
    let (which, text, variant) = match choice {
        Choice::Allow => (Check, "Allow Once", done),
        Choice::Always => (CheckAll, always, Variant::Default),
        Choice::Deny => (Cross, "Deny", Variant::Danger),
        Choice::Go => (Check, "Go Ahead", done),
        Choice::Withdraw => (Restore, "Withdraw", Variant::Danger),
        Choice::Reply => (Talk, "Reply in Chat", Variant::Primary),
        // A newcomer dismissed waits on at the harbor.
        Choice::Dismiss => match need.detail {
            WaitDetail::Newcomer { .. } => {
                (Restore, "Later", Variant::Default)
            }
            _ => (Cross, "Dismiss", Variant::Default),
        },
        Choice::Welcome => (Check, "Welcome", done),
    };
    let scope = matches!(choice, Choice::Always)
        .then(|| scope(need))
        .flatten();
    let need = need.clone();
    let button = marked_wrapping(which, text)
        .variant(variant)
        .on_activate(move |world| {
            answer(world, hub, &need, choice.clone());
        });
    match scope {
        Some(words) => {
            button.tooltip(move || note(words.clone())).boxed()
        }
        None => button.boxed(),
    }
}

/// The button of the lasting answer of `need`.
fn lasting_words(need: &Need) -> &'static str {
    match need.detail {
        WaitDetail::Approval {
            always: Some(Lasting::Conversation),
            ..
        } => "Allow for This Conversation",
        _ => "Allow Always",
    }
}

/// What the lasting answer of `need` permits, and for how long.
fn scope(need: &Need) -> Option<String> {
    let WaitDetail::Approval {
        always: Some(lasting),
        danger,
        ..
    } = &need.detail
    else {
        return None;
    };
    let who = &need.shown;
    let lets = match (lasting, danger) {
        (Lasting::Conversation, WaitDanger::Edit) => {
            format!("{who}'s edits go ahead until it ends")
        }
        (Lasting::Conversation, WaitDanger::Act) => {
            format!(
                "{who}'s calls of this tool go ahead until it ends"
            )
        }
        (Lasting::Conversation, _) => {
            format!("{who}'s commands go ahead until it ends")
        }
        (Lasting::Grant, WaitDanger::Network) => {
            format!("{who} keeps network access until you revoke it")
        }
        (Lasting::Grant, _) => {
            format!("{who} may leave the sandbox until you revoke it")
        }
    };
    Some(format!("{lets}."))
}

/// The edit that waits as `need`, and its change.
fn held(
    world: &World,
    need: &Need,
) -> Option<(Entity, String, Change)> {
    if !matches!(
        need.detail,
        WaitDetail::Approval {
            danger: WaitDanger::Edit,
            ..
        }
    ) {
        return None;
    }
    let waiting = world.get::<Waiting>(need.entity)?;
    let chat = need.chat.as_ref().and_then(|reference| {
        hamlet_core::client::chats::find(world, reference)
    });
    let open = chat
        .and_then(|chat| world.get::<Transcript>(chat))
        .and_then(|transcript| {
            transcript.items().iter().rev().find(|item| {
                matches!(item.entry, Entry::Tool { exit: None, .. })
            })
        });
    let change =
        need.change.as_ref().or_else(|| match &open?.entry {
            Entry::Tool { change, .. } => change.as_ref(),
            _ => None,
        })?;
    Some((
        chat.unwrap_or(Entity::PLACEHOLDER),
        open.map_or_else(
            || waiting.id.clone(),
            |item| item.id.clone(),
        ),
        change.clone(),
    ))
}

/// What the MCP server a wait asks for runs and reaches.
fn server_reach(detail: &WaitDetail) -> String {
    let WaitDetail::McpServer { entry, .. } = detail else {
        return String::new();
    };
    let mut lines = vec![entry.command.join(" ")];
    if entry.net {
        lines.push("Reaches the network.".into());
    }
    for (paths, what) in
        [(&entry.fs_ro, "Reads"), (&entry.fs_rw, "Writes")]
    {
        if !paths.is_empty() {
            lines.push(format!("{what} {}", paths.join(", ")));
        }
    }
    lines.join("\n")
}

/// The line over the card of `need`, `tail` at its end.
fn head(
    need: &Need,
    profile: &str,
    tail: AnyView,
) -> impl View + use<> {
    let what = match &need.detail {
        WaitDetail::Approval {
            says,
            danger: WaitDanger::Edit,
            ..
        } => {
            let path = need.about.lines().next().unwrap_or_default();
            let file = path.rsplit(['/', '\\']).next();
            format!(
                "{} {says} {}",
                need.shown,
                file.unwrap_or_default()
            )
        }
        WaitDetail::Approval { says, .. } => {
            format!("{} {says}", need.shown)
        }
        WaitDetail::Question { questions } => {
            match questions.questions.len() {
                1 => format!("Request from {}", need.shown),
                n => format!("{n} requests from {}", need.shown),
            }
        }
        WaitDetail::Objection {} => {
            format!("{} objects to your instruction", need.shown)
        }
        WaitDetail::Fault { .. } => {
            format!("{} ran into an error", need.shown)
        }
        WaitDetail::Newcomer { .. } => {
            format!("{profile} wants to move into the Hall")
        }
        WaitDetail::McpServer { name, .. } => {
            format!("{} asks for the MCP server {name}", need.shown)
        }
    };
    let when = match need.asked {
        1 => need.waited.clone(),
        n => format!("{} · asked {n} times", need.waited),
    };
    let kind = match need.detail {
        WaitDetail::Fault { .. } => StatusKind::Danger,
        _ => Standing::Waits.kind(),
    };
    let risk = match &need.detail {
        WaitDetail::Approval { risk, .. } => risk.clone(),
        _ => None,
    };
    with_cx(move |cx| {
        let mut parts = vec![
            status_mark(Standing::Waits.glyph(), kind, 22.0).boxed(),
        ];
        if let Some(risk) = risk {
            parts.push(
                status_icon(
                    Glyph::ShieldAlert,
                    risk,
                    StatusKind::Attention,
                )
                .boxed(),
            );
        }
        parts.extend([
            label(what)
                .size(cx.theme().text.small)
                .bold(true)
                .boxed(),
            frame().grow(1.0).boxed(),
            note(when).boxed(),
            tail,
        ]);
        row(parts)
            .gap(cx.theme().space.gap)
            .align(AlignItems::Center)
    })
}

/// The second line of the card of an approval: the agent's reason.
fn why(need: &Need) -> Option<String> {
    let WaitDetail::Approval { reason, danger, .. } = &need.detail
    else {
        return None;
    };
    if let Some(reason) = reason {
        return Some(reason.clone());
    }
    match danger {
        WaitDanger::Network
        | WaitDanger::Command
        | WaitDanger::Act => Some("No reason given.".into()),
        _ => None,
    }
}

/// The button that shows and hides the details of `need`, over them
/// while they show.
fn more(hub: Entity, need: &Need) -> AnyView {
    let need = need.clone();
    let wait = need.entity;
    let open = resource::<Detailed, _>(move |detailed| {
        detailed.0.contains(&wait)
    });
    keyed(open, move |&open| {
        let need = need.clone();
        AnyView::new(move |cx: &mut Cx| {
            let gap = cx.theme().space.gap;
            let mut parts = vec![more_toggle(wait, open)];
            if open {
                parts.extend(details(cx.world, hub, &need));
            }
            cx.build(column(parts).gap(gap))
        })
    })
    .within(bare())
    .boxed()
}

fn more_toggle(wait: Entity, open: bool) -> AnyView {
    hamlet_core::ui::styles::more_toggle(
        if open { "Less" } else { "More" },
        open,
        move |world| {
            let detailed = &mut world.resource_mut::<Detailed>().0;
            if !detailed.remove(&wait) {
                detailed.insert(wait);
            }
        },
    )
    .boxed()
}

/// Who `need` is for, what allowing it lets happen, and exactly what
/// was asked.
fn details(world: &World, hub: Entity, need: &Need) -> Vec<AnyView> {
    let effect = match &need.detail {
        WaitDetail::Approval { effect, .. } => effect.clone(),
        _ => None,
    };
    let mut parts = [errand(world, need), effect]
        .into_iter()
        .flatten()
        .map(|words| description(words).boxed())
        .collect::<Vec<_>>();
    parts.push(match held(world, need) {
        Some((chat, id, change)) => chat::change_view(
            hub,
            chat,
            id,
            change,
            chat::Underway::Waiting,
        ),
        None => command_block(match &need.detail {
            WaitDetail::McpServer { .. } => {
                server_reach(&need.detail)
            }
            _ => need.about.clone(),
        })
        .boxed(),
    });
    parts
}

/// The most characters shown of a worker's task.
const TASK: usize = 160;

/// Who started the worker that raised `need`, and for what.
fn errand(world: &World, need: &Need) -> Option<String> {
    let worker = world.get::<RaisedBy>(need.entity)?.0;
    if world.get::<Kind>(worker)?.0 != AgentKind::Worker {
        return None;
    }
    let starter = world
        .get::<Parent>(worker)
        .and_then(|parent| realm::agent(world, parent.0))
        .map_or_else(
            || "you".to_owned(),
            |starter| realm::shown_of(world, starter),
        );
    let task = &world.get::<Purpose>(worker)?.0;
    let task = task.lines().find(|line| !line.trim().is_empty())?;
    let cut = match task.char_indices().nth(TASK) {
        Some((at, _)) => format!("{}...", &task[..at]),
        None => task.to_owned(),
    };
    Some(format!("Working for {starter}: {cut}"))
}

/// The card of a request folded to its first question.
fn brief(need: &Need, asked: &Questions) -> AnyView {
    let wait = need.entity;
    let first = asked
        .questions
        .first()
        .map(|one| one.question.clone())
        .unwrap_or_default();
    let more = match asked.questions.len() {
        0 | 1 => frame().boxed(),
        n => note(format!("+{} more", n - 1)).boxed(),
    };
    let head = head(need, "", frame().boxed());
    with_cx(move |cx| {
        let open = marked(Glyph::Talk, "Respond")
            .variant(Variant::Primary)
            .on_activate(move |world| {
                world.resource_mut::<Unfolded>().0.insert(wait);
            });
        card((
            head,
            row((
                row((label(first).size(cx.theme().text.heading),))
                    .min_width(px(0.0)),
                more,
            ))
            .gap(cx.theme().space.gap)
            .align(AlignItems::Baseline),
            row((open,)),
        ))
    })
    .boxed()
}

/// The card of `need` in full, `tail` at the end of its head, in
/// `hub`, else the placeholder outside any.
fn strip(hub: Entity, need: &Need, tail: AnyView) -> AnyView {
    let need = need.clone();
    AnyView::new(move |cx: &mut Cx| {
        let questions = match &need.detail {
            WaitDetail::Question { questions } => Some(questions),
            _ => None,
        };
        let about = match &need.detail {
            WaitDetail::Question { questions } => {
                asking::card(need.entity, questions.clone()).boxed()
            }
            // A newcomer's line says it all.
            WaitDetail::Newcomer { .. } => frame().boxed(),
            WaitDetail::Approval { .. }
            | WaitDetail::McpServer { .. } => more(hub, &need),
            WaitDetail::Fault { .. } | WaitDetail::Objection {} => {
                note(need.about.clone()).tagged(MonoText).boxed()
            }
        };
        // A form has its own answers.
        let answers = match questions {
            Some(_) => frame().boxed(),
            None => answers(
                (hub != Entity::PLACEHOLDER).then_some(hub),
                &need,
            ),
        };
        let profile = match &need.detail {
            WaitDetail::Newcomer { profile } => {
                realm::profile(cx.world, *profile)
                    .and_then(|profile| {
                        cx.world.get::<realm::Profile>(profile)
                    })
                    .map_or_else(
                        || "A new profile".to_string(),
                        |profile| profile.0.name.clone(),
                    )
            }
            _ => String::new(),
        };
        let head = head(&need, &profile, tail);
        // A form says its questions itself.
        let line = match &need.detail {
            WaitDetail::Question { .. } => None,
            WaitDetail::Approval { .. } => why(&need),
            WaitDetail::Newcomer { .. } => Some(format!(
                "Made by {}, it waits at the harbor until you let \
                 it in.",
                need.shown
            )),
            WaitDetail::McpServer { entry, .. } => {
                Some(if entry.env.is_empty() {
                    "Allowed, it runs in the sandbox and its tools \
                     are offered to every agent."
                        .to_string()
                } else {
                    format!(
                        "Allowed, it is added without the values of \
                         {}; give them in Settings, MCP Servers.",
                        entry
                            .env
                            .keys()
                            .cloned()
                            .collect::<Vec<_>>()
                            .join(", ")
                    )
                })
            }
            _ => Some(need.line.clone()),
        };
        let reasoned = matches!(
            need.detail,
            WaitDetail::Approval {
                reason: Some(_),
                ..
            }
        );
        let line = match line {
            Some(line) if reasoned => row((label(line),))
                .tooltip(|| note("The agent's own words."))
                .boxed(),
            Some(line) => label(line).boxed(),
            None => frame().boxed(),
        };
        cx.build(card((head, line, about, answers)))
    })
}

/// Everything that waits for the chief, oldest first.
pub fn waiting() -> impl View {
    // The time each has waited is part of the row.
    let rows = derived(|world: &World| {
        let unfolded = world.get_resource::<Unfolded>();
        world
            .resource::<Queue>()
            .0
            .iter()
            .map(|need| {
                let open = unfolded.is_some_and(|open| {
                    open.0.contains(&need.entity)
                });
                (need.clone(), open)
            })
            .collect::<Vec<_>>()
    })
    .when(either(moved::<Queue>(), moved::<Unfolded>()));
    with_cx(move |cx| {
        let space = &cx.theme().space;
        each(
            rows,
            |(need, open): &(Need, bool)| format!("{need:?}{open}"),
            |(need, open)| match (&need.detail, open) {
                (WaitDetail::Question { questions }, false) => {
                    brief(need, questions)
                }
                _ => {
                    strip(Entity::PLACEHOLDER, need, frame().boxed())
                }
            },
        )
        .within(column(()).gap(space.gap))
    })
}

/// What the agent of the open chat waits on from the chief, in full.
pub fn in_chat(hub: Entity) -> impl View {
    let shown =
        component::<ChatWaits, _>(hub, |chat_waits| match chat_waits
            .is_none_or(|waits| waits.waits.is_empty())
        {
            true => Display::None,
            false => Display::Flex,
        });
    let on_show = component::<ChatWaits, _>(hub, |chat_waits| {
        chat_waits.and_then(ChatWaits::on_show)
    });
    keyed(on_show, move |&on_show| {
        let Some((wait, at, count)) = on_show else {
            return frame().boxed();
        };
        AnyView::new(move |cx: &mut Cx| {
            let Some(waiting) = cx.world.get::<Waiting>(wait) else {
                return cx.build(frame());
            };
            let tail = match count {
                1 => frame().boxed(),
                _ => asking::pager(at, count, move |world, at| {
                    turn(world, hub, at);
                })
                .boxed(),
            };
            let card = strip(hub, &Need::of(wait, waiting), tail);
            cx.build(scroll_area((card,)))
        })
    })
    .within(
        bare()
            .shrink(1.0)
            .min_height(px(0.0))
            .max_height(percent(TALLEST))
            .display(shown),
    )
}

#[cfg(test)]
mod tests {
    use bevy::ecs::resource::Resource;
    use bevy::ui::UiTransform;
    use bevy::ui::widget::ImageNode;
    use hamlet_core::testing::press_and_update;
    use hamlet_core::ui::styles::more_toggle;
    use hamlet_core::ui::theme::HamletTheme;
    use hamlet_core::ui::widgets::icons::fold_mark;

    use super::*;
    use crate::testing::panel_app;

    #[derive(Resource, Default)]
    struct Open(bool);

    #[derive(Resource, Default)]
    struct Pressed(bool);

    /// The turn, in degrees, of every icon turned in place: a half
    /// turn is written as the image flipped both ways.
    fn turns(app: &mut App) -> Vec<f32> {
        let world = app.world_mut();
        world
            .query::<(&UiTransform, &ImageNode)>()
            .iter(world)
            .map(|(t, image)| {
                let flip = if image.flip_x { 180.0 } else { 0.0 };
                (t.rotation.as_degrees() + flip)
                    .rem_euclid(360.0)
                    .round()
            })
            .collect()
    }

    #[test]
    fn a_fold_mark_turns_in_place_and_more_toggle_runs_its_act() {
        let mut app = panel_app();
        app.init_resource::<Open>().init_resource::<Pressed>();
        hamlet_core::fynix::mount::<HamletTheme>(
            app.world_mut(),
            row((
                fold_mark(10.0, resource::<Open, _>(|open| open.0)),
                more_toggle("More", false, |world| {
                    world.resource_mut::<Pressed>().0 = true;
                }),
            )),
        );
        app.update();
        app.update();
        assert!(turns(&mut app).contains(&90.0), "shut");
        app.world_mut().resource_mut::<Open>().0 = true;
        for _ in 0..4 {
            app.update();
        }
        assert!(turns(&mut app).contains(&180.0), "open");
        press_and_update(&mut app, "More");
        assert!(app.world().resource::<Pressed>().0, "the act ran");
    }
}
