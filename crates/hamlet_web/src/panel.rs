//! A Web panel's view: the bar of its address over the page.

use bevy::app::App;
use bevy::ecs::component::Component;
use bevy::ecs::entity::Entity;
use bevy::ecs::hierarchy::Children;
use bevy::ecs::world::World;
use bevy::text::EditableText;
use bevy::time::{Real, Time};
use bevy::ui::{
    AlignItems, Overflow, PositionType, UiRect, Val, percent, px,
};
use bevy_cef::prelude::{
    CefStatus, RequestGoBack, RequestGoForward, RequestReload,
    RequestShowDevTool,
};
use hamlet_core::fynix::dock::DockWindowKind;
use hamlet_core::fynix::shortcut::{
    Layer, Scope, ScopeId, ScopeSpec, ShortcutAppExt,
};
use hamlet_core::fynix::tokens::Tone;
use hamlet_core::fynix::views::{
    BehaviorExt, FrameProps, TooltipExt, button, column, row,
    text_field,
};
use hamlet_core::fynix::{
    Binding, ScopedExt, ViewExt, derived, every_frame, keyed,
};
use hamlet_core::panels::{PanelAppExt, flush_panel};
use hamlet_core::protocol::client::web_page_or_search;
use hamlet_core::ui::styles::{
    Fills, ICON, action, description, link_row, note, progress_bar,
    text_input,
};
use hamlet_core::ui::theme::{HamletTheme, StatusKind};
use hamlet_core::ui::widgets::icons::{Glyph, glyph};
use hamlet_core::ui::{AnyView, View, with_cx};

use super::fetch::{self, State};
use super::{Addresses, FILES, PANEL, crop, page};

/// The name of a Web panel's tab in the dock's menu of panels.
const TITLE: &str = "Web";

/// The name of a Web panel's tab with no page yet.
const NEW_TAB: &str = "New tab";

/// The letters of a page's title a tab shows.
const TITLE_LETTERS: usize = 24;

/// The seconds a stretch takes to cross a bar of no known length.
const SWEEP_SECS: f32 = 1.5;

/// The share of that bar a stretch fills, in percent.
const STRETCH: f32 = 30.0;

/// The scope of a Web panel's commands.
pub(super) const SCOPE: ScopeId = ScopeId("web");

pub(super) fn plugin(app: &mut App) {
    app.add_numbered_panel(PANEL, window).add_scope(ScopeSpec {
        id: SCOPE,
        label: "Web panel",
        layer: Layer::Panel,
        active: None,
    });
}

/// The dock window of the Web panel `id`.
fn window(id: &str) -> DockWindowKind<HamletTheme> {
    let panel = PanelId(id.to_owned());
    DockWindowKind::new(TITLE, move || flush_panel(contents(&panel)))
        .icon(Glyph::Globe.image(ICON))
}

/// The id of a Web panel in the dock.
#[derive(Component, Clone, PartialEq, Eq, PartialOrd, Ord, Debug)]
pub(super) struct PanelId(pub String);

/// The node a Web panel's page is drawn in.
#[derive(Component)]
pub(super) struct Surface(pub PanelId);

/// The name of a Web panel's tab: its page's `title`, else `kept`,
/// the title it had when the view was kept, else the host of its
/// `address`, cut to [`TITLE_LETTERS`]; after the name of `agent`
/// when it is an agent's tab. A panel with none of them is a new tab.
pub(super) fn tab_name(
    title: &str,
    kept: Option<&str>,
    address: Option<&str>,
    agent: Option<&str>,
) -> String {
    let host = address.and_then(|address| {
        url::Url::parse(address)
            .ok()?
            .host_str()
            .map(|host| host.trim_start_matches("www.").to_owned())
    });
    let title = [Some(title), kept, host.as_deref()]
        .into_iter()
        .flatten()
        .map(str::trim)
        .find(|title| !title.is_empty());
    let mut shown = match title {
        Some(title) => {
            let mut cut =
                title.chars().take(TITLE_LETTERS).collect::<String>();
            if title.chars().count() > TITLE_LETTERS {
                cut.push_str("...");
            }
            cut
        }
        None => NEW_TAB.to_owned(),
    };
    if let Some(agent) = agent {
        shown = format!("{agent}: {shown}");
    }
    shown
}

/// Whether the dock window `id` shows a page: a Web panel or the
/// Files panel.
pub(super) fn has_page(id: &str) -> bool {
    is_panel(id) || id == FILES
}

/// Whether the dock window `id` is a Web panel.
pub(super) fn is_panel(id: &str) -> bool {
    id == PANEL || hamlet_core::panels::number(PANEL, id).is_some()
}

fn contents(panel: &PanelId) -> impl View + use<> {
    column((bar(panel), body(panel, |_| BLANK.to_owned())))
        .fills_width()
        .fills_height()
        .gap(0.0)
        .tagged(Scope(SCOPE))
        .tagged(panel.clone())
}

/// Back, forward and reload, the address, and the developer tools.
fn bar(panel: &PanelId) -> impl View + use<> {
    let panel = panel.clone();
    with_cx(move |cx| {
        let gap = cx.theme().space.gap;
        row((
            press(Glyph::Back, "Back", &panel, |world, page| {
                world.trigger(RequestGoBack { webview: page });
            }),
            press(
                Glyph::Forward,
                "Forward",
                &panel,
                |world, page| {
                    world.trigger(RequestGoForward { webview: page });
                },
            ),
            press(Glyph::Restore, "Reload", &panel, |world, page| {
                world.trigger(RequestReload { webview: page });
            }),
            address(&panel),
            crop::crop_button(&panel),
            press(
                Glyph::Code,
                "Developer tools",
                &panel,
                |world, page| {
                    world.trigger(RequestShowDevTool {
                        webview: page,
                    });
                },
            ),
        ))
        .gap(gap / 2.0)
        .padding(UiRect::all(px(gap / 2.0)))
        .align(AlignItems::Center)
        .width(percent(100.0))
        .shrink(0.0)
    })
}

/// The field of `panel`'s address, which loads what is typed in it,
/// or searches for it, on Enter or from the search press at its end.
fn address(panel: &PanelId) -> impl View + use<> {
    let shown = panel.clone();
    let typed = panel.clone();
    let searched = panel.clone();
    let field = text_field(Binding::new(
        derived(move |world: &World| {
            world
                .resource::<Addresses>()
                .0
                .get(&shown.0)
                .cloned()
                .unwrap_or_default()
        })
        .when(every_frame()),
        move |world, words: String| go(world, &typed, &words),
    ))
    .grow(1.0)
    .min_width(px(0.0))
    .padding(UiRect::new(px(8.0), px(30.0), px(0.0), px(0.0)))
    .rules(text_input)
    .tagged(AddressOf(panel.clone()));
    let search =
        row((button(glyph(Glyph::Lens, ICON).tone(Tone::Dim))
            .padding(UiRect::all(px(4.0)))
            .rules(link_row)
            .on_activate_with(move |world, _| {
                search(world, &searched);
            })
            .tooltip(|| {
                note("Go, or search the web for what is typed")
            }),))
        .position(PositionType::Absolute)
        .inset(UiRect::new(Val::Auto, px(3.0), px(0.0), px(0.0)))
        .align(AlignItems::Center);
    row((field, search)).grow(1.0).min_width(px(0.0)).gap(0.0)
}

/// Which panel's address a field is.
#[derive(Component)]
struct AddressOf(PanelId);

/// Loads what is typed in `panel`'s bar, unless the field already
/// loaded it as the press took the focus from it.
fn search(world: &mut World, panel: &PanelId) {
    let typed = world
        .query::<(&AddressOf, &Children)>()
        .iter(world)
        .filter(|(of, _)| of.0 == *panel)
        .flat_map(|(_, children)| children.iter().copied())
        .find_map(|kid| world.get::<EditableText>(kid))
        .map(|text| text.value().to_string());
    let Some(address) = typed.as_deref().and_then(web_page_or_search)
    else {
        return;
    };
    if world.resource::<Addresses>().0.get(&panel.0) != Some(&address)
    {
        go(world, panel, &address);
    }
}

/// A small press of `which`, named by a tooltip, that acts on the
/// panel's page once there is one.
fn press(
    which: Glyph,
    words: &'static str,
    panel: &PanelId,
    act: fn(&mut World, Entity),
) -> AnyView {
    let panel = panel.clone();
    button(glyph(which, ICON).tone(Tone::Dim))
        .padding(UiRect::all(px(4.0)))
        .rules(link_row)
        .on_activate_with(move |world, _| {
            if let Some(page) = page::of(world, &panel) {
                act(world, page);
            }
        })
        .tooltip(move || note(words))
        .boxed()
}

/// Loads the address typed into `panel`'s bar, or a search for what
/// was typed when it is not one.
pub(super) fn go(world: &mut World, panel: &PanelId, typed: &str) {
    let Some(address) = web_page_or_search(typed) else {
        return;
    };
    world
        .resource_mut::<Addresses>()
        .0
        .insert(panel.0.clone(), address.clone());
    page::navigate(world, panel, address);
}

/// What a panel's body holds.
#[derive(Clone, PartialEq)]
enum Body {
    /// The engine is not on this machine, and how fetching it goes.
    Missing(State),
    /// The engine did not start, for the reason given.
    Failed(String),
    /// No address yet, and the words that say what to do.
    Blank(String),
    Page,
}

/// What a Web panel with no address says.
const BLANK: &str = "Type an address above: a site, or localhost \
                     and a port for one an agent serves on this \
                     machine.";

/// The page, or the words of a panel that has none: `blank`'s while
/// it has no address.
pub(super) fn body(
    panel: &PanelId,
    blank: fn(&World) -> String,
) -> impl View + use<> {
    let shown = panel.clone();
    let panel = panel.clone();
    keyed(
        derived(move |world: &World| {
            if world.get_resource::<CefStatus>().is_none() {
                Body::Missing(fetch::shown(world))
            } else if let Some(CefStatus::Failed(error)) =
                world.get_resource::<CefStatus>()
            {
                Body::Failed(error.to_string())
            } else if world
                .resource::<Addresses>()
                .0
                .contains_key(&shown.0)
            {
                Body::Page
            } else {
                Body::Blank(blank(world))
            }
        })
        .when(every_frame()),
        move |body| match body {
            Body::Missing(state) => missing(state),
            Body::Failed(error) => words(format!(
                "The web engine did not start: {error}. A Web panel \
                 needs CEF where CEF_PATH points."
            )),
            Body::Blank(said) => words(said.clone()),
            // The sheet a box is drawn on over the page, which only
            // a Web panel's bar lays; the Files panel's page draws
            // its own.
            Body::Page => column((crop::sheet(&panel),))
                .gap(0.0)
                .grow(1.0)
                .fills_width()
                .min_height(px(0.0))
                .overflow(Overflow::clip())
                .tagged(Surface(panel.clone()))
                .boxed(),
        },
    )
    .within(
        column(())
            .gap(0.0)
            .grow(1.0)
            .fills_width()
            .min_height(px(0.0)),
    )
}

/// Shows a panel whose engine is not started, by `state`: the press
/// that fetches it, then a bar of how the fetch goes.
fn missing(state: &State) -> AnyView {
    let (said, press) = match state {
        State::Idle => (
            "Web panels need the web engine, CEF, which is not on \
             this machine yet. Fetching it puts about 340 MB from \
             CEF's own builds in your caches."
                .to_owned(),
            Some("Fetch the web engine"),
        ),
        State::Fetching { bytes, total } => {
            (fetching(*bytes, *total), None)
        }
        State::Fetched => (
            "The web engine is fetched. Hamlet is opening again to \
             start it."
                .to_owned(),
            None,
        ),
        State::Failed(why) => (
            format!("Fetching the web engine failed: {why}."),
            Some("Try again"),
        ),
        State::Helperless => (
            "The web engine is on this machine, but its helper is \
             missing. Install Hamlet again, or build it with cargo \
             build -p hamlet_app --features web."
                .to_owned(),
            None,
        ),
    };
    let state = state.clone();
    with_cx(move |cx| {
        let theme = cx.theme();
        let (section, gap) = (theme.space.section, theme.space.gap);
        let said = description(said.clone());
        let shown = match (&state, press) {
            (State::Fetching { bytes, total }, _) => column((
                said,
                match total {
                    Some(total) => progress_bar(
                        *bytes as f32 / *total as f32,
                        StatusKind::Warning,
                    )
                    .boxed(),
                    None => {
                        indeterminate_bar(StatusKind::Warning).boxed()
                    }
                },
            ))
            .gap(gap)
            .boxed(),
            (_, Some(text)) => column((
                said,
                row((action(Glyph::Lower, text, fetch::start),)),
            ))
            .boxed(),
            (_, None) => column((said,)).boxed(),
        };
        column((shown,))
            .padding(UiRect::all(px(section * 2.0)))
            .fills_width()
    })
    .boxed()
}

/// Words for a fetch that has `bytes` of `total`, to go over its bar:
/// the share and the megabytes, or that it is unpacking once all of
/// it is here.
fn fetching(bytes: u64, total: Option<u64>) -> String {
    const MB: u64 = 1_000_000;
    match total {
        Some(total) if bytes >= total => {
            "Unpacking the web engine…".to_owned()
        }
        Some(total) => format!(
            "Fetching the web engine… {}% ({} of {} MB)",
            bytes * 100 / total,
            bytes / MB,
            total / MB
        ),
        None => format!("Fetching the web engine… {} MB", bytes / MB),
    }
}

/// A bar of no known length: a stretch in the hue of `kind` that
/// slides along a neutral track.
fn indeterminate_bar(kind: StatusKind) -> impl View {
    with_cx(move |cx| {
        let theme = cx.theme();
        let height = 6.0;
        let stretch = row(())
            .position(PositionType::Absolute)
            .inset(
                derived(|world: &World| {
                    let time = world.resource::<Time<Real>>();
                    let sweep =
                        time.elapsed_secs() / SWEEP_SECS % 1.0;
                    UiRect::new(
                        percent(sweep * (100.0 - STRETCH)),
                        Val::Auto,
                        px(0.0),
                        px(0.0),
                    )
                })
                .when(every_frame()),
            )
            .width(percent(STRETCH))
            .height(percent(100.0))
            .radius(height / 2.0)
            .fill(theme.palette.status.get(kind).mark);
        row((stretch,))
            .width(percent(100.0))
            .height(px(height))
            .radius(height / 2.0)
            .fill(theme.palette.button_hover)
    })
}

fn words(words: String) -> AnyView {
    with_cx(move |cx| {
        let section = cx.theme().space.section;
        column((description(words.clone()),))
            .padding(UiRect::all(px(section * 2.0)))
            .fills_width()
    })
    .boxed()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_tab_is_named_by_its_page_its_kept_title_or_its_host() {
        let address = Some("https://www.example.com/a?b");
        assert_eq!(
            tab_name("Apple - Wikipedia", Some("Old"), address, None),
            "Apple - Wikipedia"
        );
        assert_eq!(tab_name("", Some("Old"), address, None), "Old");
        assert_eq!(tab_name(" ", None, address, None), "example.com");
        assert_eq!(tab_name("", None, None, None), NEW_TAB);
        assert_eq!(
            tab_name(
                "A title longer than the tab can hold",
                None,
                None,
                None
            ),
            "A title longer than the ..."
        );
        assert_eq!(
            tab_name("Docs", None, address, Some("Mayor")),
            "Mayor: Docs"
        );
    }

    #[test]
    fn a_fetch_says_how_far_it_has_got_and_unpacks_at_the_end() {
        assert_eq!(
            fetching(66_000_000, Some(132_000_000)),
            "Fetching the web engine… 50% (66 of 132 MB)"
        );
        assert_eq!(
            fetching(66_000_000, None),
            "Fetching the web engine… 66 MB"
        );
        assert_eq!(
            fetching(132_000_000, Some(132_000_000)),
            "Unpacking the web engine…"
        );
    }
}
