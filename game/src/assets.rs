use std::path::Path;

use bevy::asset::RenderAssetUsages;
use bevy::image::Image;
use bevy::prelude::*;
use bevy::render::render_resource::{Extent3d, TextureDimension, TextureFormat};
use ocr_core::{Snapshot, is_llm_comment, load_snapshots_lenient};

use crate::model::{LogSource, log_sources, step_entries};

const STEP_LIMIT: usize = 60;

#[derive(Clone)]
pub struct LoadedImage {
    pub file: String,
    pub handle: Handle<Image>,
    pub size: (u32, u32),
}

pub struct JobData {
    pub snapshot: Snapshot,
    pub screenshots: Vec<LoadedImage>,
    pub needles: Vec<LoadedImage>,
    pub log_sources: Vec<LogSource>,
    pub steps: Vec<String>,
}

#[derive(Resource, Default)]
pub struct Jobs {
    pub items: Vec<JobData>,
}

impl Jobs {
    pub fn get(&self, index: usize) -> Option<&JobData> {
        self.items.get(index)
    }

    pub fn index_of_job_id(&self, job_id: u64) -> Option<usize> {
        self.items
            .iter()
            .position(|job| job.snapshot.job_id == job_id)
    }

    pub fn len(&self) -> usize {
        self.items.len()
    }

    pub fn is_empty(&self) -> bool {
        self.items.is_empty()
    }
}

fn placeholder_image() -> Image {
    let width = 640u32;
    let height = 360u32;
    let mut data = vec![0u8; (width * height * 4) as usize];
    for y in 0..height {
        for x in 0..width {
            let index = ((y * width + x) * 4) as usize;
            let checker = ((x / 32) + (y / 24)) % 2 == 0;
            let border = x < 3 || y < 3 || x >= width - 3 || y >= height - 3;
            let (r, g, b) = if border {
                (180, 40, 40)
            } else if checker {
                (28, 34, 42)
            } else {
                (36, 44, 54)
            };
            let stripe = y.wrapping_add(x / 2) % 48 < 2;
            data[index] = if stripe && !border { 70 } else { r };
            data[index + 1] = if stripe && !border { 90 } else { g };
            data[index + 2] = if stripe && !border { 110 } else { b };
            data[index + 3] = 255;
        }
    }
    Image::new(
        Extent3d {
            width,
            height,
            depth_or_array_layers: 1,
        },
        TextureDimension::D2,
        data,
        TextureFormat::Rgba8UnormSrgb,
        RenderAssetUsages::RENDER_WORLD | RenderAssetUsages::MAIN_WORLD,
    )
}

fn decode_png(bytes: &[u8]) -> Option<Image> {
    let dynamic = image::load_from_memory_with_format(bytes, image::ImageFormat::Png).ok()?;
    let rgba = dynamic.to_rgba8();
    let (width, height) = rgba.dimensions();
    if width == 0 || height == 0 {
        return None;
    }
    Some(Image::new(
        Extent3d {
            width,
            height,
            depth_or_array_layers: 1,
        },
        TextureDimension::D2,
        rgba.into_raw(),
        TextureFormat::Rgba8UnormSrgb,
        RenderAssetUsages::RENDER_WORLD | RenderAssetUsages::MAIN_WORLD,
    ))
}

fn load_images(
    data_dir: &Path,
    job_id: u64,
    files: &[String],
    images: &mut Assets<Image>,
    placeholder: &Handle<Image>,
    placeholder_size: (u32, u32),
) -> Vec<LoadedImage> {
    files
        .iter()
        .map(|file| {
            let path = data_dir.join(job_id.to_string()).join(file);
            let decoded = std::fs::read(&path)
                .ok()
                .and_then(|bytes| decode_png(&bytes));
            match decoded {
                Some(image) => {
                    let width = image.texture_descriptor.size.width;
                    let height = image.texture_descriptor.size.height;
                    let handle = images.add(image);
                    LoadedImage {
                        file: file.clone(),
                        handle,
                        size: (width, height),
                    }
                }
                None => LoadedImage {
                    file: file.clone(),
                    handle: placeholder.clone(),
                    size: placeholder_size,
                },
            }
        })
        .collect()
}

pub fn load_jobs(
    data_dir: &Path,
    images: &mut Assets<Image>,
) -> Result<(Vec<JobData>, Vec<String>), String> {
    let (snapshots, warnings) =
        load_snapshots_lenient(data_dir).map_err(|error| error.to_string())?;
    let placeholder = images.add(placeholder_image());
    let placeholder_size = (640, 360);
    let mut jobs = Vec::new();
    for snapshot in snapshots {
        if !matches!(snapshot.result.as_str(), "failed" | "softfailed") {
            continue;
        }
        if !is_llm_comment(&snapshot.llm_comment.raw) {
            continue;
        }
        let screenshots = load_images(
            data_dir,
            snapshot.job_id,
            &snapshot.screenshots,
            images,
            &placeholder,
            placeholder_size,
        );
        let needles = load_images(
            data_dir,
            snapshot.job_id,
            &snapshot.needle_images,
            images,
            &placeholder,
            placeholder_size,
        );
        jobs.push(JobData {
            log_sources: log_sources(&snapshot),
            steps: step_entries(&snapshot, STEP_LIMIT),
            snapshot,
            screenshots,
            needles,
        });
    }
    Ok((jobs, warnings))
}

pub fn fallback_image(images: &mut Assets<Image>) -> Handle<Image> {
    images.add(placeholder_image())
}

#[cfg(test)]
mod tests {
    use super::*;
    use ocr_core::{Evidence, LlmComment, Novelty, ProductDefect, Severity};
    use std::collections::BTreeMap;
    use std::fs;

    fn snapshot(job_id: u64) -> Snapshot {
        Snapshot {
            job_id,
            name: "job".to_string(),
            test: Some("jeos".to_string()),
            result: "failed".to_string(),
            group: None,
            group_id: None,
            settings: BTreeMap::new(),
            fetched_at: "now".to_string(),
            novelty: Novelty::New,
            llm_comment: LlmComment {
                raw: "**LLM Investigation summary:** Test issue".to_string(),
                summary: "needle mismatch".to_string(),
                classification: Some(ocr_core::Cause::Test),
                product_defect: Some(ProductDefect::No),
                evidence: Some(Evidence::Decisive),
                severity: Some(Severity::NonCritical),
                novelty: Some(Novelty::Recurring),
                action: None,
                bisect: Some(false),
                restart: Some(false),
            },
            failing_modules: vec![],
            screenshots: vec![],
            needle_images: vec![],
            serial_log_excerpt: None,
            serial_log_file: None,
            serial_log_start_line: None,
            autoinst_log_path: None,
            timeline: Vec::new(),
        }
    }

    #[test]
    fn load_jobs_skips_corrupt_snapshot_and_warns() {
        let dir = tempfile::tempdir().expect("tempdir");
        fs::create_dir_all(dir.path().join("1")).expect("dir");
        fs::create_dir_all(dir.path().join("2")).expect("dir");
        let valid = serde_json::to_string(&snapshot(1)).expect("json");
        fs::write(dir.path().join("1/snapshot.json"), valid).expect("write");
        fs::write(dir.path().join("2/snapshot.json"), "{broken").expect("write");
        let mut images = Assets::<Image>::default();
        let (jobs, warnings) = load_jobs(dir.path(), &mut images).expect("load");
        assert_eq!(jobs.len(), 1);
        assert_eq!(jobs[0].snapshot.job_id, 1);
        assert_eq!(warnings.len(), 1);
        assert!(warnings[0].contains("2/snapshot.json"));
        assert!(load_jobs(&dir.path().join("missing"), &mut images).is_err());
    }
}
