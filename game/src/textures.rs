use std::f32::consts::TAU;

use bevy::asset::RenderAssetUsages;
use bevy::image::{Image, ImageSampler, ImageSamplerDescriptor};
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
}

pub enum EffectSprite {
    Flame,
    Smoke,
}

fn mip_chain_rgba(pixels: &[u8], size: u32) -> (Vec<u8>, u32) {
    let mut chain = pixels.to_vec();
    let mut levels = 1;
    let mut current_size = size as usize;
    let mut current = pixels.to_vec();
    while current_size > 1 {
        let next_size = (current_size / 2).max(1);
        let mut next = Vec::with_capacity(next_size * next_size * 4);
        for y in 0..next_size {
            for x in 0..next_size {
                let mut sum = [0u32; 4];
                for dy in 0..2 {
                    for dx in 0..2 {
                        let sx = (x * 2 + dx).min(current_size - 1);
                        let sy = (y * 2 + dy).min(current_size - 1);
                        let offset = (sy * current_size + sx) * 4;
                        for (channel, value) in sum.iter_mut().enumerate() {
                            *value += current[offset + channel] as u32;
                        }
                    }
                }
                for value in sum {
                    next.push((value / 4) as u8);
                }
            }
        }
        chain.extend_from_slice(&next);
        current = next;
        current_size = next_size;
        levels += 1;
    }
    (chain, levels)
}

fn make_mipmapped_image(size: u32, format: TextureFormat, pixels: Vec<u8>) -> Image {
    let (chain, levels) = mip_chain_rgba(&pixels, size);
    let mut image = Image::new_uninit(
        Extent3d {
            width: size,
            height: size,
            depth_or_array_layers: 1,
        },
        TextureDimension::D2,
        format,
        RenderAssetUsages::RENDER_WORLD | RenderAssetUsages::MAIN_WORLD,
    );
    image.data = Some(chain);
    image.texture_descriptor.mip_level_count = levels;
    image.sampler = ImageSampler::Descriptor(ImageSamplerDescriptor::linear());
    image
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
    const SIZE: usize = 256;
    let mut color = Vec::with_capacity(SIZE * SIZE * 4);
    let mut rough = Vec::with_capacity(SIZE * SIZE * 4);
    let mut height = vec![0.0_f32; SIZE * SIZE];
    for y in 0..SIZE {
        for x in 0..SIZE {
            let fx = x as f32;
            let fy = y as f32;
            let broad = smooth_noise(fx * 0.012, fy * 0.012, 41);
            let brush = smooth_noise(fx * 0.06, fy * 0.018, 43);
            let panel_x = x % 128;
            let panel_y = y % 128;
            let seam = panel_x < 2 || panel_y < 2;
            let seam_highlight = panel_x == 2 || panel_y == 2;
            let bolt = [(16, 16), (112, 16), (16, 112), (112, 112)]
                .iter()
                .any(|(bx, by)| {
                    let dx = panel_x as i32 - *bx;
                    let dy = panel_y as i32 - *by;
                    dx * dx + dy * dy <= 22
                });
            let mut vent = false;
            let mut vent_frame = false;
            if (162..=224).contains(&y) {
                for start in [28usize, 156usize] {
                    if (start..start + 72).contains(&x) {
                        let local_x = x - start;
                        let local_y = y - 162;
                        vent_frame = !(6..66).contains(&local_x) || !(4..58).contains(&local_y);
                        vent = !vent_frame && (local_y % 12) < 5 && (6..66).contains(&local_x);
                    }
                }
            }
            let mut shade = 0.40 + broad * 0.05 + brush * 0.018;
            if bolt {
                shade = 0.56;
            }
            if seam {
                shade = 0.14;
            } else if seam_highlight {
                shade += 0.05;
            }
            if vent_frame {
                shade = 0.30;
            }
            if vent {
                shade = 0.08;
            }
            color.extend_from_slice(&[
                (shade * 0.87 * 255.0) as u8,
                (shade * 0.93 * 255.0) as u8,
                (shade * 1.02 * 255.0) as u8,
                255,
            ]);
            let roughness = if seam || vent || vent_frame {
                0.74
            } else {
                (0.44 + broad * 0.08 + brush * 0.04).clamp(0.3, 0.7)
            };
            let metallic = if vent || vent_frame { 0.38 } else { 0.78 };
            rough.extend_from_slice(&[
                (roughness * 255.0) as u8,
                (roughness * 255.0) as u8,
                (metallic * 255.0) as u8,
                255,
            ]);
            let mut h = 0.55 + broad * 0.05 + brush * 0.03;
            if bolt {
                h = 0.88;
            }
            if seam {
                h = 0.18;
            }
            if vent_frame {
                h = 0.30;
            }
            if vent {
                h = 0.05;
            }
            height[y * SIZE + x] = h;
        }
    }
    let normal = normal_from_height(&height, SIZE, SIZE, 1.6);
    (color, normal, rough)
}

fn flame_sprite() -> Vec<u8> {
    const SIZE: usize = 128;
    let mut pixels = Vec::with_capacity(SIZE * SIZE * 4);
    for y in 0..SIZE {
        for x in 0..SIZE {
            let u = (x as f32 + 0.5) / SIZE as f32 * 2.0 - 1.0;
            let v = 1.0 - (y as f32 + 0.5) / SIZE as f32;
            let wobble = (smooth_noise(x as f32 * 0.035, y as f32 * 0.05, 101) - 0.5) * 0.45;
            let center = wobble * v * v * 0.8;
            let dx = (u - center).abs();
            let envelope = if v < 0.18 {
                (v / 0.18).sqrt()
            } else {
                ((1.0 - v) / 0.82).powf(0.8)
            };
            let half_width = 0.58 * envelope.max(0.02);
            let across = (dx / half_width).clamp(0.0, 1.0);
            let edge = 1.0 - across;
            let mut alpha = edge.powf(1.7);
            alpha *= (v / 0.10).clamp(0.0, 1.0).sqrt();
            alpha *= ((1.0 - v) / 0.18).clamp(0.0, 1.0).sqrt();
            let noise = smooth_noise(x as f32 * 0.055 + y as f32 * 0.02, y as f32 * 0.045, 103);
            alpha *= 0.72 + 0.28 * noise;
            let heat = (edge * (1.0 - v * 0.55)).clamp(0.0, 1.0).powf(0.8);
            let luma = 0.55 + 0.45 * heat;
            pixels.extend_from_slice(&[
                (255.0 * luma) as u8,
                (240.0 * luma) as u8,
                (205.0 * luma) as u8,
                (alpha.clamp(0.0, 1.0) * 255.0) as u8,
            ]);
        }
    }
    pixels
}

fn smoke_sprite() -> Vec<u8> {
    const SIZE: usize = 128;
    let mut pixels = Vec::with_capacity(SIZE * SIZE * 4);
    for y in 0..SIZE {
        for x in 0..SIZE {
            let u = (x as f32 + 0.5) / SIZE as f32 * 2.0 - 1.0;
            let v = (y as f32 + 0.5) / SIZE as f32 * 2.0 - 1.0;
            let radius = (u * u + v * v).sqrt();
            let cloud = smooth_noise(x as f32 * 0.06, y as f32 * 0.06, 131) * 0.6
                + smooth_noise(x as f32 * 0.13, y as f32 * 0.13, 137) * 0.4;
            let alpha = ((1.0 - radius).max(0.0).powf(1.8) * (0.55 + 0.45 * cloud)).clamp(0.0, 1.0);
            pixels.extend_from_slice(&[240, 242, 245, (alpha * 255.0) as u8]);
        }
    }
    pixels
}

pub fn effect_sprite(images: &mut Assets<Image>, kind: EffectSprite) -> Handle<Image> {
    let pixels = match kind {
        EffectSprite::Flame => flame_sprite(),
        EffectSprite::Smoke => smoke_sprite(),
    };
    images.add(make_mipmapped_image(
        128,
        TextureFormat::Rgba8UnormSrgb,
        pixels,
    ))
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
    images.add(make_mipmapped_image(size, format, pixels))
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
            Vec2::new(1.0, 1.0),
        )),
        materials.add(brushed_material(
            Color::srgb(0.86, 0.78, 0.62),
            Vec2::new(1.0, 1.0),
        )),
        materials.add(brushed_material(
            Color::srgb(0.72, 0.63, 0.82),
            Vec2::new(1.0, 1.0),
        )),
    ];
    let machine_dark = materials.add(brushed_material(
        Color::srgb(0.34, 0.38, 0.44),
        Vec2::new(1.0, 1.0),
    ));
    let bezel = materials.add(StandardMaterial {
        base_color: Color::srgb(0.03, 0.04, 0.055),
        perceptual_roughness: 0.55,
        metallic: 0.45,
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
        let (brushed, brushed_normal, brushed_rough) = brushed_maps();
        assert_eq!(brushed.len(), 256 * 256 * 4);
        assert_eq!(brushed_normal.len(), 256 * 256 * 4);
        assert_eq!(brushed_rough.len(), 256 * 256 * 4);
        let flame = flame_sprite();
        assert_eq!(flame.len(), 128 * 128 * 4);
        assert_eq!(flame, flame_sprite());
        let center = ((80 * 128 + 64) * 4) as usize;
        assert!(flame[center + 3] > 40);
        assert_eq!(flame[3], 0);
        let smoke = smoke_sprite();
        assert_eq!(smoke.len(), 128 * 128 * 4);
        assert!(smoke[((64 * 128 + 64) * 4 + 3) as usize] > 80);
        assert_eq!(smoke[3], 0);
        let (chain, levels) = mip_chain_rgba(&flame, 128);
        assert_eq!(levels, 8);
        assert!(chain.len() > flame.len());
        assert!(smooth_noise(1.3, 2.4, 1) >= 0.0 && smooth_noise(1.3, 2.4, 1) <= 1.0);
        assert!((animated_pulse(0.0, 0.0) - 0.5).abs() < 0.001);
    }
}
