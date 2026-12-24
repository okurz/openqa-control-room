use std::f32::consts::TAU;

use bevy::asset::RenderAssetUsages;
use bevy::image::Image;
use bevy::math::Affine2;
use bevy::prelude::*;
use bevy::render::render_resource::{Extent3d, TextureDimension, TextureFormat};

pub struct WorldLook {
    pub floor: Handle<StandardMaterial>,
    pub wall: Handle<StandardMaterial>,
    pub pillar: Handle<StandardMaterial>,
    pub strip: Handle<StandardMaterial>,
    pub warm_strip: Handle<StandardMaterial>,
    pub machine_bodies: [Handle<StandardMaterial>; 3],
    pub machine_dark: Handle<StandardMaterial>,
    pub bezel: Handle<StandardMaterial>,
    pub hazard: Handle<StandardMaterial>,
    pub monitor_scanlines: Handle<StandardMaterial>,
    pub monitor_glow: Handle<StandardMaterial>,
}

fn make_image(width: u32, height: u32, format: TextureFormat, pixels: Vec<u8>) -> Image {
    Image::new(
        Extent3d {
            width,
            height,
            depth_or_array_layers: 1,
        },
        TextureDimension::D2,
        pixels,
        format,
        RenderAssetUsages::RENDER_WORLD | RenderAssetUsages::MAIN_WORLD,
    )
}

fn hash2(x: u32, y: u32, seed: u32) -> f32 {
    let mut value = x
        .wrapping_mul(0x9e37_79b1)
        .wrapping_add(y.wrapping_mul(0x85eb_ca77))
        .wrapping_add(seed.wrapping_mul(0xc2b2_ae3d));
    value ^= value >> 15;
    value = value.wrapping_mul(0x2c1b_3c6d);
    value ^= value >> 12;
    (value & 0xffff) as f32 / 65_535.0
}

fn smooth_noise(x: f32, y: f32, seed: u32) -> f32 {
    let x0 = x.floor() as i32;
    let y0 = y.floor() as i32;
    let tx = x - x.floor();
    let ty = y - y.floor();
    let sx = tx * tx * (3.0 - 2.0 * tx);
    let sy = ty * ty * (3.0 - 2.0 * ty);
    let sample = |ix: i32, iy: i32| hash2(ix as u32, iy as u32, seed);
    let a = sample(x0, y0);
    let b = sample(x0 + 1, y0);
    let c = sample(x0, y0 + 1);
    let d = sample(x0 + 1, y0 + 1);
    (a + (b - a) * sx) * (1.0 - sy) + (c + (d - c) * sx) * sy
}

fn normal_from_height(height: &[f32], width: usize, height_px: usize, strength: f32) -> Vec<u8> {
    let mut pixels = Vec::with_capacity(width * height_px * 4);
    for y in 0..height_px {
        for x in 0..width {
            let left = height[y * width + (x + width - 1) % width];
            let right = height[y * width + (x + 1) % width];
            let up = height[((y + height_px - 1) % height_px) * width + x];
            let down = height[((y + 1) % height_px) * width + x];
            let dx = (right - left) * strength;
            let dy = (down - up) * strength;
            let nx = -dx;
            let ny = -dy;
            let nz = 1.0_f32;
            let length = (nx * nx + ny * ny + nz * nz).sqrt().max(f32::EPSILON);
            pixels.extend_from_slice(&[
                ((nx / length) * 0.5 + 0.5)
                    .clamp(0.0, 1.0)
                    .mul_add(255.0, 0.5) as u8,
                ((ny / length) * 0.5 + 0.5)
                    .clamp(0.0, 1.0)
                    .mul_add(255.0, 0.5) as u8,
                ((nz / length) * 0.5 + 0.5)
                    .clamp(0.0, 1.0)
                    .mul_add(255.0, 0.5) as u8,
                255,
            ]);
        }
    }
    pixels
}

fn floor_maps() -> (Vec<u8>, Vec<u8>, Vec<u8>) {
    const SIZE: usize = 256;
    let mut color = Vec::with_capacity(SIZE * SIZE * 4);
    let mut rough = Vec::with_capacity(SIZE * SIZE * 4);
    let mut height = vec![0.0_f32; SIZE * SIZE];
    for y in 0..SIZE {
        for x in 0..SIZE {
            let cell_x = x / 128;
            let cell_y = y / 128;
            let local_x = x % 128;
            let local_y = y % 128;
            let groove = local_x < 4 || local_y < 4;
            let plate_id = hash2(cell_x as u32, cell_y as u32, 11);
            let wear = smooth_noise(x as f32 * 0.045, y as f32 * 0.045, 5) * 0.22;
            let scratch = if hash2((x / 2) as u32, (y / 2) as u32, 31) > 0.996 {
                0.18
            } else {
                0.0
            };
            let mut h = 0.62 + plate_id * 0.08 + wear * 0.3;
            let bolt = [(18, 18), (110, 18), (18, 110), (110, 110)]
                .iter()
                .any(|(bx, by)| {
                    let dx = local_x as i32 - bx;
                    let dy = local_y as i32 - by;
                    dx * dx + dy * dy < 10
                });
            if bolt {
                h = 0.95;
            }
            if groove {
                h = 0.18;
            }
            let shade = if groove {
                0.18
            } else if bolt {
                0.62
            } else {
                0.34 + plate_id * 0.08 + wear - scratch
            };
            let (r, g, b) = if groove {
                (0.09, 0.11, 0.14)
            } else {
                (shade * 0.82, shade * 0.94, shade * 1.08 + wear * 0.08)
            };
            color.extend_from_slice(&[
                (r.clamp(0.0, 1.0) * 255.0) as u8,
                (g.clamp(0.0, 1.0) * 255.0) as u8,
                (b.clamp(0.0, 1.0) * 255.0) as u8,
                255,
            ]);
            let roughness = if groove {
                0.92
            } else {
                (0.38 + wear * 0.6 + scratch * 0.5).clamp(0.2, 1.0)
            };
            let metallic = if groove { 0.35 } else { 0.72 };
            rough.extend_from_slice(&[
                (roughness * 255.0) as u8,
                (roughness * 255.0) as u8,
                (metallic * 255.0) as u8,
                255,
            ]);
            height[y * SIZE + x] = h;
        }
    }
    let normal = normal_from_height(&height, SIZE, SIZE, 4.0);
    (color, normal, rough)
}

fn wall_maps() -> (Vec<u8>, Vec<u8>, Vec<u8>) {
    const SIZE: usize = 256;
    let mut color = Vec::with_capacity(SIZE * SIZE * 4);
    let mut rough = Vec::with_capacity(SIZE * SIZE * 4);
    let mut height = vec![0.0_f32; SIZE * SIZE];
    for y in 0..SIZE {
        for x in 0..SIZE {
            let panel_x = x % 64;
            let seam = panel_x < 3 || (y % 128) < 3;
            let rivet = (panel_x == 10 || panel_x == 54) && (y % 32 == 16);
            let grime = smooth_noise(x as f32 * 0.04, y as f32 * 0.055, 17);
            let streak = smooth_noise(x as f32 * 0.16, y as f32 * 0.018, 23);
            let mut h = 0.55 + grime * 0.1;
            if rivet {
                h = 0.9;
            }
            if seam {
                h = 0.12;
            }
            let shade = if seam {
                0.12
            } else if rivet {
                0.55
            } else {
                0.24 + grime * 0.1 + streak * 0.09
            };
            color.extend_from_slice(&[
                (shade * 0.9 * 255.0) as u8,
                (shade * 0.98 * 255.0) as u8,
                (shade * 1.12 * 255.0) as u8,
                255,
            ]);
            let roughness = if seam {
                0.9
            } else {
                (0.62 + grime * 0.25 - streak * 0.12).clamp(0.35, 1.0)
            };
            let metallic = if seam { 0.2 } else { 0.45 };
            rough.extend_from_slice(&[
                (roughness * 255.0) as u8,
                (roughness * 255.0) as u8,
                (metallic * 255.0) as u8,
                255,
            ]);
            height[y * SIZE + x] = h;
        }
    }
    let normal = normal_from_height(&height, SIZE, SIZE, 3.0);
    (color, normal, rough)
}

fn brushed_maps() -> (Vec<u8>, Vec<u8>, Vec<u8>) {
    const SIZE: usize = 128;
    let mut color = Vec::with_capacity(SIZE * SIZE * 4);
    let mut rough = Vec::with_capacity(SIZE * SIZE * 4);
    let mut height = vec![0.0_f32; SIZE * SIZE];
    for y in 0..SIZE {
        for x in 0..SIZE {
            let streak = smooth_noise(x as f32 * 0.025, y as f32 * 0.55, 41);
            let fine = smooth_noise(x as f32 * 0.09, y as f32 * 1.1, 51);
            let shade = 0.46 + streak * 0.11 + fine * 0.035;
            color.extend_from_slice(&[
                (shade * 0.87 * 255.0) as u8,
                (shade * 0.93 * 255.0) as u8,
                (shade * 1.02 * 255.0) as u8,
                255,
            ]);
            let roughness = (0.38 + fine * 0.18 + streak * 0.12).clamp(0.2, 1.0);
            rough.extend_from_slice(&[
                (roughness * 255.0) as u8,
                (roughness * 255.0) as u8,
                (0.82 * 255.0) as u8,
                255,
            ]);
            height[y * SIZE + x] = streak * 0.45 + fine * 0.12;
        }
    }
    let normal = normal_from_height(&height, SIZE, SIZE, 2.0);
    (color, normal, rough)
}

fn hazard_map() -> (Vec<u8>, Vec<u8>) {
    const SIZE: usize = 128;
    let mut color = Vec::with_capacity(SIZE * SIZE * 4);
    let mut rough = Vec::with_capacity(SIZE * SIZE * 4);
    for y in 0..SIZE {
        for x in 0..SIZE {
            let stripe = ((x + y) / 16) % 2 == 0;
            let wear = smooth_noise(x as f32 * 0.08, y as f32 * 0.08, 61);
            let depth = smooth_noise(x as f32 * 0.25, y as f32 * 0.25, 67);
            let (r, g, b) = if stripe {
                (0.82 - wear * 0.2, 0.64 - wear * 0.18, 0.1 + wear * 0.08)
            } else {
                (0.06 + wear * 0.04, 0.06 + wear * 0.04, 0.07 + wear * 0.04)
            };
            color.extend_from_slice(&[
                (r.clamp(0.0, 1.0) * 255.0) as u8,
                (g.clamp(0.0, 1.0) * 255.0) as u8,
                (b.clamp(0.0, 1.0) * 255.0) as u8,
                255,
            ]);
            let roughness = (0.5 + wear * 0.35 + depth * 0.12).clamp(0.2, 1.0);
            rough.extend_from_slice(&[
                (roughness * 255.0) as u8,
                (roughness * 255.0) as u8,
                ((0.35 + wear * 0.25) * 255.0) as u8,
                255,
            ]);
        }
    }
    (color, rough)
}

fn scanline_map() -> Vec<u8> {
    const SIZE: usize = 64;
    let mut pixels = Vec::with_capacity(SIZE * SIZE * 4);
    for y in 0..SIZE {
        for x in 0..SIZE {
            let line = y % 4 == 0;
            let faint = (x + y) % 17 == 0;
            let alpha = if line {
                54
            } else if faint {
                12
            } else {
                0
            };
            pixels.extend_from_slice(&[10, 22, 28, alpha]);
        }
    }
    pixels
}

fn add_map(
    images: &mut Assets<Image>,
    pixels: Vec<u8>,
    size: u32,
    format: TextureFormat,
) -> Handle<Image> {
    images.add(make_image(size, size, format, pixels))
}

pub fn build_world_look(
    images: &mut Assets<Image>,
    materials: &mut Assets<StandardMaterial>,
) -> WorldLook {
    let (floor_color, floor_normal, floor_rough) = floor_maps();
    let floor_color = add_map(images, floor_color, 256, TextureFormat::Rgba8UnormSrgb);
    let floor_normal = add_map(images, floor_normal, 256, TextureFormat::Rgba8Unorm);
    let floor_rough = add_map(images, floor_rough, 256, TextureFormat::Rgba8Unorm);
    let floor = materials.add(StandardMaterial {
        base_color: Color::WHITE,
        base_color_texture: Some(floor_color),
        normal_map_texture: Some(floor_normal),
        metallic_roughness_texture: Some(floor_rough),
        perceptual_roughness: 1.0,
        metallic: 1.0,
        uv_transform: Affine2::from_scale(Vec2::new(7.0, 10.5)),
        ..default()
    });

    let (wall_color, wall_normal, wall_rough) = wall_maps();
    let wall_color = add_map(images, wall_color, 256, TextureFormat::Rgba8UnormSrgb);
    let wall_normal = add_map(images, wall_normal, 256, TextureFormat::Rgba8Unorm);
    let wall_rough = add_map(images, wall_rough, 256, TextureFormat::Rgba8Unorm);
    let wall = materials.add(StandardMaterial {
        base_color: Color::srgb(0.8, 0.86, 0.98),
        base_color_texture: Some(wall_color),
        normal_map_texture: Some(wall_normal),
        metallic_roughness_texture: Some(wall_rough),
        perceptual_roughness: 1.0,
        metallic: 1.0,
        uv_transform: Affine2::from_scale(Vec2::new(5.0, 2.0)),
        ..default()
    });

    let (brushed_color, brushed_normal, brushed_rough) = brushed_maps();
    let brushed_color = add_map(images, brushed_color, 128, TextureFormat::Rgba8UnormSrgb);
    let brushed_normal = add_map(images, brushed_normal, 128, TextureFormat::Rgba8Unorm);
    let brushed_rough = add_map(images, brushed_rough, 128, TextureFormat::Rgba8Unorm);
    let brushed_material = |tint: Color, uv: Vec2| StandardMaterial {
        base_color: tint,
        base_color_texture: Some(brushed_color.clone()),
        normal_map_texture: Some(brushed_normal.clone()),
        metallic_roughness_texture: Some(brushed_rough.clone()),
        perceptual_roughness: 1.0,
        metallic: 1.0,
        uv_transform: Affine2::from_scale(uv),
        ..default()
    };
    let pillar = materials.add(brushed_material(
        Color::srgb(0.62, 0.68, 0.76),
        Vec2::new(1.0, 3.0),
    ));
    let machine_bodies = [
        materials.add(brushed_material(
            Color::srgb(0.72, 0.78, 0.88),
            Vec2::new(1.4, 1.0),
        )),
        materials.add(brushed_material(
            Color::srgb(0.86, 0.78, 0.62),
            Vec2::new(1.4, 1.0),
        )),
        materials.add(brushed_material(
            Color::srgb(0.72, 0.63, 0.82),
            Vec2::new(1.4, 1.0),
        )),
    ];
    let machine_dark = materials.add(brushed_material(
        Color::srgb(0.34, 0.38, 0.44),
        Vec2::new(1.2, 1.2),
    ));
    let bezel = materials.add(StandardMaterial {
        base_color: Color::srgb(0.05, 0.07, 0.1),
        emissive: LinearRgba::rgb(0.04, 0.12, 0.2),
        perceptual_roughness: 0.28,
        metallic: 0.82,
        ..default()
    });

    let (hazard_color, hazard_rough) = hazard_map();
    let hazard_color = add_map(images, hazard_color, 128, TextureFormat::Rgba8UnormSrgb);
    let hazard_rough = add_map(images, hazard_rough, 128, TextureFormat::Rgba8Unorm);
    let hazard = materials.add(StandardMaterial {
        base_color: Color::WHITE,
        base_color_texture: Some(hazard_color),
        metallic_roughness_texture: Some(hazard_rough),
        perceptual_roughness: 1.0,
        metallic: 1.0,
        uv_transform: Affine2::from_scale(Vec2::new(3.0, 1.0)),
        ..default()
    });

    let scanlines = add_map(images, scanline_map(), 64, TextureFormat::Rgba8UnormSrgb);
    let monitor_scanlines = materials.add(StandardMaterial {
        base_color: Color::WHITE,
        base_color_texture: Some(scanlines),
        alpha_mode: AlphaMode::Blend,
        unlit: true,
        ..default()
    });
    let monitor_glow = materials.add(StandardMaterial {
        base_color: Color::srgb(0.02, 0.04, 0.055),
        emissive: LinearRgba::rgb(0.25, 0.8, 1.2),
        alpha_mode: AlphaMode::Add,
        unlit: true,
        ..default()
    });

    let strip = materials.add(StandardMaterial {
        base_color: Color::srgb(0.02, 0.1, 0.14),
        emissive: LinearRgba::rgb(0.4, 7.0, 10.0),
        ..default()
    });
    let warm_strip = materials.add(StandardMaterial {
        base_color: Color::srgb(0.14, 0.08, 0.02),
        emissive: LinearRgba::rgb(8.0, 4.0, 0.6),
        ..default()
    });

    WorldLook {
        floor,
        wall,
        pillar,
        strip,
        warm_strip,
        machine_bodies,
        machine_dark,
        bezel,
        hazard,
        monitor_scanlines,
        monitor_glow,
    }
}

pub fn monitor_material(screenshot: Option<Handle<Image>>) -> StandardMaterial {
    StandardMaterial {
        base_color: Color::BLACK,
        base_color_texture: screenshot.clone(),
        emissive: LinearRgba::rgb(2.2, 2.2, 2.2),
        emissive_texture: screenshot,
        metallic: 0.0,
        perceptual_roughness: 0.35,
        ..default()
    }
}

pub fn tangent_mesh(meshes: &mut Assets<Mesh>, mut mesh: Mesh) -> Handle<Mesh> {
    let _ = mesh.generate_tangents();
    meshes.add(mesh)
}

pub fn animated_pulse(time: f32, seed: f32) -> f32 {
    0.5 + 0.5 * (time * TAU + seed).sin()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn texture_helpers_are_deterministic_and_bounded() {
        let a = floor_maps();
        let b = floor_maps();
        assert_eq!(a.0, b.0);
        assert_eq!(a.0.len(), 256 * 256 * 4);
        assert!(a.0.iter().any(|value| *value > 20));
        assert_eq!(a.1.len(), 256 * 256 * 4);
        assert_eq!(a.2.len(), 256 * 256 * 4);
        let (hazard, rough) = hazard_map();
        assert_eq!(hazard.len(), 128 * 128 * 4);
        assert_eq!(rough.len(), 128 * 128 * 4);
        assert!(scanline_map().iter().any(|value| *value > 0));
        let (wall_color, _, _) = wall_maps();
        assert_eq!(wall_color.len(), 256 * 256 * 4);
        let (brushed, _, _) = brushed_maps();
        assert_eq!(brushed.len(), 128 * 128 * 4);
        assert!(smooth_noise(1.3, 2.4, 1) >= 0.0 && smooth_noise(1.3, 2.4, 1) <= 1.0);
        assert!((animated_pulse(0.0, 0.0) - 0.5).abs() < 0.001);
    }
}
