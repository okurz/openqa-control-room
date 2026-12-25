use bevy::prelude::*;
use bevy::window::{PresentMode, WindowResolution};
use clap::Parser;
use ocr_game::assets::{Jobs, load_jobs_filtered, load_jobs_record};
use ocr_game::audio::{GameAudio, setup_audio, update_audio};
use ocr_game::benchmark::{BenchmarkState, run_benchmark};
use ocr_game::cli::{Args, Config};
use ocr_game::fire::{FireVisual, IdleTracker, update_fire_state};
use ocr_game::model::{default_player_file, resolve_player};
use ocr_game::state::{
    UiState, initialize_state, setup_initial_view, snapshot_load_failure_status, tick_toast,
};
use ocr_game::tasks::{TaskQueue, dispatch_requests, poll_tasks};
use ocr_game::trailer::{
    TrailerState, setup_trailer, trailer_drive, trailer_systems, trailer_ui_zoom,
};
use ocr_game::ui::{
    ScreenshotState, drive_screenshot, handle_action_keys, mark_window_resize_dirty, rebuild_ui,
    scroll_panes, setup_ui_assets, setup_ui_root, update_drag_overlay,
};
use ocr_game::world::{
    PlayerState, setup_world, spawn_outcome_effects, update_burst_particles, update_dust_motes,
    update_machine_lights, update_player_and_target, update_room_lighting, update_world_effects,
    update_world_labels,
};

fn main() {
    let args = Args::parse();
    let player = resolve_player(args.player.as_deref(), &default_player_file());
    let config = Config::from_args(&args, player);
    if let Some(path) = &config.screenshot {
        let _ = std::fs::remove_file(path);
    }
    let mut app = App::new();
    app.add_plugins(DefaultPlugins.set(WindowPlugin {
        primary_window: Some(Window {
            title: "openQA Control Room".to_string(),
            resolution: WindowResolution::new(args.window.0, args.window.1),
            decorations: args.record.is_none() && args.screenshot.is_none(),
            present_mode: if args.benchmark.is_some() || args.record.is_some() {
                PresentMode::AutoNoVsync
            } else {
                PresentMode::AutoVsync
            },
            ..default()
        }),
        ..default()
    }))
    .insert_resource(config)
    .insert_resource(Jobs::default())
    .insert_resource(UiState::default())
    .insert_resource(PlayerState::default())
    .insert_resource(ScreenshotState::default())
    .insert_resource(TaskQueue::default())
    .insert_resource(GameAudio::default())
    .insert_resource(BenchmarkState::default())
    .insert_resource(TrailerState::default())
    .insert_resource(FireVisual::default())
    .insert_resource(IdleTracker::default())
    .add_systems(
        Startup,
        (
            load_jobs_system,
            setup_initial_view_system,
            setup_ui_assets,
            setup_world,
            setup_ui_root,
            setup_audio,
            setup_trailer,
        )
            .chain(),
    )
    .add_systems(
        Update,
        (
            (
                dispatch_requests,
                poll_tasks,
                update_player_and_target,
                trailer_drive,
                handle_action_keys,
                update_audio,
                spawn_outcome_effects,
                update_world_effects,
                update_machine_lights,
                update_dust_motes,
                update_burst_particles,
                update_world_labels,
                scroll_panes,
                update_drag_overlay,
                mark_window_resize_dirty,
                tick_toast,
                load_visible_assets_system,
            )
                .chain(),
            (rebuild_ui, trailer_ui_zoom, run_benchmark, drive_screenshot).chain(),
        )
            .chain(),
    );
    trailer_systems(&mut app);
    app.add_systems(
        Update,
        update_room_lighting
            .after(trailer_drive)
            .before(handle_action_keys),
    );
    app.add_systems(
        Update,
        update_fire_state
            .after(handle_action_keys)
            .before(update_audio)
            .before(update_world_effects),
    );
    app.run();
}

fn setup_initial_view_system(
    config: Res<Config>,
    mut jobs: ResMut<Jobs>,
    mut state: ResMut<UiState>,
    mut images: ResMut<Assets<Image>>,
) {
    if config.screenshot_mode()
        && !matches!(
            config.view,
            ocr_game::cli::ViewKind::Room | ocr_game::cli::ViewKind::Dossier
        )
    {
        let index = config
            .job
            .and_then(|job_id| jobs.index_of_job_id(job_id))
            .unwrap_or(0);
        jobs.ensure_log(index);
    }
    setup_initial_view(&config, &jobs, &mut state);
    jobs.sync_visible_assets(&mut images, &state.overlay);
}

fn load_visible_assets_system(
    mut jobs: ResMut<Jobs>,
    mut images: ResMut<Assets<Image>>,
    state: Res<UiState>,
) {
    if !state.dirty {
        return;
    }
    jobs.sync_visible_assets(&mut images, &state.overlay);
}

fn load_jobs_system(
    config: Res<Config>,
    mut images: ResMut<Assets<Image>>,
    mut jobs: ResMut<Jobs>,
    mut state: ResMut<UiState>,
) {
    let loaded = if config.record_mode() {
        load_jobs_record(&config.data_dir, &mut images)
    } else {
        let filter = if config.screenshot_mode() {
            config.job
        } else {
            None
        };
        load_jobs_filtered(&config.data_dir, &mut images, filter)
    };
    match loaded {
        Ok((loaded_jobs, warnings)) => {
            *jobs = loaded_jobs;
            initialize_state(&config, &jobs, &mut state);
            for warning in warnings {
                state.status.push(' ');
                state.status.push_str(&warning);
            }
        }
        Err(error) => {
            state.status = snapshot_load_failure_status(&config.data_dir, &error.to_string());
            state.dirty = true;
        }
    }
    if config.screenshot_mode() {
        state.status.clear();
        state.dirty = true;
    }
}
