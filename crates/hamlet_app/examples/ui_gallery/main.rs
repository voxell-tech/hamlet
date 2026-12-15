//! Stills of the panels and their controls, drawn without a window
//! (docs/ui-warmth.md). The scenes are in `scenes.rs`.
//!
//! Every still: `cargo run --example ui_gallery`
//! Into a folder: `cargo run --example ui_gallery -- --out <dir>`
//! One scene: `cargo run --example ui_gallery -- --scene controls`
//! Sooner, to catch what fades: the same with `--strike 12`
//! Another size, or another picture of the world, shown whole:
//! `--size 1600x900 --world <png>`
//! A scene in a window to use by hand: `-- --scene hub --live`
//! The seller's desk beside the world, its panel this many pixels
//! wide: `-- --scene sell-list --side 420`

#[path = "../common/offscreen.rs"]
mod offscreen;
mod scenes;

use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::Duration;

use bevy::image::{CompressedImageFormats, ImageSampler, ImageType};
use bevy::prelude::*;
use bevy::time::TimeUpdateStrategy;
use bevy::window::WindowTheme;
use hamlet_app::bazaar::Stall;
use hamlet_app::pictures::Pictures;
use hamlet_app::welcome::Step;

use self::offscreen::{Target, word};
use self::scenes::{
    GalleryPlugin, Scene, Side, Stand, Strike, Trade,
};

/// A still of the world, shown where the world is drawn.
const WORLD: &str = concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/examples/ui_gallery/world.png"
);

/// One still: its name, scene, size and scale.
struct Shot {
    name: &'static str,
    scene: Scene,
    size: UVec2,
    scale: f32,
}

/// A still of the Agent Bazaar.
const fn bazaar(name: &'static str, scene: Scene) -> Shot {
    Shot {
        name,
        scene,
        size: UVec2::new(1440, 1000),
        scale: 1.0,
    }
}

/// A still of the Agent Bazaar with its server answering as `trade`
/// says.
const fn market(
    name: &'static str,
    stall: Stall,
    trade: Trade,
    words: &'static [&'static str],
) -> Shot {
    Shot {
        name,
        scene: Scene::Market(stall, trade, words),
        size: UVec2::new(1440, 1100),
        scale: 1.0,
    }
}

/// The stills of the Outfits stall, the chief signed in.
const OUTFIT_SHOTS: [Shot; 3] = [
    market("outfits", Stall::Outfits, Trade::SignedIn, &[]),
    market(
        "outfits-asset",
        Stall::Outfits,
        Trade::SignedIn,
        &["Sakura"],
    ),
    market(
        "outfits-fitting",
        Stall::Outfits,
        Trade::SignedIn,
        &["Fitting"],
    ),
];

/// A still of the seller's desk, the bazaar's panel alone in the
/// window (or beside the world, for `Trade::SellingNarrow`), with
/// the chief selling as `trade` says.
const fn sell(
    name: &'static str,
    trade: Trade,
    words: &'static [&'static str],
) -> Shot {
    Shot {
        name,
        scene: Scene::Market(Stall::Agents, trade, words),
        size: UVec2::new(1280, 1100),
        scale: 1.0,
    }
}

/// The stills of the seller's desk, the chief signed in.
const SELL_SHOTS: [Shot; 9] = [
    sell("sell-empty", Trade::SellingNothing, &["Yours"]),
    sell("sell-list", Trade::Selling, &["Yours"]),
    sell(
        "sell-new-agent",
        Trade::Selling,
        &["Yours", "New listing", "Agent", "Baker"],
    ),
    sell(
        "sell-draft",
        Trade::Selling,
        &["Yours", "Lighthouse Keeper"],
    ),
    sell(
        "sell-verified",
        Trade::Selling,
        &["Yours", "Lighthouse Keeper", "v0.0.3"],
    ),
    sell(
        "sell-rejected",
        Trade::Selling,
        &["Yours", "Lighthouse Keeper", "v0.0.2"],
    ),
    sell(
        "sell-unverified",
        Trade::Selling,
        &["Yours", "Lighthouse Keeper", "v0.0.1"],
    ),
    sell("sell-checking", Trade::Selling, &["Yours", "Ferryman"]),
    sell(
        "sell-narrow",
        Trade::SellingNarrow,
        &["Yours", "Lighthouse Keeper"],
    ),
];

const SHOTS: [Shot; 85] = [
    bazaar("bazaar-models", Scene::Stall(Stall::Models, &[])),
    bazaar(
        "bazaar-model",
        Scene::Stall(Stall::Models, &["Claude Sonnet 4.5"]),
    ),
    bazaar("bazaar-skills", Scene::Stall(Stall::Skills, &[])),
    bazaar(
        "bazaar-skill",
        Scene::Stall(Stall::Skills, &["vercel-react-best-practices"]),
    ),
    bazaar("bazaar-tools", Scene::Stall(Stall::Tools, &[])),
    bazaar(
        "bazaar-tool",
        Scene::Stall(Stall::Tools, &["Excalidraw Whiteboard"]),
    ),
    bazaar("bazaar-agents", Scene::Stall(Stall::Agents, &[])),
    bazaar(
        "bazaar-listing",
        Scene::Stall(Stall::Agents, &["Research Assistant"]),
    ),
    bazaar("bazaar-hamlets", Scene::Stall(Stall::Hamlets, &[])),
    bazaar(
        "bazaar-hamlet",
        Scene::Stall(Stall::Hamlets, &["Open Source Maintainer Kit"]),
    ),
    market("market-agents", Stall::Agents, Trade::SignedIn, &[]),
    market(
        "market-agents-signed-out",
        Stall::Agents,
        Trade::SignedOut,
        &[],
    ),
    market(
        "market-agents-samples",
        Stall::Agents,
        Trade::Unreached,
        &[],
    ),
    market(
        "market-agent-buy",
        Stall::Agents,
        Trade::SignedOut,
        &["Wick Lantern"],
    ),
    market(
        "market-agent-signed-in",
        Stall::Agents,
        Trade::SignedIn,
        &["Wick Lantern"],
    ),
    market(
        "market-agent-paying",
        Stall::Agents,
        Trade::Paying,
        &["Wick Lantern"],
    ),
    market(
        "market-agent-installing",
        Stall::Agents,
        Trade::Installing,
        &["Wick Lantern"],
    ),
    market(
        "market-agent-update",
        Stall::Agents,
        Trade::SignedIn,
        &["Letter Scribe"],
    ),
    market(
        "market-tools-owned",
        Stall::Tools,
        Trade::SignedIn,
        &["Cal Clock"],
    ),
    market(
        "market-hamlet",
        Stall::Hamlets,
        Trade::SignedIn,
        &["Small Press"],
    ),
    market(
        "market-sign-in",
        Stall::Agents,
        Trade::SignedOut,
        &["Sign in"],
    ),
    market(
        "market-sign-up",
        Stall::Agents,
        Trade::SignedOut,
        &["Sign in", "Make an account"],
    ),
    market(
        "market-forgot",
        Stall::Agents,
        Trade::SignedOut,
        &["Sign in", "Forgot your password?"],
    ),
    market(
        "market-account",
        Stall::Agents,
        Trade::SignedIn,
        &["Account"],
    ),
    market(
        "market-desk-new-seller",
        Stall::Agents,
        Trade::NewSeller,
        &["Yours"],
    ),
    market(
        "market-seller-terms",
        Stall::Agents,
        Trade::NewSeller,
        &["Account", "Read the seller terms"],
    ),
    market(
        "market-desk",
        Stall::Agents,
        Trade::SignedIn,
        &["Sell an agent"],
    ),
    market(
        "market-yours",
        Stall::Agents,
        Trade::SignedIn,
        &["Yours"],
    ),
    market(
        "market-desk-change",
        Stall::Agents,
        Trade::SignedIn,
        &["Yours", "Tutor Owl"],
    ),
    market(
        "market-desk-rejected",
        Stall::Agents,
        Trade::Rejected,
        &["Yours", "Tutor Owl"],
    ),
    Shot {
        name: "merged",
        scene: Scene::Merged,
        size: UVec2::new(1800, 860),
        scale: 1.0,
    },
    Shot {
        name: "agents",
        scene: Scene::Agents,
        size: UVec2::new(1800, 860),
        scale: 1.0,
    },
    Shot {
        name: "code",
        scene: Scene::Code,
        size: UVec2::new(1440, 860),
        scale: 1.0,
    },
    Shot {
        name: "status",
        scene: Scene::Status,
        size: UVec2::new(900, 800),
        scale: 2.0,
    },
    Shot {
        name: "menu",
        scene: Scene::Menu,
        size: UVec2::new(1440, 860),
        scale: 1.0,
    },
    Shot {
        name: "icons",
        scene: Scene::Icons,
        size: UVec2::new(1200, 920),
        scale: 1.0,
    },
    Shot {
        name: "settings",
        scene: Scene::Settings,
        size: UVec2::new(1440, 1100),
        scale: 1.0,
    },
    Shot {
        name: "chief",
        scene: Scene::Chief,
        size: UVec2::new(1440, 860),
        scale: 1.0,
    },
    Shot {
        name: "hub",
        scene: Scene::Hub,
        size: UVec2::new(1800, 860),
        scale: 1.0,
    },
    Shot {
        name: "context",
        scene: Scene::Context,
        size: UVec2::new(1440, 860),
        scale: 2.0,
    },
    Shot {
        name: "compacting",
        scene: Scene::Compacting,
        size: UVec2::new(1440, 860),
        scale: 2.0,
    },
    Shot {
        name: "profile",
        scene: Scene::Profile,
        size: UVec2::new(1800, 1100),
        scale: 1.0,
    },
    Shot {
        name: "realm",
        scene: Scene::Realm,
        size: UVec2::new(1800, 1100),
        scale: 1.0,
    },
    Shot {
        name: "desk",
        scene: Scene::Desk,
        size: UVec2::new(1440, 860),
        scale: 1.0,
    },
    Shot {
        name: "models",
        scene: Scene::Models,
        size: UVec2::new(1800, 860),
        scale: 1.0,
    },
    Shot {
        name: "models-search",
        scene: Scene::ModelsSearch,
        size: UVec2::new(1800, 860),
        scale: 1.0,
    },
    Shot {
        name: "settings-models",
        scene: Scene::SettingsModels,
        size: UVec2::new(1440, 1100),
        scale: 1.0,
    },
    Shot {
        name: "settings-endpoints",
        scene: Scene::SettingsEndpoints,
        size: UVec2::new(1440, 1000),
        scale: 1.0,
    },
    Shot {
        name: "toasts",
        scene: Scene::Toasts,
        size: UVec2::new(1440, 860),
        scale: 1.0,
    },
    Shot {
        name: "overview",
        scene: Scene::Overview,
        size: UVec2::new(1440, 860),
        scale: 1.0,
    },
    Shot {
        name: "hamlet",
        scene: Scene::Hamlet,
        size: UVec2::new(1440, 860),
        scale: 1.0,
    },
    Shot {
        name: "bylaws",
        scene: Scene::Bylaws,
        size: UVec2::new(1440, 1500),
        scale: 1.0,
    },
    Shot {
        name: "chat",
        scene: Scene::Chat,
        size: UVec2::new(1440, 860),
        scale: 1.0,
    },
    Shot {
        name: "group",
        scene: Scene::Group,
        size: UVec2::new(1440, 1500),
        scale: 1.0,
    },
    Shot {
        name: "links",
        scene: Scene::Links,
        size: UVec2::new(1440, 860),
        scale: 1.0,
    },
    Shot {
        name: "edits",
        scene: Scene::Edits,
        size: UVec2::new(1440, 1500),
        scale: 1.0,
    },
    Shot {
        name: "pictures",
        scene: Scene::Pictures,
        size: UVec2::new(1440, 1560),
        scale: 1.0,
    },
    Shot {
        name: "images",
        scene: Scene::Images,
        size: UVec2::new(1440, 860),
        scale: 1.0,
    },
    Shot {
        name: "no-images",
        scene: Scene::NoImages,
        size: UVec2::new(1440, 860),
        scale: 1.0,
    },
    Shot {
        name: "rewind",
        scene: Scene::Rewind,
        size: UVec2::new(1440, 860),
        scale: 1.0,
    },
    Shot {
        name: "quiet",
        scene: Scene::Quiet,
        size: UVec2::new(1440, 860),
        scale: 1.0,
    },
    Shot {
        name: "memory",
        scene: Scene::Memory,
        size: UVec2::new(1440, 860),
        scale: 1.0,
    },
    Shot {
        name: "character",
        scene: Scene::Character,
        size: UVec2::new(1440, 1100),
        scale: 1.0,
    },
    Shot {
        name: "prompt",
        scene: Scene::Prompt,
        size: UVec2::new(1440, 860),
        scale: 1.0,
    },
    Shot {
        name: "charter",
        scene: Scene::Charter,
        size: UVec2::new(1440, 1100),
        scale: 1.0,
    },
    Shot {
        name: "sight",
        scene: Scene::Sight,
        size: UVec2::new(1440, 1100),
        scale: 1.0,
    },
    Shot {
        name: "appearance",
        scene: Scene::Appearance(WindowTheme::Dark),
        size: UVec2::new(1440, 1100),
        scale: 1.0,
    },
    Shot {
        name: "appearance-light",
        scene: Scene::Appearance(WindowTheme::Light),
        size: UVec2::new(1440, 1100),
        scale: 1.0,
    },
    Shot {
        name: "workspace",
        scene: Scene::Workspace,
        size: UVec2::new(1440, 1100),
        scale: 1.0,
    },
    Shot {
        name: "mcp",
        scene: Scene::Mcp,
        size: UVec2::new(1440, 1100),
        scale: 1.0,
    },
    Shot {
        name: "controls",
        scene: Scene::Controls,
        size: UVec2::new(900, 800),
        scale: 2.0,
    },
    Shot {
        name: "panels",
        scene: Scene::Panels,
        size: UVec2::new(1440, 860),
        scale: 1.0,
    },
    Shot {
        name: "waiting",
        scene: Scene::Waiting,
        size: UVec2::new(1440, 860),
        scale: 1.0,
    },
    Shot {
        name: "field",
        scene: Scene::Field,
        size: UVec2::new(1440, 860),
        scale: 1.0,
    },
    Shot {
        name: "terminal",
        scene: Scene::Terminal,
        size: UVec2::new(1440, 860),
        scale: 1.0,
    },
    Shot {
        name: "terminal-shell",
        scene: Scene::TerminalShell,
        size: UVec2::new(1440, 860),
        scale: 1.0,
    },
    Shot {
        name: "terminal-panels",
        scene: Scene::TerminalPanels,
        size: UVec2::new(1440, 860),
        scale: 1.0,
    },
    Shot {
        name: "hub-menu",
        scene: Scene::HubMenu,
        size: UVec2::new(1800, 860),
        scale: 1.0,
    },
    Shot {
        name: "terminal-pick",
        scene: Scene::TerminalPick,
        size: UVec2::new(1440, 860),
        scale: 1.0,
    },
    Shot {
        name: "welcome",
        scene: Scene::Welcome(Step::Provider),
        size: UVec2::new(1180, 680),
        scale: 1.0,
    },
    Shot {
        name: "welcome-key",
        scene: Scene::Welcome(Step::Key),
        size: UVec2::new(1180, 680),
        scale: 1.0,
    },
    Shot {
        name: "welcome-providers-search",
        scene: Scene::ProviderSearch("open"),
        size: UVec2::new(1180, 680),
        scale: 1.0,
    },
    Shot {
        name: "welcome-providers-none",
        scene: Scene::ProviderSearch("zzz"),
        size: UVec2::new(1180, 680),
        scale: 1.0,
    },
    Shot {
        name: "welcome-local",
        scene: Scene::Welcome(Step::Local),
        size: UVec2::new(1180, 680),
        scale: 1.0,
    },
    Shot {
        name: "welcome-models",
        scene: Scene::Welcome(Step::Models),
        size: UVec2::new(1180, 680),
        scale: 1.0,
    },
];

/// The update the done buttons are pressed on, unless `--strike`
/// says.
const STRIKE: u32 = 240;
const AFTER: u32 = 7;
const WRITE: u32 = 60;

/// The width of the bazaar's panel beside the world in the
/// `Trade::SellingNarrow` scene, unless `--side` says.
const SIDE: f32 = 420.0;

#[derive(Resource)]
struct Output(PathBuf);

fn main() {
    let out = word("--out").map(PathBuf::from).unwrap_or_else(|| {
        Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("examples/ui_gallery/out")
    });
    std::fs::create_dir_all(&out).expect("output folder");
    let Some(scene) = word("--scene") else {
        // A scene to a process: each starts from nothing.
        let me = std::env::current_exe().expect("this program");
        for shot in
            SHOTS.iter().chain(&OUTFIT_SHOTS).chain(&SELL_SHOTS)
        {
            let status = Command::new(&me)
                .args(["--scene", shot.name, "--out"])
                .arg(&out)
                .status()
                .expect("run a scene");
            assert!(status.success(), "{} failed", shot.name);
        }
        return;
    };
    let shot = SHOTS
        .iter()
        .chain(&OUTFIT_SHOTS)
        .chain(&SELL_SHOTS)
        .find(|shot| shot.name == scene)
        .expect("a scene named in SHOTS");
    if std::env::args().any(|arg| arg == "--live") {
        live(shot);
        return;
    }
    draw(shot, out.join(format!("{}.png", shot.name)));
}

/// Opens the scene in a window of its own, to be used by hand.
fn live(shot: &Shot) {
    let mut app = App::new();
    app.add_plugins(DefaultPlugins.set(WindowPlugin {
        primary_window: Some(Window {
            title: format!("Hamlet gallery: {}", shot.name),
            resolution: bevy::window::WindowResolution::new(
                shot.size.x,
                shot.size.y,
            ),
            ..default()
        }),
        ..default()
    }));
    let world = std::fs::read(WORLD).ok().and_then(|bytes| {
        Image::from_buffer(
            &bytes,
            ImageType::Extension("png"),
            CompressedImageFormats::NONE,
            true,
            ImageSampler::linear(),
            default(),
        )
        .ok()
    });
    if let Some(world) = world {
        let world = app
            .world_mut()
            .resource_mut::<Assets<Image>>()
            .add(world);
        app.insert_resource(Stand(
            world,
            Rect::new(0.0, 150.0, 720.0, 850.0),
        ));
    }
    // Nothing is pressed for it: the hand at the window does that.
    app.insert_resource(Strike(u32::MAX))
        .add_plugins(GalleryPlugin(shot.scene))
        // A hand at the window needs hover, which the stills keep
        // off.
        .insert_resource(bevy::picking::PickingSettings::default())
        .add_systems(Startup, |mut commands: Commands| {
            commands.spawn((Camera2d, IsDefaultUiCamera));
        });
    app.run();
}

fn draw(shot: &Shot, path: PathBuf) {
    let size = word("--size")
        .and_then(|size| {
            let (wide, tall) = size.split_once('x')?;
            Some(UVec2::new(wide.parse().ok()?, tall.parse().ok()?))
        })
        .unwrap_or(shot.size);
    let mut app = App::new();
    app.add_plugins(offscreen::plugins(size));
    let pixels = (size.as_vec2() * shot.scale).as_uvec2();
    Target::insert(&mut app, pixels, shot.scale);
    let own = word("--world");
    let from = own.clone().unwrap_or_else(|| WORLD.to_string());
    let world = std::fs::read(from).ok().and_then(|bytes| {
        Image::from_buffer(
            &bytes,
            ImageType::Extension("png"),
            CompressedImageFormats::NONE,
            true,
            ImageSampler::linear(),
            default(),
        )
        .ok()
    });
    let mut images = app.world_mut().resource_mut::<Assets<Image>>();
    let world = world.map(|world| images.add(world));
    if let Some(world) = world {
        let whole = images.get(&world).map(Image::size_f32);
        let part = match (own, whole) {
            (Some(_), Some(whole)) => {
                Rect::from_corners(Vec2::ZERO, whole)
            }
            // The house and its lantern, wider than tall.
            _ => Rect::new(0.0, 150.0, 720.0, 850.0),
        };
        app.insert_resource(Stand(world, part));
    }
    let narrow = matches!(
        shot.scene,
        Scene::Market(_, Trade::SellingNarrow, _)
    );
    let side = word("--side")
        .and_then(|side| side.parse::<f32>().ok())
        .or(narrow.then_some(SIDE));
    app.insert_resource(Side(
        side.map(|side| 1.0 - side / size.x as f32),
    ))
    .insert_resource(Output(path))
    .insert_resource(Strike(
        word("--strike")
            .and_then(|at| at.parse::<u32>().ok())
            .unwrap_or(STRIKE),
    ))
    .insert_resource(TimeUpdateStrategy::ManualDuration(
        Duration::from_secs_f64(1.0 / 60.0),
    ))
    .add_plugins(GalleryPlugin(shot.scene))
    .add_systems(Startup, camera)
    .add_systems(Update, capture);
    app.run();
}

fn camera(mut commands: Commands, target: Res<Target>) {
    commands.spawn((Camera2d, target.drawn(), IsDefaultUiCamera));
}

/// Takes the still a moment after the strike, and leaves once
/// written.
fn capture(
    mut commands: Commands,
    target: Res<Target>,
    out: Res<Output>,
    strike: Res<Strike>,
    pictures: Res<Pictures>,
    mut update: Local<u32>,
    mut exit: MessageWriter<AppExit>,
) {
    if pictures.is_waiting() {
        return;
    }
    *update += 1;
    if *update == strike.0 + AFTER {
        target.shoot(&mut commands, out.0.clone());
    }
    if *update > strike.0 + AFTER + WRITE {
        exit.write(AppExit::Success);
    }
}
