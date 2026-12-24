use std::path::Path;

use bevy::asset::RenderAssetUsages;
use bevy::image::Image;
use bevy::prelude::*;
use bevy::render::render_resource::{Extent3d, TextureDimension, TextureFormat};
use ocr_core::{Snapshot, is_llm_comment, load_snapshots_lenient};

use crate::model::{
    LogSource, TimelineStep, log_sources, serial_log_source, step_entries, timeline_steps,
};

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
    pub timeline: Vec<TimelineStep>,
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
    load_jobs_filtered(data_dir, images, None)
}

fn load_one_image(
    data_dir: &Path,
    job_id: u64,
    file: &str,
    images: &mut Assets<Image>,
    placeholder: &Handle<Image>,
    placeholder_size: (u32, u32),
) -> LoadedImage {
    let path = data_dir.join(job_id.to_string()).join(file);
    let decoded = std::fs::read(&path)
        .ok()
        .and_then(|bytes| decode_png(&bytes));
    match decoded {
        Some(image) => {
            let width = image.texture_descriptor.size.width;
            let height = image.texture_descriptor.size.height;
            LoadedImage {
                file: file.to_string(),
                handle: images.add(image),
                size: (width, height),
            }
        }
        None => LoadedImage {
            file: file.to_string(),
            handle: placeholder.clone(),
            size: placeholder_size,
        },
    }
}

pub fn load_jobs_filtered(
    data_dir: &Path,
    images: &mut Assets<Image>,
    job_id: Option<u64>,
) -> Result<(Vec<JobData>, Vec<String>), String> {
    load_jobs_internal(data_dir, images, job_id, None)
}

pub fn load_jobs_record(
    data_dir: &Path,
    images: &mut Assets<Image>,
) -> Result<(Vec<JobData>, Vec<String>), String> {
    load_jobs_internal(data_dir, images, None, Some(6425326))
}

fn load_jobs_internal(
    data_dir: &Path,
    images: &mut Assets<Image>,
    job_id: Option<u64>,
    full_image_job: Option<u64>,
) -> Result<(Vec<JobData>, Vec<String>), String> {
    let (snapshots, warnings) =
        load_snapshots_lenient(data_dir).map_err(|error| error.to_string())?;
    let placeholder = images.add(placeholder_image());
    let placeholder_size = (640, 360);
    let mut jobs = Vec::new();
    for snapshot in snapshots {
        if job_id.is_some_and(|job_id| snapshot.job_id != job_id) {
            continue;
        }
        if !matches!(snapshot.result.as_str(), "failed" | "softfailed") {
            continue;
        }
        if !is_llm_comment(&snapshot.llm_comment.raw) {
            continue;
        }
        let reduce_images = full_image_job.is_some_and(|target| snapshot.job_id != target);
        let screenshots = if reduce_images {
            let failing = crate::model::failing_screenshot_index(&snapshot);
            snapshot
                .screenshots
                .iter()
                .enumerate()
                .map(|(index, file)| {
                    if Some(index) == failing {
                        load_one_image(
                            data_dir,
                            snapshot.job_id,
                            file,
                            images,
                            &placeholder,
                            placeholder_size,
                        )
                    } else {
                        LoadedImage {
                            file: file.clone(),
                            handle: placeholder.clone(),
                            size: placeholder_size,
                        }
                    }
                })
                .collect()
        } else {
            load_images(
                data_dir,
                snapshot.job_id,
                &snapshot.screenshots,
                images,
                &placeholder,
                placeholder_size,
            )
        };
        let needles = if reduce_images {
            snapshot
                .needle_images
                .iter()
                .map(|file| LoadedImage {
                    file: file.clone(),
                    handle: placeholder.clone(),
                    size: placeholder_size,
                })
                .collect()
        } else {
            load_images(
                data_dir,
                snapshot.job_id,
                &snapshot.needle_images,
                images,
                &placeholder,
                placeholder_size,
            )
        };
        let loaded_log_sources = load_log_sources(data_dir, &snapshot);
        let timeline = timeline_steps(&snapshot);
        let steps = step_entries(&snapshot);
        jobs.push(JobData {
            log_sources: loaded_log_sources,
            steps,
            timeline,
            snapshot,
            screenshots,
            needles,
        });
    }
    Ok((jobs, warnings))
}

fn load_log_sources(data_dir: &Path, snapshot: &Snapshot) -> Vec<LogSource> {
    if let Some(relative) = snapshot.autoinst_log_path.as_deref() {
        let path = data_dir.join(snapshot.job_id.to_string()).join(relative);
        if let Ok(text) = std::fs::read_to_string(&path) {
            let mut sources = vec![LogSource {
                label: format!("{relative} (full)"),
                file: relative.to_string(),
                start_line: Some(1),
                lines: text.lines().map(ToString::to_string).collect(),
            }];
            if let Some(serial) = serial_log_source(snapshot) {
                sources.push(serial);
            }
            return sources;
        }
    }
    log_sources(snapshot)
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

    #[test]
    fn load_jobs_prefers_full_autoinst_log_and_falls_back_to_excerpts() {
        let dir = tempfile::tempdir().expect("tempdir");
        fs::create_dir_all(dir.path().join("3")).expect("dir");
        let mut full = snapshot(3);
        full.autoinst_log_path = Some("autoinst-log.txt".to_string());
        full.serial_log_excerpt = Some("serial line".to_string());
        full.serial_log_file = Some("serial0.txt".to_string());
        full.serial_log_start_line = Some(1);
        fs::write(
            dir.path().join("3/snapshot.json"),
            serde_json::to_string(&full).expect("json"),
        )
        .expect("write");
        fs::write(
            dir.path().join("3/autoinst-log.txt"),
            "line one\nline two\n",
        )
        .expect("write log");
        let mut images = Assets::<Image>::default();
        let (jobs, warnings) = load_jobs(dir.path(), &mut images).expect("load");
        assert!(warnings.is_empty());
        assert_eq!(jobs[0].log_sources.len(), 2);
        assert_eq!(jobs[0].log_sources[0].file, "autoinst-log.txt");
        assert_eq!(jobs[0].log_sources[0].start_line, Some(1));
        assert!(jobs[0].log_sources[0].label.contains("(full)"));
        assert_eq!(
            jobs[0].log_sources[0].lines,
            vec!["line one".to_string(), "line two".to_string()]
        );
        assert_eq!(jobs[0].log_sources[1].file, "serial0.txt");

        let mut old = snapshot(4);
        old.failing_modules = vec![ocr_core::FailingModule {
            name: "mod".to_string(),
            category: None,
            result: "failed".to_string(),
            details: vec![],
            autoinst_log_excerpt: Some("excerpt line".to_string()),
            autoinst_log_file: Some("autoinst-log.txt".to_string()),
            autoinst_log_start_line: Some(10),
        }];
        old.autoinst_log_path = Some("missing-log.txt".to_string());
        fs::create_dir_all(dir.path().join("4")).expect("dir");
        fs::write(
            dir.path().join("4/snapshot.json"),
            serde_json::to_string(&old).expect("json"),
        )
        .expect("write");
        let (jobs, _) = load_jobs(dir.path(), &mut images).expect("load");
        let old_job = jobs
            .iter()
            .find(|job| job.snapshot.job_id == 4)
            .expect("old job");
        assert_eq!(old_job.log_sources[0].file, "autoinst-log.txt");
        assert_eq!(old_job.log_sources[0].start_line, Some(10));
        assert_eq!(
            old_job.log_sources[0].lines,
            vec!["excerpt line".to_string()]
        );
    }

    #[test]
    fn load_jobs_filtered_selects_one_job() {
        let dir = tempfile::tempdir().expect("tempdir");
        for job_id in [7, 8] {
            fs::create_dir_all(dir.path().join(job_id.to_string())).expect("dir");
            fs::write(
                dir.path().join(job_id.to_string()).join("snapshot.json"),
                serde_json::to_string(&snapshot(job_id)).expect("json"),
            )
            .expect("write");
        }
        let mut images = Assets::<Image>::default();
        let (jobs, warnings) = load_jobs_filtered(dir.path(), &mut images, Some(8)).expect("load");
        assert!(warnings.is_empty());
        assert_eq!(jobs.len(), 1);
        assert_eq!(jobs[0].snapshot.job_id, 8);
        let (all, _) = load_jobs(dir.path(), &mut images).expect("load all");
        assert_eq!(all.len(), 2);
    }
}
