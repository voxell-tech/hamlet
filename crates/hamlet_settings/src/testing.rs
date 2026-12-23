//! Helpers the tests of the pages share.

use bevy::app::App;
use hamlet_core::desktop::awake::KeepAwake;
use hamlet_core::testing::settle;

use crate::pages::SettingsPane;

/// The Settings panel open on `pane`, over the shared panels.
pub(crate) fn settings_page(pane: Option<&'static str>) -> App {
    let mut app = hamlet_core::testing::panel_app();
    app.add_plugins((
        crate::plugin,
        hamlet_core::ui::widgets::secret::plugin,
    ))
    .init_resource::<KeepAwake>()
    .insert_resource(SettingsPane(pane));
    hamlet_core::testing::mount(&mut app, crate::screen());
    settle(&mut app);
    app
}
