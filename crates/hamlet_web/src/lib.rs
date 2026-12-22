//! The Web panels: each shows a web page under a bar of its address
//! (ADR 0016). The addresses are kept with the view in every build;
//! the panels are only in a macOS or Windows build with the `web`
//! feature.

#[cfg(all(feature = "web", any(target_os = "macos", windows)))]
mod agents;
#[cfg(all(feature = "web", any(target_os = "macos", windows)))]
mod bridge;
#[cfg(all(feature = "web", any(target_os = "macos", windows)))]
mod crop;
#[cfg(all(feature = "web", any(target_os = "macos", windows)))]
mod cursor;
#[cfg(all(feature = "web", any(target_os = "macos", windows)))]
pub mod engine;
#[cfg(all(feature = "web", any(target_os = "macos", windows)))]
mod fetch;
#[cfg(all(feature = "web", any(target_os = "macos", windows)))]
mod files;
#[cfg(all(feature = "web", any(target_os = "macos", windows)))]
mod keys;
#[cfg(all(feature = "web", any(target_os = "macos", windows)))]
mod page;
#[cfg(all(feature = "web", any(target_os = "macos", windows)))]
mod panel;

use std::collections::BTreeMap;

use bevy::app::App;
use bevy::ecs::resource::Resource;
use hamlet_core::remember::RememberAppExt;

/// The id of the first Web panel. The others are `web-2`, `web-3`
/// and so on.
pub const PANEL: &str = "web";

/// The id of the Files panel, whose page is a hamlet's web IDE. Its
/// address holds a token of that IDE's run, so the view does not keep
/// it.
pub const FILES: &str = "files";

pub fn plugin(app: &mut App) {
    app.remember_as::<Addresses, _>(
        "web_addresses",
        |addresses| without_files(&addresses.0),
        |addresses, kept| addresses.0 = kept,
    )
    .remember_as::<AgentTabs, _>(
        "web_agents",
        |agents| agents.0.clone(),
        |agents, kept| agents.0 = kept,
    )
    .remember_as::<Titles, _>(
        "web_titles",
        |titles| without_files(&titles.0),
        |titles, kept| titles.0 = kept,
    );
    #[cfg(all(feature = "web", any(target_os = "macos", windows)))]
    {
        app.add_plugins((
            panel::plugin,
            crop::plugin,
            fetch::plugin,
            files::plugin,
        ));
        // The engine panics on start without its framework, so it is
        // started only when both it and the helper are there.
        if engine::located().is_some() && page::helper().exists() {
            // What pages emit, read once: each emit type's plugin
            // drains the engine's one channel and drops what it does
            // not parse, so each handler parses its own from this.
            app.add_plugins(bevy_cef::prelude::JsEmitEventPlugin::<
                serde_json::Value,
            >::default());
            app.add_plugins((
                page::plugin,
                cursor::plugin,
                keys::plugin,
                agents::plugin,
                bridge::plugin,
            ));
        }
    }
}

/// `by_panel` but the Files panel's, which holds a token of its IDE's
/// run.
fn without_files(
    by_panel: &BTreeMap<String, String>,
) -> BTreeMap<String, String> {
    by_panel
        .iter()
        .filter(|(panel, _)| *panel != FILES)
        .map(|(panel, value)| (panel.clone(), value.clone()))
        .collect()
}

/// The address each Web panel shows, by panel id, as the view keeps
/// it.
#[derive(Resource, Default, Clone, PartialEq, Debug)]
pub struct Addresses(pub BTreeMap<String, String>);

/// The title of each Web panel's page, by panel id, as the view keeps
/// it: its tab's name before the page loads again.
#[derive(Resource, Default, Clone, PartialEq, Debug)]
pub struct Titles(pub BTreeMap<String, String>);

/// The Web panels that are agents' tabs, with the id of each one's
/// agent, by panel id, as the view keeps them.
#[derive(Resource, Default, Clone, PartialEq, Debug)]
pub struct AgentTabs(pub BTreeMap<String, u64>);
