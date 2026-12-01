//! PC player-host / dev client. M0: window with a lit test scene and a version overlay.

use bevy::prelude::*;
use strike_client::{TestScenePlugin, Versions};

fn main() -> AppExit {
    App::new()
        .add_plugins(DefaultPlugins.set(WindowPlugin {
            primary_window: Some(Window {
                title: format!("Project Strike ({})", Versions::CURRENT),
                ..default()
            }),
            ..default()
        }))
        .add_plugins(TestScenePlugin)
        .run()
}
