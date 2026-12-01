//! Headless dedicated / PC server (no renderer).
//!
//! `strike-server --smoke` runs a few ticks and exits 0 (used by `just build-server` / CI smoke).

use std::time::Duration;

use strike_game::bevy::app::ScheduleRunnerPlugin;
use strike_game::bevy::diagnostic::FrameCount;
use strike_game::bevy::prelude::*;
use strike_game::{TICK_HZ, Versions};

const SMOKE_TICKS: u32 = 3;

fn main() -> AppExit {
    let smoke = std::env::args().skip(1).any(|a| a == "--smoke");
    println!("strike-server {}", Versions::CURRENT);

    let mut app = App::new();
    app.add_plugins(
        MinimalPlugins.set(ScheduleRunnerPlugin::run_loop(Duration::from_secs_f64(
            1.0 / f64::from(TICK_HZ),
        ))),
    );
    if smoke {
        app.add_systems(Update, exit_after_smoke_ticks);
    }
    let exit = app.run();
    if smoke {
        println!("strike-server smoke: ok ({SMOKE_TICKS} ticks)");
    }
    exit
}

fn exit_after_smoke_ticks(frames: Res<FrameCount>, mut exit: MessageWriter<AppExit>) {
    if frames.0 + 1 >= SMOKE_TICKS {
        exit.write(AppExit::Success);
    }
}
