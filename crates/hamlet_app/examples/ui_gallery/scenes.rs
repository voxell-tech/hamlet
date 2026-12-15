//! Scenes of the panels and their controls held in fixed states.

mod dock;
mod sample;
mod selling;
mod sheets;
mod stalls;

use bevy::app::{
    App, Plugin, PostStartup, PostUpdate, Startup, Update,
};
use bevy::asset::Handle;
use bevy::ecs::resource::Resource;
use bevy::ecs::schedule::IntoScheduleConfigs;
use bevy::ecs::system::Res;
use bevy::ecs::world::World;
use bevy::image::Image;
use bevy::math::Rect;
use bevy::picking::PickingSettings;
use bevy::window::WindowTheme;
use bevy_fynix::dock::DockPlugin;
use bevy_fynix::{AnyView, Bevy, FynixPlugin};
use hamlet_app::appearance::{Appearance, Zoom};
use hamlet_app::bazaar::Stall;
use hamlet_app::{Roll, asking, chrome, menu, select, welcome};
use hamlet_assets::Tuning;
use hamlet_desktop::color_scheme::ColorScheme;
use hamlet_realm::sound::{Cue, SoundSettings};
use hamlet_ui::theme::{self, HamletTheme, Measures, Theme, Themes};

use self::dock::{open_settings, panels, seed_dock};
use self::sample::{first_run, print, setup};
use self::sheets::{
    ask_rewind, controls, hold, hold_message, icon_sheet,
    status_sheet,
};

/// A view of the gallery, its type erased.
type Ui = AnyView<Bevy, HamletTheme>;

/// Draws one [`Scene`] with the panels' own views and looks.
pub struct GalleryPlugin(pub Scene);

impl Plugin for GalleryPlugin {
    fn build(&self, app: &mut App) {
        app.add_plugins((
            hamlet_client::ClientPlugin { server: None },
            FynixPlugin::<HamletTheme>::default(),
            DockPlugin::<HamletTheme>::default(),
        ));
        theme::show(app.world_mut(), HamletTheme::designed());
        if matches!(self.0, Scene::Stall(..) | Scene::Market(..)) {
            app.add_plugins(stalls::plugin);
        }
        if let Some((theme, shade)) = chosen() {
            // As the computer says, which the Appearance page
            // follows.
            app.insert_resource(ColorScheme::Says(shade));
            theme::show(app.world_mut(), theme);
        }
        app.add_plugins(theme::weight_plugin);
        app.insert_resource(self.0)
            // No pointer moves here, so a held hover stays held.
            .insert_resource(PickingSettings {
                is_hover_enabled: false,
                ..PickingSettings::default()
            })
            .init_resource::<Roll>()
            .init_resource::<SoundSettings>()
            .init_resource::<hamlet_app::limits::Book>()
            .init_resource::<hamlet_app::models::Shelf>()
            .init_resource::<hamlet_app::models::Draft>()
            .init_resource::<hamlet_app::models::Role>()
            .init_resource::<hamlet_app::mcp::McpPage>()
            .init_resource::<hamlet_app::limits::Part>()
            .init_resource::<menu::OpenMenu>()
            .insert_resource(first_run(self.0))
            .init_resource::<chrome::ChromeSettings>()
            .insert_resource(Themes::shipped())
            .init_resource::<ColorScheme>()
            .init_resource::<Appearance>()
            .init_resource::<Zoom>()
            .add_message::<Cue>()
            // The gallery sets its theme by hand, not
            // `theme::plugin`.
            .add_message::<theme::ThemeChanged>()
            .add_systems(Startup, (setup, chrome::draw_marks))
            .add_systems(
                PostStartup,
                (seed_dock, mount_scene).chain(),
            )
            .add_systems(PostUpdate, open_settings)
            .add_systems(
                Update,
                (
                    sample::overview::later,
                    sample::hub::open_context.run_if(
                        |scene: Res<Scene>| *scene == Scene::Context,
                    ),
                    hold,
                    print,
                    (hold_message, ask_rewind).run_if(
                        |scene: Res<Scene>| *scene == Scene::Rewind,
                    ),
                ),
            )
            // The menus, and what the world asks of them.
            .init_resource::<hamlet_realm::pick::Asked>()
            .init_resource::<hamlet_realm::pick::AskedGround>()
            .init_resource::<welcome::projects::Projects>()
            .add_plugins((
                hamlet_app::world_menu::plugin,
                hamlet_app::search::plugin,
                menu::plugin,
                hamlet_app::toasts::plugin,
                hamlet_app::plans::plugin,
                hamlet_app::secret::plugin,
                hamlet_app::desk_still,
                welcome::key_plugin,
                hamlet_ui::widgets::plugin,
                hamlet_ui::markdown::plugin,
                hamlet_app::screens::plugin,
                asking::plugin,
                select::plugin,
            ));
    }
}

/// The theme and shade `GALLERY_THEME` names, as `Hamlet:light`.
fn chosen() -> Option<(HamletTheme, WindowTheme)> {
    let (family, shade) = named()?;
    let themes = Themes::shipped();
    let palette = family_in(&themes, &family)
        .variants
        .get(shade)
        .palette
        .clone();
    Some((HamletTheme::new(palette, &Measures::designed()), shade))
}

/// The family `GALLERY_THEME` names among `themes`.
pub(crate) fn chosen_family(themes: &Themes) -> Option<&Theme> {
    let (family, _) = named()?;
    Some(family_in(themes, &family))
}

/// The family and shade `GALLERY_THEME` names.
fn named() -> Option<(String, WindowTheme)> {
    let named = std::env::var("GALLERY_THEME").ok()?;
    let (family, shade) = named
        .split_once(':')
        .expect("GALLERY_THEME is <family>:<light|dark>");
    let shade = match shade.to_lowercase().as_str() {
        "light" => WindowTheme::Light,
        "dark" => WindowTheme::Dark,
        other => {
            panic!("GALLERY_THEME shade {other} is not light or dark")
        }
    };
    Some((family.to_string(), shade))
}

/// The shipped family called `name`, in any case.
fn family_in<'a>(themes: &'a Themes, name: &str) -> &'a Theme {
    themes
        .iter()
        .find(|theme| theme.name.eq_ignore_ascii_case(name))
        .expect("GALLERY_THEME names a shipped family")
}

/// The scene a gallery shows.
#[derive(Resource, Clone, Copy, PartialEq, Eq)]
pub enum Scene {
    /// Every control in each of its states.
    Controls,
    /// The three panels at rest.
    Panels,
    /// The panels while something waits for the chief.
    Waiting,
    /// The panels while the chat's field is typed in.
    Field,
    /// A long chat with a turn's steps unfolded.
    Chat,
    /// An agent's chat with several speakers.
    Group,
    /// A chat with links of every kind in it, the pointer on one.
    Links,
    /// A chat with the changes of a turn's edits in it.
    Edits,
    /// A chat with pictures in it.
    Pictures,
    /// A chat with images sent, attached and dragged over the window.
    Images,
    /// [`Scene::Images`] for a model that sees no images.
    NoImages,
    /// A chat asking before a rewind to one of the chief's messages.
    Rewind,
    /// A chat nothing has been said in.
    Quiet,
    /// An agent's memory.
    Memory,
    /// An agent's character.
    Character,
    /// The whole of an agent's prompt.
    Prompt,
    /// The Hub with its rail open over a realm at work.
    Hub,
    /// The Hub's page of a profile.
    Profile,
    /// The Hub's page of the realm, over a realm at work.
    Realm,
    /// The starting desk, narrow enough for the rail's icons.
    Desk,
    /// Toasts stacked over the realm.
    Toasts,
    /// The popup an agent's model is chosen in, over the Hub.
    Models,
    /// That popup with a search typed in it.
    ModelsSearch,
    /// The Hub's page of the realm, with nothing selected.
    Overview,
    /// One hamlet and everyone in it.
    Hamlet,
    /// The running of that hamlet: its budget, models and limits.
    Bylaws,
    /// A chief, with every choice of its look.
    Chief,
    /// The Settings panel.
    Settings,
    /// The Settings panel at its Models page.
    SettingsModels,
    /// The Settings panel at its Endpoints page, each signed-in plan
    /// with its limits.
    SettingsEndpoints,
    /// The Settings panel at its Charter page.
    Charter,
    /// The Settings panel at its Workspace page, a remote one chosen.
    Workspace,
    /// The Settings panel at its MCP Servers page: one up, one to
    /// sign in to, and those other programs list.
    Mcp,
    /// The Settings panel at its Sight page, with its dials.
    Sight,
    /// The Settings panel at its Appearance page.
    Appearance(WindowTheme),
    /// The Agent Bazaar at a stall's tab, with the buttons of these
    /// words pressed one after another.
    Stall(Stall, &'static [&'static str]),
    /// The same with the bazaar's server answering as `Trade` says.
    Market(Stall, Trade, &'static [&'static str]),
    /// Every icon, at each size it is drawn for.
    Icons,
    /// The panels with the HAMLET menu open.
    Menu,
    /// The Terminal panel showing an agent's commands.
    Terminal,
    /// The Terminal panel showing the chief's shell, typed in.
    TerminalShell,
    /// Two Terminal panels side by side, the second's list hidden.
    TerminalPanels,
    /// The Terminal panel with the menu of its "+" open.
    TerminalPick,
    /// The Hub's thread with the menu of its "..." open.
    HubMenu,
    /// The first-run screen at one of its steps.
    Welcome(welcome::Step),
    /// The first-run provider step, searched for the words.
    ProviderSearch(&'static str),
    /// The Hub with an agent merged into another.
    Merged,
    /// The Hub's page of a hamlet with agents in every state.
    Agents,
    /// A chat with inline code and links in it.
    Code,
    /// The status marks, pills, bars, chips and solid buttons.
    Status,
    /// The popup of a chat's context, open over its ring.
    Context,
    /// A chat while its earlier messages are summarized.
    Compacting,
}

/// How the bazaar's server stands in a scene of the market.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Trade {
    SignedOut,
    SignedIn,
    /// Signed in, with no seller terms agreed to and no payouts.
    NewSeller,
    /// A listing waits to be paid for on Stripe's page.
    Paying,
    /// A listing bought is set up in the realm.
    Installing,
    /// A listing of the chief's rejected by the bazaar's checks.
    Rejected,
    /// The bazaar cannot be reached, so the stalls show samples.
    Unreached,
    /// The chief sells nothing yet, with the bazaar's panel alone.
    SellingNothing,
    /// The chief sells listings with a version at each state, with
    /// the bazaar's panel alone.
    Selling,
    /// The same, with the bazaar's panel narrow beside the world.
    SellingNarrow,
}

impl Trade {
    /// The chief sells at the desk, the bazaar's panel beside the
    /// world at most.
    pub fn is_alone(self) -> bool {
        matches!(
            self,
            Trade::SellingNothing
                | Trade::Selling
                | Trade::SellingNarrow
        )
    }
}

/// The share of the window the world takes beside the bazaar's panel
/// in the sell scenes; the panel is alone without one.
#[derive(Resource)]
pub struct Side(pub Option<f32>);

impl Scene {
    /// The first-run step the scene shows, if any.
    pub fn first_run(self) -> Option<welcome::Step> {
        match self {
            Scene::Welcome(step) => Some(step),
            Scene::ProviderSearch(_) => Some(welcome::Step::Provider),
            _ => None,
        }
    }
}

/// The picture in the world's place, and the part of it shown.
#[derive(Resource)]
pub struct Stand(pub Handle<Image>, pub Rect);

/// The update on which the buttons shown as done are pressed.
#[derive(Resource)]
pub struct Strike(pub u32);

fn mount_scene(world: &mut World) {
    let view = match *world.resource::<Scene>() {
        Scene::Controls => controls(),
        Scene::Icons => icon_sheet(),
        Scene::Status => status_sheet(),
        _ => panels(),
    };
    hamlet_ui::rules::mount(world, view);
    // The menus and questions the app's own root draws over all.
    hamlet_ui::rules::mount(world, hamlet_app::world_menu::view());
}
