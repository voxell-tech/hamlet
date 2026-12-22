//! Helpers the tests of several modules share.

use bevy::app::App;
use hamlet_core::desktop::awake::KeepAwake;
use hamlet_core::fynix::dock::DockTree;
use hamlet_core::testing::settle;
use hamlet_core::ui::theme::HamletTheme;
use hamlet_settings::pages::SettingsPane;

/// The panels over an empty dock.
pub(crate) fn panel_app() -> App {
    let mut app = hamlet_core::testing::panel_app();
    app.init_resource::<DockTree>();
    app
}

/// The settings screen open on `pane`.
pub(crate) fn settings_page(pane: Option<&'static str>) -> App {
    let mut app = panel_app();
    app.add_plugins((
        hamlet_settings::plugin,
        crate::pages::plugin,
        hamlet_core::ui::widgets::secret::plugin,
    ))
    .init_resource::<KeepAwake>()
    .insert_resource(SettingsPane(pane));
    hamlet_core::fynix::mount::<HamletTheme>(
        app.world_mut(),
        hamlet_settings::screen(),
    );
    settle(&mut app);
    app
}
