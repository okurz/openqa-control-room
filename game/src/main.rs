use bevy::prelude::*;
use bevy::window::WindowResolution;
use clap::Parser;
use ocr_game::assets::{Jobs, load_jobs};
use ocr_game::cli::{Args, Config};
use ocr_game::model::{default_player_file, resolve_player};
use ocr_game::state::{UiState, initialize_state};
use ocr_game::ui::{ScreenshotState, drive_screenshot, rebuild_ui, setup_ui_assets, setup_ui_root};
use ocr_game::world::{PlayerState, setup_world, update_player_and_target, update_world_effects};

fn main() {
    let args = Args::parse();
    let player = resolve_player(args.player.as_deref(), &default_player_file());
    let config = Config::from_args(&args, player);
    if let Some(path) = &config.screenshot {
        let _ = std::fs::remove_file(path);
    }
    App::new()
        .add_plugins(DefaultPlugins.set(WindowPlugin {
            primary_window: Some(Window {
                title: "openQA Control Room".to_string(),
                resolution: WindowResolution::new(1280, 800),
                ..default()
            }),
            ..default()
        }))
        .insert_resource(config)
        .insert_resource(Jobs::default())
        .insert_resource(UiState::default())
        .insert_resource(PlayerState::default())
        .insert_resource(ScreenshotState::default())
        .add_systems(
            Startup,
            (
                load_jobs_system,
                setup_ui_assets,
                setup_world,
                setup_ui_root,
            )
                .chain(),
        )
        .add_systems(
            Update,
            (
                update_player_and_target,
                update_world_effects,
                rebuild_ui,
                drive_screenshot,
            )
                .chain(),
        )
        .run();
}

fn load_jobs_system(
    config: Res<Config>,
    mut images: ResMut<Assets<Image>>,
    mut jobs: ResMut<Jobs>,
    mut state: ResMut<UiState>,
) {
    match load_jobs(&config.data_dir, &mut images) {
        Ok(items) => {
            jobs.items = items;
            initialize_state(&config, &jobs, &mut state);
        }
        Err(error) => {
            state.status = format!("Failed to load snapshots: {error}");
            state.dirty = true;
        }
    }
    if config.screenshot_mode() {
        state.status.clear();
        state.dirty = true;
    }
}
