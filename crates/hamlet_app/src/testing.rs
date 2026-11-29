//! Helpers the tests of several modules share.

use bevy::app::App;
use hamlet_core::fynix::dock::DockTree;
use hamlet_core::testing::settle;
use hamlet_desktop::awake::KeepAwake;
use hamlet_settings::pages::SettingsPane;
use hamlet_ui::theme::HamletTheme;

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
        hamlet_ui::widgets::secret::plugin,
    ))
    .init_resource::<KeepAwake>()
    .insert_resource(SettingsPane(pane));
    bevy_fynix::mount::<HamletTheme>(
        app.world_mut(),
        hamlet_settings::screen(),
    );
    settle(&mut app);
    app
}
