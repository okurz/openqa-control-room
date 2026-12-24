use std::f32::consts::TAU;

use bevy::audio::SpatialListener;
use bevy::core_pipeline::tonemapping::Tonemapping;
use bevy::input::mouse::AccumulatedMouseMotion;
use bevy::light::NotShadowCaster;
use bevy::post_process::bloom::Bloom;
use bevy::post_process::effect_stack::Vignette;
use bevy::prelude::*;
use bevy::window::{CursorGrabMode, CursorOptions, PrimaryWindow};

use crate::assets::Jobs;
use crate::cli::Config;
use crate::fire::{FireVisual, IdleTracker};
use crate::model::{
    MachineOutcome, blocked_by_machine, failing_screenshot_index, layout_positions, machine_label,
    pick_machine,
};
use crate::state::{Overlay, UiState};
use crate::textures::{
    EffectSprite, WorldLook, build_world_look, effect_sprite, monitor_material, tangent_mesh,
};
use crate::ui::UiAssets;

pub const MACHINE_COLUMNS: usize = 5;
pub const MACHINE_SPACING_X: f32 = 3.6;
pub const MACHINE_SPACING_Z: f32 = 4.2;
const CAMERA_HEIGHT: f32 = 1.75;
const MOVE_SPEED: f32 = 4.4;
const MOUSE_SENSITIVITY: f32 = 0.0024;

#[derive(Component)]
pub struct FirstPersonCamera;

#[derive(Resource)]
pub struct PlayerState {
    pub yaw: f32,
    pub pitch: f32,
}

impl Default for PlayerState {
    fn default() -> Self {
        Self {
            yaw: 0.0,
            pitch: -0.06,
        }
    }
}

#[derive(Component)]
pub struct WorldLabel {
    pub job: usize,
    pub test_name: String,
    pub job_id: u64,
    pub applied: MachineOutcome,
}

#[derive(Component)]
pub struct StatusBeacon {
    pub job: usize,
    pub applied: MachineOutcome,
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum ParticleKind {
    Sparkle,
    Flame,
    Ember,
    Smoke,
    FireSmoke,
    Steam,
}

#[derive(Component)]
pub struct FireParticle {
    pub job: usize,
    pub kind: ParticleKind,
    pub base: Vec3,
    pub seed: f32,
    pub speed: f32,
}

#[derive(Component)]
pub struct AlarmBeam {
    pub job: usize,
    pub seed: f32,
}

#[derive(Component)]
pub struct FireLight {
    pub job: usize,
    pub seed: f32,
}

#[derive(Component)]
pub struct AlarmLight {
    pub job: usize,
    pub seed: f32,
}

#[derive(Component)]
pub struct DustMote {
    pub base: Vec3,
    pub seed: f32,
    pub speed: f32,
}

#[derive(Component)]
pub struct BurstParticle {
    pub base: Vec3,
    pub velocity: Vec3,
    pub age: f32,
    pub life: f32,
    pub spin: f32,
}

#[derive(Resource)]
pub struct WorldEffectAssets {
    pub burst_mesh: Handle<Mesh>,
    pub flame_core: Handle<StandardMaterial>,
    pub flame_mid: Handle<StandardMaterial>,
    pub flame_tail: Handle<StandardMaterial>,
    pub steam: Handle<StandardMaterial>,
    pub smoke: Handle<StandardMaterial>,
    pub fire_smoke: Handle<StandardMaterial>,
    pub steam_wisp: Handle<StandardMaterial>,
}

#[derive(Resource, Default)]
pub struct FireIgnition {
    pub levels: Vec<f32>,
}

#[derive(Resource)]
pub struct LightingDimmer {
    pub level: f32,
}

impl Default for LightingDimmer {
    fn default() -> Self {
        Self { level: 1.0 }
    }
}

#[derive(Component)]
pub struct RoomDirectionalLight(pub f32);

#[derive(Component)]
pub struct RoomPointLight(pub f32);

impl FireIgnition {
    pub fn level(&self, job: usize) -> f32 {
        self.levels.get(job).copied().unwrap_or(1.0)
    }
}

#[derive(Resource)]
pub struct BeaconMaterials {
    pub fire: Handle<StandardMaterial>,
    pub alarm: Handle<StandardMaterial>,
    pub smoke: Handle<StandardMaterial>,
    pub safe: Handle<StandardMaterial>,
    pub dark: Handle<StandardMaterial>,
}

impl BeaconMaterials {
    pub fn handle(&self, outcome: MachineOutcome) -> Handle<StandardMaterial> {
        match outcome {
            MachineOutcome::Fire => self.fire.clone(),
            MachineOutcome::Alarm => self.alarm.clone(),
            MachineOutcome::Smoke => self.smoke.clone(),
            MachineOutcome::Safe => self.safe.clone(),
        }
    }
}

pub fn machine_positions(jobs: &Jobs) -> Vec<[f32; 3]> {
    layout_positions(
        jobs.len(),
        MACHINE_COLUMNS,
        MACHINE_SPACING_X,
        MACHINE_SPACING_Z,
    )
}

pub fn setup_world(
    mut commands: Commands,
    mut meshes: ResMut<Assets<Mesh>>,
    mut materials: ResMut<Assets<StandardMaterial>>,
    mut images: ResMut<Assets<Image>>,
    jobs: Res<Jobs>,
    config: Res<Config>,
    ui_assets: Res<UiAssets>,
) {
    let look = build_world_look(&mut images, &mut materials);
    commands.insert_resource(BeaconMaterials {
        fire: materials.add(StandardMaterial {
            base_color: Color::srgb(0.22, 0.07, 0.015),
            emissive: LinearRgba::rgb(16.0, 4.0, 0.25),
            ..default()
        }),
        alarm: materials.add(StandardMaterial {
            base_color: Color::srgb(0.35, 0.02, 0.02),
            emissive: LinearRgba::rgb(40.0, 0.8, 0.6),
            ..default()
        }),
        smoke: materials.add(StandardMaterial {
            base_color: Color::srgb(0.09, 0.1, 0.115),
            emissive: LinearRgba::rgb(0.5, 0.52, 0.58),
            ..default()
        }),
        safe: materials.add(StandardMaterial {
            base_color: Color::srgb(0.02, 0.3, 0.14),
            emissive: LinearRgba::rgb(0.25, 6.5, 1.5),
            ..default()
        }),
        dark: materials.add(StandardMaterial {
            base_color: Color::srgb(0.015, 0.018, 0.024),
            perceptual_roughness: 0.85,
            ..default()
        }),
    });

    let flame_texture = effect_sprite(&mut images, EffectSprite::Flame);
    let smoke_texture = effect_sprite(&mut images, EffectSprite::Smoke);
    let flame_material = |color: Color| StandardMaterial {
        base_color: color,
        base_color_texture: Some(flame_texture.clone()),
        alpha_mode: AlphaMode::Add,
        unlit: true,
        ..default()
    };
    let flame_core = materials.add(flame_material(Color::linear_rgb(6.0, 4.8, 3.0)));
    let flame_mid = materials.add(flame_material(Color::linear_rgb(4.8, 1.9, 0.42)));
    let flame_tail = materials.add(flame_material(Color::linear_rgb(2.0, 0.25, 0.03)));
    let sparkle_a = materials.add(StandardMaterial {
        base_color: Color::BLACK,
        emissive: LinearRgba::rgb(48.0, 12.0, 0.6),
        ..default()
    });
    let sparkle_b = materials.add(StandardMaterial {
        base_color: Color::BLACK,
        emissive: LinearRgba::rgb(28.0, 3.0, 0.2),
        ..default()
    });
    let ember_material = materials.add(StandardMaterial {
        base_color: Color::BLACK,
        emissive: LinearRgba::rgb(70.0, 24.0, 1.5),
        ..default()
    });
    let sprite_material = |color: Color| StandardMaterial {
        base_color: color,
        base_color_texture: Some(smoke_texture.clone()),
        alpha_mode: AlphaMode::Blend,
        unlit: true,
        ..default()
    };
    let smoke = materials.add(sprite_material(Color::srgba(0.11, 0.115, 0.13, 0.85)));
    let fire_smoke = materials.add(sprite_material(Color::srgba(0.075, 0.08, 0.09, 0.38)));
    let steam_wisp = materials.add(sprite_material(Color::srgba(0.82, 0.9, 0.98, 0.34)));
    let steam = materials.add(sprite_material(Color::srgba(0.8, 0.88, 0.95, 0.4)));
    let dust = materials.add(StandardMaterial {
        base_color: Color::srgba(0.72, 0.86, 1.0, 0.32),
        alpha_mode: AlphaMode::Blend,
        unlit: true,
        ..default()
    });
    let shaft = materials.add(StandardMaterial {
        base_color: Color::srgba(0.42, 0.66, 0.95, 0.026),
        alpha_mode: AlphaMode::Add,
        unlit: true,
        ..default()
    });
    let alarm_material = materials.add(StandardMaterial {
        base_color: Color::srgba(0.55, 0.03, 0.015, 0.38),
        emissive: LinearRgba::rgb(70.0, 2.0, 0.8),
        alpha_mode: AlphaMode::Blend,
        unlit: true,
        ..default()
    });

    commands.spawn((
        RoomDirectionalLight(4200.0),
        DirectionalLight {
            color: Color::srgb(0.65, 0.78, 1.0),
            illuminance: 4200.0,
            shadow_maps_enabled: true,
            ..default()
        },
        Transform::from_xyz(-6.0, 12.0, 8.0).looking_at(Vec3::new(0.0, 0.0, 0.0), Vec3::Y),
    ));

    for (index, z) in [-8.0f32, -1.0, 6.0, 12.0].iter().enumerate() {
        let color = if index % 2 == 0 {
            Color::srgb(0.55, 0.74, 1.0)
        } else {
            Color::srgb(1.0, 0.72, 0.48)
        };
        commands.spawn((
            RoomPointLight(2_400_000.0),
            PointLight {
                color,
                intensity: 2_400_000.0,
                range: 16.0,
                shadow_maps_enabled: false,
                ..default()
            },
            Transform::from_xyz(if index % 2 == 0 { -2.0 } else { 2.0 }, 5.2, *z),
        ));
    }

    spawn_room(&mut commands, &mut meshes, &look);

    let positions = machine_positions(&jobs);
    let sparkle_mesh = meshes.add(Sphere::new(0.14).mesh().uv(10, 6));
    let ember_mesh = meshes.add(Sphere::new(0.022).mesh().uv(6, 4));
    let billboard_mesh = meshes.add(Rectangle::new(1.0, 1.0));
    let burst_mesh = billboard_mesh.clone();
    let dust_mesh = meshes.add(Sphere::new(0.016).mesh().uv(4, 3));

    let mesh_base = tangent_mesh(&mut meshes, Cuboid::new(1.7, 0.5, 1.3).into());
    let mesh_body = tangent_mesh(&mut meshes, Cuboid::new(1.5, 1.45, 1.0).into());
    let mesh_accent = tangent_mesh(&mut meshes, Cuboid::new(1.54, 0.18, 1.04).into());
    let mesh_bezel = tangent_mesh(&mut meshes, Cuboid::new(1.4, 0.96, 0.1).into());
    let mesh_screen = tangent_mesh(&mut meshes, Rectangle::new(1.24, 0.78).into());
    let mesh_scanline = meshes.add(Rectangle::new(1.24, 0.78));
    let mesh_vent = tangent_mesh(&mut meshes, Cylinder::new(0.1, 0.5).into());
    let mesh_neck = tangent_mesh(&mut meshes, Cylinder::new(0.12, 0.36).into());
    let mesh_cap = tangent_mesh(&mut meshes, Cuboid::new(0.5, 0.12, 0.3).into());
    let mesh_beacon = meshes.add(Sphere::new(0.13).mesh().uv(12, 8));
    let mesh_hazard = meshes.add(Cuboid::new(1.72, 0.11, 0.04));
    let mesh_beam = meshes.add(Cuboid::new(3.2, 0.075, 0.28));
    let mesh_shaft = meshes.add(Cuboid::new(1.0, 8.4, 4.6));
    let mesh_side_vent = tangent_mesh(&mut meshes, Cuboid::new(0.18, 0.7, 0.55).into());

    for (index, job) in jobs.items.iter().enumerate() {
        let Some(position) = positions.get(index).copied() else {
            continue;
        };
        let snapshot = &job.snapshot;
        let shot_index = failing_screenshot_index(snapshot);
        let monitor_texture = shot_index
            .and_then(|shot| job.screenshots.get(shot))
            .map(|image| image.handle.clone());
        let monitor = materials.add(monitor_material(monitor_texture));
        let body = look.machine_bodies[index % look.machine_bodies.len()].clone();

        let base = Vec3::new(position[0], 0.0, position[2]);
        commands
            .spawn((Transform::from_translation(base), Visibility::default()))
            .with_children(|parent| {
                parent.spawn((
                    Mesh3d(mesh_base.clone()),
                    MeshMaterial3d(look.machine_dark.clone()),
                    Transform::from_xyz(0.0, 0.25, 0.0),
                ));
                parent.spawn((
                    Mesh3d(mesh_body.clone()),
                    MeshMaterial3d(body.clone()),
                    Transform::from_xyz(0.0, 1.2, 0.0),
                ));
                parent.spawn((
                    Mesh3d(mesh_accent.clone()),
                    MeshMaterial3d(look.machine_bodies[(index + 1) % 3].clone()),
                    Transform::from_xyz(0.0, 1.78, 0.0),
                ));
                parent.spawn((
                    Mesh3d(mesh_hazard.clone()),
                    MeshMaterial3d(look.hazard.clone()),
                    Transform::from_xyz(0.0, 0.53, 0.66),
                ));
                parent.spawn((
                    Mesh3d(mesh_bezel.clone()),
                    MeshMaterial3d(look.bezel.clone()),
                    Transform::from_xyz(0.0, 1.95, 0.53),
                ));
                parent.spawn((
                    Mesh3d(mesh_screen.clone()),
                    MeshMaterial3d(monitor.clone()),
                    Transform::from_xyz(0.0, 1.95, 0.59),
                ));
                parent.spawn((
                    Mesh3d(mesh_scanline.clone()),
                    MeshMaterial3d(look.monitor_scanlines.clone()),
                    Transform::from_xyz(0.0, 1.95, 0.615),
                ));
                parent.spawn((
                    Mesh3d(mesh_vent.clone()),
                    MeshMaterial3d(look.machine_dark.clone()),
                    Transform::from_xyz(-0.68, 1.5, -0.42),
                ));
                if index % 2 == 0 {
                    parent.spawn((
                        Mesh3d(mesh_side_vent.clone()),
                        MeshMaterial3d(look.machine_dark.clone()),
                        Transform::from_xyz(0.84, 1.12, 0.0),
                    ));
                }
                parent.spawn((
                    Mesh3d(mesh_neck.clone()),
                    MeshMaterial3d(body.clone()),
                    Transform::from_xyz(0.0, 2.62, 0.2),
                ));
                parent.spawn((
                    Mesh3d(mesh_cap.clone()),
                    MeshMaterial3d(look.machine_dark.clone()),
                    Transform::from_xyz(0.0, 2.94, 0.2),
                ));
                parent.spawn((
                    StatusBeacon {
                        job: index,
                        applied: MachineOutcome::Fire,
                    },
                    Mesh3d(mesh_beacon.clone()),
                    MeshMaterial3d(look.machine_dark.clone()),
                    Transform::from_xyz(0.55, 2.7, 0.25),
                ));
            });

        let seed = index as f32 * 1.37;
        for particle in 0..16 {
            let local_seed = seed + particle as f32 * 0.613;
            let x = ((particle * 7) % 11) as f32 / 10.0 - 0.5;
            let z = ((particle * 5) % 9) as f32 / 10.0 - 0.45;
            let base_pos = Vec3::new(position[0] + x * 0.55, 2.55, position[2] + 0.1 + z * 0.4);
            let material = if particle % 3 == 0 {
                sparkle_b.clone()
            } else {
                sparkle_a.clone()
            };
            commands.spawn((
                FireParticle {
                    job: index,
                    kind: ParticleKind::Sparkle,
                    base: base_pos,
                    seed: local_seed,
                    speed: 0.65 + (particle % 4) as f32 * 0.08,
                },
                Mesh3d(sparkle_mesh.clone()),
                MeshMaterial3d(material),
                Transform::from_translation(base_pos),
                Visibility::Hidden,
            ));
        }
        commands.spawn((
            FireLight { job: index, seed },
            PointLight {
                color: Color::srgb(1.0, 0.43, 0.14),
                intensity: 140_000.0,
                range: 7.5,
                shadow_maps_enabled: false,
                ..default()
            },
            Transform::from_xyz(position[0], 2.65, position[2] + 0.15),
        ));

        for particle in 0..16 {
            let local_seed = seed + particle as f32 * 0.618;
            let x = ((particle * 7) % 13) as f32 / 12.0 - 0.5;
            let z = ((particle * 5) % 9) as f32 / 8.0 - 0.5;
            let base_pos = Vec3::new(
                position[0] + x * 0.62,
                2.48 + (particle % 3) as f32 * 0.04,
                position[2] + 0.15 + z * 0.36,
            );
            commands.spawn((
                FireParticle {
                    job: index,
                    kind: ParticleKind::Flame,
                    base: base_pos,
                    seed: local_seed,
                    speed: 0.42 + (particle % 5) as f32 * 0.045,
                },
                Mesh3d(billboard_mesh.clone()),
                MeshMaterial3d(flame_mid.clone()),
                Transform::from_translation(base_pos),
                Visibility::Hidden,
                NotShadowCaster,
            ));
        }
        for particle in 0..4 {
            let local_seed = seed + particle as f32 * 1.17;
            let x = ((particle * 5) % 9) as f32 / 8.0 - 0.5;
            let z = ((particle * 3) % 7) as f32 / 6.0 - 0.5;
            let base_pos = Vec3::new(position[0] + x * 0.42, 2.62, position[2] + 0.15 + z * 0.28);
            commands.spawn((
                FireParticle {
                    job: index,
                    kind: ParticleKind::Ember,
                    base: base_pos,
                    seed: local_seed,
                    speed: 0.45 + (particle % 3) as f32 * 0.1,
                },
                Mesh3d(ember_mesh.clone()),
                MeshMaterial3d(ember_material.clone()),
                Transform::from_translation(base_pos),
                Visibility::Hidden,
                NotShadowCaster,
            ));
        }
        for particle in 0..8 {
            let local_seed = seed + particle as f32 * 0.87;
            let x = ((particle * 5) % 13) as f32 / 12.0 - 0.5;
            let z = ((particle * 3) % 7) as f32 / 7.0 - 0.5;
            let base_pos = Vec3::new(position[0] + x * 0.65, 2.4, position[2] + 0.15 + z * 0.45);
            commands.spawn((
                FireParticle {
                    job: index,
                    kind: ParticleKind::Smoke,
                    base: base_pos,
                    seed: local_seed,
                    speed: 0.24 + (particle % 3) as f32 * 0.045,
                },
                Mesh3d(billboard_mesh.clone()),
                MeshMaterial3d(smoke.clone()),
                Transform::from_translation(base_pos),
                Visibility::Hidden,
                NotShadowCaster,
            ));
        }
        for particle in 0..4 {
            let local_seed = seed + particle as f32 * 1.37;
            let x = ((particle * 5) % 9) as f32 / 8.0 - 0.5;
            let z = ((particle * 3) % 7) as f32 / 6.0 - 0.5;
            let base_pos = Vec3::new(
                position[0] + x * 0.36,
                3.22 + (particle % 2) as f32 * 0.12,
                position[2] + 0.15 + z * 0.24,
            );
            commands.spawn((
                FireParticle {
                    job: index,
                    kind: ParticleKind::FireSmoke,
                    base: base_pos,
                    seed: local_seed,
                    speed: 0.16 + (particle % 3) as f32 * 0.03,
                },
                Mesh3d(billboard_mesh.clone()),
                MeshMaterial3d(fire_smoke.clone()),
                Transform::from_translation(base_pos),
                Visibility::Hidden,
                NotShadowCaster,
            ));
        }
        for particle in 0..5 {
            let local_seed = seed + particle as f32 * 1.57;
            let x = ((particle * 3) % 9) as f32 / 8.0 - 0.5;
            let z = ((particle * 5) % 7) as f32 / 6.0 - 0.5;
            let base_pos = Vec3::new(position[0] + x * 0.5, 2.45, position[2] + 0.15 + z * 0.32);
            commands.spawn((
                FireParticle {
                    job: index,
                    kind: ParticleKind::Steam,
                    base: base_pos,
                    seed: local_seed,
                    speed: 0.26 + (particle % 3) as f32 * 0.04,
                },
                Mesh3d(billboard_mesh.clone()),
                MeshMaterial3d(steam_wisp.clone()),
                Transform::from_translation(base_pos),
                Visibility::Hidden,
                NotShadowCaster,
            ));
        }

        commands
            .spawn((
                AlarmBeam {
                    job: index,
                    seed: index as f32 * 0.7,
                },
                Transform::from_xyz(position[0] + 0.55, 2.82, position[2] + 0.25),
                Visibility::Hidden,
            ))
            .with_children(|beam| {
                beam.spawn((
                    Mesh3d(mesh_beam.clone()),
                    MeshMaterial3d(alarm_material.clone()),
                    Transform::from_xyz(1.6, 0.0, 0.0),
                    NotShadowCaster,
                ));
                beam.spawn((
                    AlarmLight {
                        job: index,
                        seed: index as f32 * 0.9,
                    },
                    PointLight {
                        color: Color::srgb(1.0, 0.12, 0.08),
                        intensity: 0.0,
                        range: 9.0,
                        shadow_maps_enabled: false,
                        ..default()
                    },
                    Transform::from_xyz(1.5, -0.25, 0.0),
                ));
            });
    }

    for (x, z, rot, tilt) in [
        (-8.2f32, -6.0f32, 0.28f32, 0.16f32),
        (6.8f32, 4.0f32, -0.22f32, 0.12f32),
        (-3.4f32, 12.0f32, 0.16f32, -0.14f32),
        (8.8f32, -10.5f32, -0.3f32, 0.1f32),
        (0.4f32, -1.5f32, 0.04f32, 0.04f32),
    ]
    .into_iter()
    {
        commands.spawn((
            Mesh3d(mesh_shaft.clone()),
            MeshMaterial3d(shaft.clone()),
            Transform::from_xyz(x, 4.0, z).with_rotation(Quat::from_euler(
                EulerRot::ZXY,
                rot,
                tilt,
                0.0,
            )),
            NotShadowCaster,
        ));
    }

    let mut seed = 0x51a7_9e11_u32;
    let mut next = || {
        seed = seed.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
        (seed >> 8) as f32 / 16_777_215.0
    };
    for _ in 0..84 {
        let base = Vec3::new(
            -11.5 + next() * 23.0,
            0.55 + next() * 5.0,
            -15.0 + next() * 35.0,
        );
        commands.spawn((
            DustMote {
                base,
                seed: next() * TAU,
                speed: 0.35 + next() * 0.55,
            },
            Mesh3d(dust_mesh.clone()),
            MeshMaterial3d(dust.clone()),
            Transform::from_translation(base),
            NotShadowCaster,
        ));
    }

    commands.insert_resource(WorldEffectAssets {
        burst_mesh,
        flame_core,
        flame_mid,
        flame_tail,
        steam,
        smoke,
        fire_smoke,
        steam_wisp,
    });
    commands.insert_resource(FireIgnition::default());
    commands.insert_resource(LightingDimmer::default());
    commands.insert_resource(FireVisual::for_config(&config, jobs.len()));
    commands.insert_resource(IdleTracker::default());

    commands
        .spawn((
            WorldLabelRoot,
            GlobalZIndex(0),
            Node {
                position_type: PositionType::Absolute,
                left: px(0),
                top: px(0),
                width: percent(100),
                height: percent(100),
                ..default()
            },
            Pickable::IGNORE,
        ))
        .with_children(|root| {
            for (index, job) in jobs.items.iter().enumerate() {
                let snapshot = &job.snapshot;
                let test_name = snapshot
                    .test
                    .clone()
                    .unwrap_or_else(|| snapshot.name.clone());
                root.spawn((
                    WorldLabel {
                        job: index,
                        test_name: test_name.clone(),
                        job_id: snapshot.job_id,
                        applied: MachineOutcome::Fire,
                    },
                    Node {
                        position_type: PositionType::Absolute,
                        left: px(0),
                        top: px(0),
                        padding: px(5).all(),
                        border: px(1).all(),
                        border_radius: BorderRadius::all(px(4)),
                        width: px(100),
                        height: px(30),
                        ..default()
                    },
                    BackgroundColor(Color::srgba(0.02, 0.03, 0.045, 0.78)),
                    BorderColor::all(outcome_color(MachineOutcome::Fire)),
                    Text::new(machine_label(
                        &test_name,
                        snapshot.job_id,
                        MachineOutcome::Fire,
                    )),
                    TextFont {
                        font: ui_assets.font.clone().into(),
                        font_size: FontSize::Px(12.5),
                        ..default()
                    },
                    TextColor(outcome_color(MachineOutcome::Fire)),
                    TextLayout::justify(Justify::Center),
                    Pickable::IGNORE,
                ));
            }
        });

    commands.spawn((
        FirstPersonCamera,
        SpatialListener::default(),
        Camera3d::default(),
        Camera {
            clear_color: ClearColorConfig::Custom(Color::srgb(0.008, 0.012, 0.021)),
            ..default()
        },
        Projection::Perspective(PerspectiveProjection {
            fov: 68.0_f32.to_radians(),
            near: 0.08,
            far: 120.0,
            ..default()
        }),
        Transform::from_xyz(0.0, CAMERA_HEIGHT, 16.5)
            .looking_at(Vec3::new(0.0, 1.65, 0.0), Vec3::Y),
        AmbientLight {
            color: Color::srgb(0.55, 0.65, 0.85),
            brightness: 260.0,
            ..default()
        },
        Tonemapping::TonyMcMapface,
        Bloom {
            intensity: 0.2,
            low_frequency_boost: 0.55,
            ..Bloom::NATURAL
        },
        Vignette {
            intensity: 0.32,
            radius: 0.72,
            smoothness: 5.0,
            ..default()
        },
        DistanceFog {
            color: Color::srgb(0.015, 0.023, 0.038),
            falloff: FogFalloff::Linear {
                start: 9.5,
                end: 36.0,
            },
            ..default()
        },
    ));
}

fn spawn_room(commands: &mut Commands, meshes: &mut Assets<Mesh>, look: &WorldLook) {
    let floor_mesh = tangent_mesh(meshes, Plane3d::default().mesh().size(28.0, 42.0).into());
    let wall_long = tangent_mesh(meshes, Cuboid::new(28.0, 6.5, 0.4).into());
    let wall_side = tangent_mesh(meshes, Cuboid::new(0.4, 6.5, 42.0).into());
    let ceiling = tangent_mesh(meshes, Cuboid::new(28.0, 0.3, 42.0).into());
    let pillar_mesh = tangent_mesh(meshes, Cuboid::new(0.55, 6.3, 0.55).into());
    let ceiling_rib = tangent_mesh(meshes, Cuboid::new(27.2, 0.05, 0.28).into());
    let hazard_mesh = meshes.add(Cuboid::new(0.18, 0.018, 3.24));
    let floor_strip = meshes.add(Cuboid::new(0.06, 0.015, 38.0));
    let warm_strip = meshes.add(Cuboid::new(10.0, 0.05, 0.16));
    let warm_floor = meshes.add(Cuboid::new(0.04, 0.02, 3.2));

    commands.spawn((
        Mesh3d(floor_mesh),
        MeshMaterial3d(look.floor.clone()),
        Transform::from_xyz(0.0, 0.0, 2.0),
    ));
    commands.spawn((
        Mesh3d(ceiling),
        MeshMaterial3d(look.wall.clone()),
        Transform::from_xyz(0.0, 6.3, 2.0),
    ));
    for (mesh, x, z, rot) in [
        (wall_long.clone(), 0.0, -19.0, 0.0),
        (wall_long.clone(), 0.0, 23.0, 0.0),
        (wall_side.clone(), -14.0, 2.0, 0.0),
        (wall_side.clone(), 14.0, 2.0, 0.0),
    ] {
        commands.spawn((
            Mesh3d(mesh),
            MeshMaterial3d(look.wall.clone()),
            Transform::from_xyz(x, 3.25, z).with_rotation(Quat::from_rotation_y(rot)),
        ));
    }
    for x in [-14.0f32, 14.0] {
        for z in [-14.0f32, -7.0, 0.0, 7.0, 14.0, 21.0] {
            commands.spawn((
                Mesh3d(pillar_mesh.clone()),
                MeshMaterial3d(look.pillar.clone()),
                Transform::from_xyz(x + if x > 0.0 { -0.5 } else { 0.5 }, 3.15, z),
            ));
        }
    }
    for x in [-7.2f32, -3.6, 0.0, 3.6, 7.2] {
        commands.spawn((
            Mesh3d(floor_strip.clone()),
            MeshMaterial3d(look.strip.clone()),
            Transform::from_xyz(x + 1.8, 0.012, 2.0),
        ));
    }
    for z in [-15.0f32, -10.5, -6.3, -2.1, 2.1, 6.3, 10.5, 15.0, 21.0] {
        commands.spawn((
            Mesh3d(ceiling_rib.clone()),
            MeshMaterial3d(look.pillar.clone()),
            Transform::from_xyz(0.0, 4.8, z),
        ));
    }
    for z in [-14.0f32, -7.0, 0.0, 7.0, 14.0] {
        commands.spawn((
            Mesh3d(warm_strip.clone()),
            MeshMaterial3d(look.warm_strip.clone()),
            Transform::from_xyz(0.0, 5.95, z),
        ));
    }
    for z in [-12.6f32, -8.4, -4.2, 0.0, 4.2, 8.4, 12.6, 16.8] {
        for x in [-9.6f32, 9.6] {
            commands.spawn((
                Mesh3d(warm_floor.clone()),
                MeshMaterial3d(look.warm_strip.clone()),
                Transform::from_xyz(x, 0.02, z),
            ));
            commands.spawn((
                Mesh3d(hazard_mesh.clone()),
                MeshMaterial3d(look.hazard.clone()),
                Transform::from_xyz(x + if x > 0.0 { 0.45 } else { -0.45 }, 0.019, z),
            ));
        }
    }
    for x in [-11.6f32, 11.6] {
        for z in [-12.6f32, -8.4, -4.2, 0.0, 4.2, 8.4, 12.6, 16.8] {
            commands.spawn((
                Mesh3d(hazard_mesh.clone()),
                MeshMaterial3d(look.hazard.clone()),
                Transform::from_xyz(x, 0.019, z),
            ));
        }
    }
}

#[allow(clippy::too_many_arguments)]
pub fn update_player_and_target(
    time: Res<Time>,
    keys: Res<ButtonInput<KeyCode>>,
    mouse: Res<AccumulatedMouseMotion>,
    mouse_buttons: Res<ButtonInput<MouseButton>>,
    mut cursor_query: Query<&mut CursorOptions, With<PrimaryWindow>>,
    mut player: ResMut<PlayerState>,
    mut camera_query: Query<&mut Transform, With<FirstPersonCamera>>,
    jobs: Res<Jobs>,
    config: Res<Config>,
    mut state: ResMut<UiState>,
) {
    let Ok(mut cursor) = cursor_query.single_mut() else {
        return;
    };
    let overlay_open = !matches!(state.overlay, Overlay::None);
    if !config.interactive || overlay_open {
        cursor.visible = true;
        cursor.grab_mode = CursorGrabMode::None;
    }

    if matches!(state.overlay, Overlay::None)
        && config.interactive
        && mouse_buttons.just_pressed(MouseButton::Left)
    {
        cursor.visible = false;
        cursor.grab_mode = CursorGrabMode::Locked;
    }
    if keys.just_pressed(KeyCode::Escape) {
        cursor.visible = true;
        cursor.grab_mode = CursorGrabMode::None;
    }

    let grabbed = cursor.grab_mode != CursorGrabMode::None;
    if grabbed && matches!(state.overlay, Overlay::None) {
        let delta = mouse.delta;
        player.yaw -= delta.x * MOUSE_SENSITIVITY;
        player.pitch = (player.pitch - delta.y * MOUSE_SENSITIVITY).clamp(-1.25, 1.25);
    }

    let Ok(mut camera) = camera_query.single_mut() else {
        return;
    };
    let mut position = camera.translation;
    if grabbed && matches!(state.overlay, Overlay::None) && config.interactive {
        let mut input = Vec3::ZERO;
        let forward = Vec3::new(-player.yaw.sin(), 0.0, -player.yaw.cos());
        let right = Vec3::new(player.yaw.cos(), 0.0, -player.yaw.sin());
        if keys.any_pressed([KeyCode::KeyW, KeyCode::ArrowUp]) {
            input += forward;
        }
        if keys.any_pressed([KeyCode::KeyS, KeyCode::ArrowDown]) {
            input -= forward;
        }
        if keys.any_pressed([KeyCode::KeyD, KeyCode::ArrowRight]) {
            input += right;
        }
        if keys.any_pressed([KeyCode::KeyA, KeyCode::ArrowLeft]) {
            input -= right;
        }
        if input.length_squared() > 0.0 {
            let direction = input.normalize();
            let step = direction * MOVE_SPEED * time.delta_secs();
            let positions = machine_positions(&jobs);
            let mut next_x = (position.x + step.x).clamp(-11.2, 11.2);
            let mut next_z = (position.z + step.z).clamp(-14.6, 19.6);
            if blocked_by_machine([next_x, position.z], &positions, 0.48) {
                next_x = position.x;
            }
            if blocked_by_machine([next_x, next_z], &positions, 0.48) {
                next_z = position.z;
            }
            position.x = next_x;
            position.z = next_z;
        }
    }
    position.y = CAMERA_HEIGHT;
    camera.translation = position;
    camera.rotation = Quat::from_euler(EulerRot::YXZ, player.yaw, player.pitch, 0.0);

    if matches!(state.overlay, Overlay::None) {
        let forward = camera.rotation * Vec3::NEG_Z;
        let positions = machine_positions(&jobs);
        let target = pick_machine(
            [position.x, position.y, position.z],
            [forward.x, forward.y, forward.z],
            &positions,
            6.5,
        );
        if state.target_job != target {
            state.target_job = target;
            state.dirty = true;
        }
    } else if state.target_job.is_some() {
        state.target_job = None;
        state.dirty = true;
    }
}

type EffectCameraQuery<'w, 's> = Query<
    'w,
    's,
    &'static Transform,
    (
        With<FirstPersonCamera>,
        Without<FireParticle>,
        Without<AlarmBeam>,
    ),
>;

type EffectParticleQuery<'w, 's> = Query<
    'w,
    's,
    (
        &'static FireParticle,
        &'static mut Transform,
        &'static mut Visibility,
        &'static mut MeshMaterial3d<StandardMaterial>,
    ),
    (Without<AlarmBeam>, Without<StatusBeacon>),
>;

type EffectBeamQuery<'w, 's> = Query<
    'w,
    's,
    (
        &'static AlarmBeam,
        &'static mut Transform,
        &'static mut Visibility,
    ),
    (Without<FireParticle>, Without<FirstPersonCamera>),
>;

#[allow(clippy::too_many_arguments)]
pub fn update_world_effects(
    time: Res<Time>,
    state: Res<UiState>,
    beacons: Res<BeaconMaterials>,
    effects: Res<WorldEffectAssets>,
    ignition: Res<FireIgnition>,
    fire: Res<FireVisual>,
    camera_query: EffectCameraQuery,
    mut particles: EffectParticleQuery,
    mut beams: EffectBeamQuery,
    mut beacon_query: Query<
        (&mut StatusBeacon, &mut MeshMaterial3d<StandardMaterial>),
        Without<FireParticle>,
    >,
) {
    let elapsed = time.elapsed_secs();
    let camera_rotation = camera_query
        .single()
        .map(|transform| transform.rotation)
        .unwrap_or(Quat::IDENTITY);
    for (particle, mut transform, mut visibility, mut material) in &mut particles {
        let outcome = state
            .outcomes
            .get(particle.job)
            .copied()
            .unwrap_or(MachineOutcome::Fire);
        let ignite = ignition.level(particle.job);
        let flame = fire.level(particle.job);
        let sparkle_factor = (1.0 - flame).clamp(0.0, 1.0);
        let active = match particle.kind {
            ParticleKind::Sparkle => {
                outcome == MachineOutcome::Fire && ignite > 0.02 && sparkle_factor > 0.02
            }
            ParticleKind::Flame | ParticleKind::Ember | ParticleKind::FireSmoke => {
                outcome == MachineOutcome::Fire && ignite > 0.02 && flame > 0.02
            }
            ParticleKind::Smoke => outcome == MachineOutcome::Smoke,
            ParticleKind::Steam => outcome == MachineOutcome::Safe,
        };
        *visibility = if active {
            Visibility::Visible
        } else {
            Visibility::Hidden
        };
        if !active {
            continue;
        }
        let cycle = (elapsed * particle.speed + particle.seed).rem_euclid(1.0);
        match particle.kind {
            ParticleKind::Sparkle => {
                let rise = 2.1;
                let spread = 0.28;
                let scale_base = 0.14 + cycle * 0.35;
                let fade = (1.0 - cycle).powf(0.7);
                let sway_x = (elapsed * 2.1 + particle.seed * 7.0).sin() * spread * (0.3 + cycle);
                let sway_z = (elapsed * 1.7 + particle.seed * 5.0).cos() * spread * (0.3 + cycle);
                transform.translation = particle.base + Vec3::new(sway_x, cycle * rise, sway_z);
                let scale = (scale_base * fade.max(0.05) * ignite * sparkle_factor).max(0.05);
                transform.scale = Vec3::splat(scale);
            }
            ParticleKind::Flame => {
                let rise = 1.5;
                let sway = 0.12 * cycle;
                let x = particle.base.x + (elapsed * 3.3 + particle.seed * 9.0).sin() * sway;
                let z = particle.base.z + (elapsed * 2.7 + particle.seed * 7.0).cos() * sway * 0.65;
                let y = particle.base.y + cycle * rise * (0.55 + 0.45 * ignite);
                let flicker = 0.86
                    + 0.14 * (elapsed * 17.0 + particle.seed * 23.0).sin()
                    + 0.08 * (elapsed * 29.0 + particle.seed * 11.0).cos();
                let width = (0.5 * (1.0 - cycle * 0.55) * (0.55 + 0.45 * ignite) * flicker * flame)
                    .max(0.05);
                let height = (0.92
                    * (1.0 - cycle * 0.35)
                    * (0.45 + 0.55 * ignite)
                    * (0.9 + 0.1 * flicker)
                    * flame)
                    .max(0.06);
                transform.translation = Vec3::new(x, y, z);
                transform.rotation = camera_rotation;
                transform.scale = Vec3::new(width, height, 1.0);
                let handle = if cycle < 0.28 {
                    &effects.flame_core
                } else if cycle < 0.66 {
                    &effects.flame_mid
                } else {
                    &effects.flame_tail
                };
                if material.0 != *handle {
                    material.0 = handle.clone();
                }
            }
            ParticleKind::Ember => {
                let rise = 3.3;
                let spread = 0.36;
                let x = particle.base.x
                    + (elapsed * 1.9 + particle.seed * 7.0).sin() * spread * (0.25 + cycle);
                let z = particle.base.z
                    + (elapsed * 1.4 + particle.seed * 5.0).cos() * spread * (0.25 + cycle);
                transform.translation = Vec3::new(x, particle.base.y + cycle * rise, z);
                transform.rotation = camera_rotation;
                let shimmer = 0.75 + 0.25 * (elapsed * 13.0 + particle.seed * 17.0).sin().abs();
                let size = (0.85 - cycle * 0.45) * (0.4 + 0.6 * ignite) * shimmer * flame;
                transform.scale = Vec3::splat(size.max(0.05));
            }
            ParticleKind::Smoke => {
                let rise = 3.0;
                let scale = 0.7 + cycle * 1.5;
                let x = particle.base.x
                    + (elapsed * 0.9 + particle.seed * 4.0).sin() * 0.35 * (0.2 + cycle);
                let z = particle.base.z
                    + (elapsed * 0.8 + particle.seed * 3.0).cos() * 0.28 * (0.2 + cycle);
                transform.translation = Vec3::new(x, particle.base.y + cycle * rise, z);
                transform.rotation = camera_rotation;
                transform.scale = Vec3::new(scale * 1.1, scale, 1.0);
            }
            ParticleKind::FireSmoke => {
                let rise = 2.1;
                let scale = (0.35 + cycle * 0.75) * flame;
                let x = particle.base.x
                    + (elapsed * 1.1 + particle.seed * 5.0).sin() * 0.24 * (0.2 + cycle);
                let z = particle.base.z
                    + (elapsed * 0.9 + particle.seed * 4.0).cos() * 0.2 * (0.2 + cycle);
                transform.translation = Vec3::new(x, particle.base.y + cycle * rise, z);
                transform.rotation = camera_rotation;
                transform.scale = Vec3::new(scale, scale * 1.15, 1.0);
            }
            ParticleKind::Steam => {
                let rise = 2.2;
                let scale = 0.4 + cycle * 0.8;
                let x = particle.base.x
                    + (elapsed * 1.0 + particle.seed * 6.0).sin() * 0.22 * (0.2 + cycle);
                let z = particle.base.z
                    + (elapsed * 0.85 + particle.seed * 4.0).cos() * 0.18 * (0.2 + cycle);
                transform.translation = Vec3::new(x, particle.base.y + cycle * rise, z);
                transform.rotation = camera_rotation;
                transform.scale = Vec3::new(scale, scale * 1.1, 1.0);
            }
        }
    }
    for (beam, mut transform, mut visibility) in &mut beams {
        let outcome = state
            .outcomes
            .get(beam.job)
            .copied()
            .unwrap_or(MachineOutcome::Fire);
        let active = outcome == MachineOutcome::Alarm;
        *visibility = if active {
            Visibility::Visible
        } else {
            Visibility::Hidden
        };
        if active {
            let angle = elapsed * 3.6 + beam.seed;
            transform.rotation = Quat::from_rotation_y(angle) * Quat::from_rotation_z(-0.28);
        }
    }
    for (mut beacon, mut material) in &mut beacon_query {
        let outcome = state
            .outcomes
            .get(beacon.job)
            .copied()
            .unwrap_or(MachineOutcome::Fire);
        let wanted = if outcome == MachineOutcome::Fire && ignition.level(beacon.job) <= 0.02 {
            beacons.dark.clone()
        } else {
            beacons.handle(outcome)
        };
        if beacon.applied != outcome || material.0 != wanted {
            beacon.applied = outcome;
            material.0 = wanted;
        }
    }
}

pub fn update_room_lighting(
    dimmer: Res<LightingDimmer>,
    mut directional: Query<(&RoomDirectionalLight, &mut DirectionalLight)>,
    mut points: Query<(&RoomPointLight, &mut PointLight)>,
    mut ambient: Query<&mut AmbientLight, With<FirstPersonCamera>>,
) {
    let level = dimmer.level.clamp(0.0, 1.5);
    for (base, mut light) in &mut directional {
        light.illuminance = base.0 * level;
    }
    for (base, mut light) in &mut points {
        light.intensity = base.0 * level;
    }
    for mut light in &mut ambient {
        light.brightness = 260.0 * level;
    }
}

pub fn update_machine_lights(
    time: Res<Time>,
    state: Res<UiState>,
    ignition: Res<FireIgnition>,
    fire: Res<FireVisual>,
    mut fire_lights: Query<(&FireLight, &mut PointLight, &mut Transform)>,
    mut alarm_lights: Query<(&AlarmLight, &mut PointLight), Without<FireLight>>,
) {
    let elapsed = time.elapsed_secs();
    for (light, mut point, mut transform) in &mut fire_lights {
        let outcome = state
            .outcomes
            .get(light.job)
            .copied()
            .unwrap_or(MachineOutcome::Fire);
        let activeness = ignition.level(light.job);
        let flame = fire.level(light.job);
        match outcome {
            MachineOutcome::Fire if activeness > 0.02 && flame > 0.02 => {
                point.color = Color::srgb(1.0, 0.43, 0.14);
                let flicker = 0.72
                    + 0.2 * (elapsed * 11.0 + light.seed * 3.0).sin()
                    + 0.12 * (elapsed * 23.0 + light.seed * 7.0).sin();
                point.intensity = (180_000.0 * flicker * activeness * flame).max(0.0);
                transform.scale = Vec3::ONE * (0.96 + 0.08 * flicker);
            }
            MachineOutcome::Safe => {
                point.color = Color::srgb(0.25, 1.0, 0.45);
                point.intensity = 70_000.0;
                transform.scale = Vec3::ONE;
            }
            MachineOutcome::Smoke => {
                point.color = Color::srgb(0.4, 0.45, 0.55);
                point.intensity = 18_000.0;
                transform.scale = Vec3::ONE;
            }
            _ => {
                point.intensity = 0.0;
                transform.scale = Vec3::ONE;
            }
        }
    }
    for (light, mut point) in &mut alarm_lights {
        let outcome = state
            .outcomes
            .get(light.job)
            .copied()
            .unwrap_or(MachineOutcome::Fire);
        point.intensity = if outcome == MachineOutcome::Alarm {
            330_000.0 * (0.65 + 0.35 * (elapsed * 9.0 + light.seed).sin().abs())
        } else {
            0.0
        };
    }
}

pub fn update_dust_motes(time: Res<Time>, mut motes: Query<(&DustMote, &mut Transform)>) {
    let elapsed = time.elapsed_secs();
    for (mote, mut transform) in &mut motes {
        let t = elapsed * mote.speed;
        let drift = Vec3::new(
            (t * 0.23 + mote.seed).sin() * 0.55,
            (t * 0.17 + mote.seed * 2.1).sin() * 0.38,
            (t * 0.19 + mote.seed * 3.3).cos() * 0.55,
        );
        transform.translation = mote.base + drift;
        let shimmer = 0.75 + 0.35 * (t * 1.7 + mote.seed).sin().abs();
        transform.scale = Vec3::splat(shimmer);
    }
}

pub fn spawn_outcome_effects(
    mut commands: Commands,
    state: Res<UiState>,
    jobs: Res<Jobs>,
    effects: Res<WorldEffectAssets>,
    mut previous: Local<Vec<MachineOutcome>>,
) {
    if previous.len() != state.outcomes.len() {
        *previous = state.outcomes.clone();
        return;
    }
    let positions = machine_positions(&jobs);
    for (index, (old, new)) in previous.iter().zip(&state.outcomes).enumerate() {
        if *old != MachineOutcome::Fire || *new == MachineOutcome::Fire {
            continue;
        }
        let Some(position) = positions.get(index).copied() else {
            continue;
        };
        let count = if *new == MachineOutcome::Smoke { 8 } else { 15 };
        for particle in 0..count {
            let seed = index as f32 * 1.7 + particle as f32 * 0.91;
            let angle = seed * 1.9;
            let speed = 0.35 + (particle % 4) as f32 * 0.16;
            let base = Vec3::new(position[0], 2.45, position[2] + 0.1);
            let velocity = Vec3::new(
                angle.cos() * speed * 0.75,
                0.75 + speed,
                angle.sin() * speed * 0.75,
            );
            commands.spawn((
                BurstParticle {
                    base,
                    velocity,
                    age: 0.0,
                    life: 0.85 + (particle % 3) as f32 * 0.25,
                    spin: seed,
                },
                Mesh3d(effects.burst_mesh.clone()),
                MeshMaterial3d(effects.steam.clone()),
                Transform::from_translation(base).with_scale(Vec3::splat(0.4)),
                NotShadowCaster,
            ));
        }
    }
    *previous = state.outcomes.clone();
}

pub fn update_burst_particles(
    time: Res<Time>,
    mut commands: Commands,
    camera_query: Query<&Transform, (With<FirstPersonCamera>, Without<BurstParticle>)>,
    mut particles: Query<(Entity, &mut BurstParticle, &mut Transform), Without<FirstPersonCamera>>,
) {
    let delta = time.delta_secs();
    let camera_rotation = camera_query
        .single()
        .map(|transform| transform.rotation)
        .unwrap_or(Quat::IDENTITY);
    for (entity, mut burst, mut transform) in &mut particles {
        burst.age += delta;
        if burst.age >= burst.life {
            commands.entity(entity).despawn();
            continue;
        }
        let t = burst.age;
        let swirl = Vec3::new(
            (burst.spin + t * 5.0).sin() * 0.18 * t,
            0.0,
            (burst.spin * 1.3 + t * 4.2).cos() * 0.18 * t,
        );
        transform.translation = burst.base + burst.velocity * t + swirl + Vec3::Y * (-0.22 * t * t);
        transform.rotation = camera_rotation;
        let scale = (0.55 + t / burst.life * 2.0).min(2.5);
        transform.scale = Vec3::new(scale, scale, 1.0);
    }
}

#[derive(Component)]
pub struct WorldLabelRoot;

fn outcome_color(outcome: MachineOutcome) -> Color {
    match outcome {
        MachineOutcome::Fire => Color::srgb(1.0, 0.62, 0.25),
        MachineOutcome::Alarm => Color::srgb(1.0, 0.28, 0.25),
        MachineOutcome::Smoke => Color::srgb(1.0, 0.82, 0.35),
        MachineOutcome::Safe => Color::srgb(0.45, 1.0, 0.6),
    }
}

pub fn update_world_labels(
    camera_query: Query<(&Camera, &GlobalTransform), With<FirstPersonCamera>>,
    jobs: Res<Jobs>,
    state: Res<UiState>,
    config: Res<Config>,
    ignition: Res<FireIgnition>,
    mut labels: Query<(
        &mut WorldLabel,
        &mut Node,
        &mut Text,
        &mut TextColor,
        &mut BorderColor,
    )>,
) {
    let Ok((camera, camera_transform)) = camera_query.single() else {
        return;
    };
    let positions = machine_positions(&jobs);
    let overlay_open = !matches!(state.overlay, Overlay::None);
    for (mut label, mut node, mut text, mut color, mut border) in &mut labels {
        let outcome = state
            .outcomes
            .get(label.job)
            .copied()
            .unwrap_or(MachineOutcome::Fire);
        if label.applied != outcome {
            label.applied = outcome;
            **text = machine_label(&label.test_name, label.job_id, outcome);
            let tint = outcome_color(outcome);
            color.0 = tint;
            *border = BorderColor::all(tint);
        }
        if overlay_open
            || (config.record_mode()
                && outcome == MachineOutcome::Fire
                && ignition.level(label.job) <= 0.02)
        {
            node.display = Display::None;
            continue;
        }
        let Some(position) = positions.get(label.job).copied() else {
            node.display = Display::None;
            continue;
        };
        let world = Vec3::new(position[0], 3.15, position[2] + 0.2);
        let distance = world.distance(camera_transform.translation());
        let aimed = state.target_job == Some(label.job);
        if !crate::model::should_show_label(distance, aimed) {
            node.display = Display::None;
            continue;
        }
        let Ok(screen) = camera.world_to_viewport(camera_transform, world) else {
            node.display = Display::None;
            continue;
        };
        if screen.x < -80.0 || screen.x > 1360.0 || screen.y < -40.0 || screen.y > 840.0 {
            node.display = Display::None;
            continue;
        }
        let (left, top, width, height) =
            crate::model::ui_label_box((screen.x, screen.y), &text.0, 7.6, 15.0);
        node.display = Display::Flex;
        node.left = px(left);
        node.top = px(top);
        node.width = px(width);
        node.height = px(height);
    }
}
