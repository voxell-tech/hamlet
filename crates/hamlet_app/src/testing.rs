//! Helpers the tests of several modules share.

use bevy::app::App;
use hamlet_core::testing::settle;
use hamlet_desktop::awake::KeepAwake;
use hamlet_settings::pages::SettingsPane;
use hamlet_ui::theme::HamletTheme;

/// The settings screen open on `pane`, over the Hub's panels.
pub(crate) fn settings_page(pane: Option<&'static str>) -> App {
    let mut app = hamlet_hub::testing::panel_app();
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
