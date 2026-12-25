use std::collections::VecDeque;
use std::path::{Path, PathBuf};

use bevy::asset::RenderAssetUsages;
use bevy::image::Image;
use bevy::prelude::*;
use bevy::render::render_resource::{Extent3d, TextureDimension, TextureFormat};
use ocr_core::{Snapshot, is_llm_comment, load_snapshots_lenient};

use crate::model::{
    LogSource, TimelineStep, failing_screenshot_index, log_sources, needle_for_screenshot,
    serial_log_source, step_entries, timeline_steps,
};
use crate::state::Overlay;

pub const THUMBNAIL_SIZE: (u32, u32) = (320, 240);
pub const MAX_CACHED_IMAGES: usize = 4;

#[derive(Debug, Clone)]
pub struct LoadedImage {
    pub file: String,
    pub handle: Handle<Image>,
    pub size: (u32, u32),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum JobImageKind {
    Screenshot,
    Needle,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct CachedImageKey {
    pub job: usize,
    pub kind: JobImageKind,
    pub index: usize,
}

pub struct JobData {
    pub snapshot: Snapshot,
    pub screenshots: Vec<LoadedImage>,
    pub needles: Vec<LoadedImage>,
    pub log_sources: Vec<LogSource>,
    pub steps: Vec<String>,
    pub timeline: Vec<TimelineStep>,
}

#[derive(Resource)]
pub struct Jobs {
    pub items: Vec<JobData>,
    pub data_dir: PathBuf,
    pub placeholder: Handle<Image>,
    pub placeholder_size: (u32, u32),
    pub monitors: Vec<LoadedImage>,
    pub cache_order: VecDeque<CachedImageKey>,
    pub loaded_log_job: Option<usize>,
}

impl Default for Jobs {
    fn default() -> Self {
        Self {
            items: Vec::new(),
            data_dir: PathBuf::new(),
            placeholder: Handle::default(),
            placeholder_size: (640, 360),
            monitors: Vec::new(),
            cache_order: VecDeque::new(),
            loaded_log_job: None,
        }
    }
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

    pub fn monitor(&self, index: usize) -> Option<&LoadedImage> {
        self.monitors.get(index)
    }

    pub fn full_log_loaded(&self, index: usize) -> bool {
        self.loaded_log_job == Some(index)
    }

    pub fn ensure_log(&mut self, job_index: usize) {
        if self.loaded_log_job == Some(job_index) {
            return;
        }
        self.release_logs();
        let Some(job) = self.items.get_mut(job_index) else {
            return;
        };
        let Some(relative) = job.snapshot.autoinst_log_path.clone() else {
            return;
        };
        let path = self
            .data_dir
            .join(job.snapshot.job_id.to_string())
            .join(&relative);
        let Ok(text) = std::fs::read_to_string(&path) else {
            return;
        };
        let mut sources = vec![LogSource {
            label: format!("{relative} (full)"),
            file: relative,
            start_line: Some(1),
            lines: text.lines().map(ToString::to_string).collect(),
        }];
        if let Some(serial) = serial_log_source(&job.snapshot) {
            sources.push(serial);
        }
        job.log_sources = sources;
        self.loaded_log_job = Some(job_index);
    }

    pub fn release_logs(&mut self) {
        if let Some(index) = self.loaded_log_job.take()
            && let Some(job) = self.items.get_mut(index)
        {
            job.log_sources = log_sources(&job.snapshot);
        }
    }

    pub fn ensure_image(&mut self, key: CachedImageKey, images: &mut Assets<Image>) -> bool {
        let Some(job) = self.items.get(key.job) else {
            return false;
        };
        let entry = match key.kind {
            JobImageKind::Screenshot => job.screenshots.get(key.index),
            JobImageKind::Needle => job.needles.get(key.index),
        };
        let Some(entry) = entry else {
            return false;
        };
        if entry.handle != self.placeholder {
            self.touch_cache(key);
            return true;
        }
        let path = self
            .data_dir
            .join(job.snapshot.job_id.to_string())
            .join(&entry.file);
        let decoded = std::fs::read(&path)
            .ok()
            .and_then(|bytes| decode_png(&bytes));
        let Some(image) = decoded else {
            return false;
        };
        let size = (
            image.texture_descriptor.size.width,
            image.texture_descriptor.size.height,
        );
        let handle = images.add(image);
        if let Some(entry) = self.image_entry_mut(key) {
            entry.handle = handle;
            entry.size = size;
        }
        self.cache_order.push_back(key);
        self.trim_cache(images);
        true
    }

    fn image_entry_mut(&mut self, key: CachedImageKey) -> Option<&mut LoadedImage> {
        let job = self.items.get_mut(key.job)?;
        match key.kind {
            JobImageKind::Screenshot => job.screenshots.get_mut(key.index),
            JobImageKind::Needle => job.needles.get_mut(key.index),
        }
    }

    fn touch_cache(&mut self, key: CachedImageKey) {
        if let Some(position) = self.cache_order.iter().position(|entry| *entry == key) {
            self.cache_order.remove(position);
        }
        self.cache_order.push_back(key);
    }

    fn trim_cache(&mut self, images: &mut Assets<Image>) {
        while self.cache_order.len() > MAX_CACHED_IMAGES {
            let Some(key) = self.cache_order.pop_front() else {
                break;
            };
            self.evict_image(key, images);
        }
    }

    fn evict_image(&mut self, key: CachedImageKey, images: &mut Assets<Image>) {
        let placeholder = self.placeholder.clone();
        let placeholder_size = self.placeholder_size;
        let old = self.image_entry_mut(key).and_then(|entry| {
            if entry.handle == placeholder {
                None
            } else {
                entry.size = placeholder_size;
                Some(std::mem::replace(&mut entry.handle, placeholder.clone()))
            }
        });
        if let Some(handle) = old {
            images.remove(&handle);
        }
    }

    pub fn release_images(&mut self, images: &mut Assets<Image>) {
        while let Some(key) = self.cache_order.pop_front() {
            self.evict_image(key, images);
        }
    }

    pub fn sync_visible_assets(&mut self, images: &mut Assets<Image>, overlay: &Overlay) {
        let request = match overlay {
            Overlay::Inspect(inspect) => {
                Some((inspect.job, inspect.screenshot, inspect.show_needle))
            }
            Overlay::Judge(judge) => Some((judge.job, judge.screenshot, judge.show_needle)),
            Overlay::None | Overlay::Dossier | Overlay::PostSettings { .. } => None,
        };
        let Some((job_index, screenshot, show_needle)) = request else {
            self.release_images(images);
            self.release_logs();
            return;
        };
        let Some(job) = self.items.get(job_index) else {
            self.release_images(images);
            self.release_logs();
            return;
        };
        let key = if show_needle {
            needle_for_screenshot(&job.snapshot, screenshot).map(|index| CachedImageKey {
                job: job_index,
                kind: JobImageKind::Needle,
                index,
            })
        } else if screenshot < job.screenshots.len() {
            Some(CachedImageKey {
                job: job_index,
                kind: JobImageKind::Screenshot,
                index: screenshot,
            })
        } else {
            None
        };
        self.ensure_log(job_index);
        if let Some(key) = key {
            self.ensure_image(key, images);
        }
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

fn decode_thumbnail_png(bytes: &[u8], width: u32, height: u32) -> Option<Image> {
    let dynamic = image::load_from_memory_with_format(bytes, image::ImageFormat::Png).ok()?;
    let thumbnail = dynamic.resize(width, height, image::imageops::FilterType::Triangle);
    let rgba = thumbnail.to_rgba8();
    let (actual_width, actual_height) = rgba.dimensions();
    if actual_width == 0 || actual_height == 0 {
        return None;
    }
    Some(Image::new(
        Extent3d {
            width: actual_width,
            height: actual_height,
            depth_or_array_layers: 1,
        },
        TextureDimension::D2,
        rgba.into_raw(),
        TextureFormat::Rgba8UnormSrgb,
        RenderAssetUsages::RENDER_WORLD | RenderAssetUsages::MAIN_WORLD,
    ))
}

fn placeholder_entry(
    file: &str,
    placeholder: &Handle<Image>,
    placeholder_size: (u32, u32),
) -> LoadedImage {
    LoadedImage {
        file: file.to_string(),
        handle: placeholder.clone(),
        size: placeholder_size,
    }
}

fn load_monitor_image(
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
        .and_then(|bytes| decode_thumbnail_png(&bytes, THUMBNAIL_SIZE.0, THUMBNAIL_SIZE.1));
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
        None => placeholder_entry(file, placeholder, placeholder_size),
    }
}

pub fn load_jobs(
    data_dir: &Path,
    images: &mut Assets<Image>,
) -> Result<(Jobs, Vec<String>), String> {
    load_jobs_filtered(data_dir, images, None)
}

pub fn load_jobs_filtered(
    data_dir: &Path,
    images: &mut Assets<Image>,
    job_id: Option<u64>,
) -> Result<(Jobs, Vec<String>), String> {
    load_jobs_internal(data_dir, images, job_id)
}

pub fn load_jobs_record(
    data_dir: &Path,
    images: &mut Assets<Image>,
) -> Result<(Jobs, Vec<String>), String> {
    load_jobs_internal(data_dir, images, None)
}

fn load_jobs_internal(
    data_dir: &Path,
    images: &mut Assets<Image>,
    job_id: Option<u64>,
) -> Result<(Jobs, Vec<String>), String> {
    let (snapshots, warnings) =
        load_snapshots_lenient(data_dir).map_err(|error| error.to_string())?;
    let placeholder = images.add(placeholder_image());
    let placeholder_size = (640, 360);
    let mut items = Vec::new();
    let mut monitors = Vec::new();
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
        let screenshots = snapshot
            .screenshots
            .iter()
            .map(|file| placeholder_entry(file, &placeholder, placeholder_size))
            .collect();
        let needles = snapshot
            .needle_images
            .iter()
            .map(|file| placeholder_entry(file, &placeholder, placeholder_size))
            .collect();
        let monitor = failing_screenshot_index(&snapshot)
            .and_then(|index| snapshot.screenshots.get(index))
            .map(|file| {
                load_monitor_image(
                    data_dir,
                    snapshot.job_id,
                    file,
                    images,
                    &placeholder,
                    placeholder_size,
                )
            })
            .unwrap_or_else(|| placeholder_entry("", &placeholder, placeholder_size));
        monitors.push(monitor);
        let loaded_log_sources = log_sources(&snapshot);
        let timeline = timeline_steps(&snapshot);
        let steps = step_entries(&snapshot);
        items.push(JobData {
            log_sources: loaded_log_sources,
            steps,
            timeline,
            snapshot,
            screenshots,
            needles,
        });
    }
    Ok((
        Jobs {
            items,
            data_dir: data_dir.to_path_buf(),
            placeholder,
            placeholder_size,
            monitors,
            cache_order: VecDeque::new(),
            loaded_log_job: None,
        },
        warnings,
    ))
}

pub fn fallback_image(images: &mut Assets<Image>) -> Handle<Image> {
    images.add(placeholder_image())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::state::InspectState;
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

    fn write_png(path: &Path, width: u32, height: u32, shade: u8) {
        if let Some(parent) = path.parent() {
            fs::create_dir_all(parent).expect("dir");
        }
        let image = image::RgbaImage::from_fn(width, height, |x, y| {
            image::Rgba([shade, (x % 256) as u8, (y % 256) as u8, 255])
        });
        image.save(path).expect("png");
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
        assert_eq!(jobs.items[0].snapshot.job_id, 1);
        assert_eq!(warnings.len(), 1);
        assert!(warnings[0].contains("2/snapshot.json"));
        assert!(load_jobs(&dir.path().join("missing"), &mut images).is_err());
    }

    #[test]
    fn lazy_logs_load_on_demand_and_restore_excerpts_on_release() {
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
        let (mut jobs, warnings) = load_jobs(dir.path(), &mut images).expect("load");
        assert!(warnings.is_empty());
        assert!(!jobs.full_log_loaded(0));
        assert_eq!(jobs.items[0].log_sources.len(), 1);
        assert_eq!(jobs.items[0].log_sources[0].file, "serial0.txt");
        jobs.ensure_log(0);
        assert!(jobs.full_log_loaded(0));
        assert_eq!(jobs.items[0].log_sources.len(), 2);
        assert_eq!(jobs.items[0].log_sources[0].file, "autoinst-log.txt");
        assert_eq!(jobs.items[0].log_sources[0].start_line, Some(1));
        assert!(jobs.items[0].log_sources[0].label.contains("(full)"));
        assert_eq!(
            jobs.items[0].log_sources[0].lines,
            vec!["line one".to_string(), "line two".to_string()]
        );
        assert_eq!(jobs.items[0].log_sources[1].file, "serial0.txt");
        jobs.release_logs();
        assert!(!jobs.full_log_loaded(0));
        assert_eq!(jobs.items[0].log_sources.len(), 1);
        assert_eq!(jobs.items[0].log_sources[0].file, "serial0.txt");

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
        let (mut jobs, _) = load_jobs(dir.path(), &mut images).expect("load");
        let old_index = jobs.index_of_job_id(4).expect("old job");
        let old_job = &jobs.items[old_index];
        assert_eq!(old_job.log_sources[0].file, "autoinst-log.txt");
        assert_eq!(old_job.log_sources[0].start_line, Some(10));
        assert_eq!(
            old_job.log_sources[0].lines,
            vec!["excerpt line".to_string()]
        );
        jobs.ensure_log(old_index);
        assert!(!jobs.full_log_loaded(old_index));
        assert_eq!(
            jobs.items[old_index].log_sources[0].lines,
            vec!["excerpt line".to_string()]
        );
    }

    #[test]
    fn lazy_images_load_evict_reload_and_handle_missing_assets() {
        let dir = tempfile::tempdir().expect("tempdir");
        fs::create_dir_all(dir.path().join("5")).expect("dir");
        let mut job = snapshot(5);
        let files: Vec<String> = (0..6)
            .map(|index| format!("screenshots/shot-{index}.png"))
            .collect();
        job.screenshots = files.clone();
        job.needle_images = vec!["needles/missing.png".to_string()];
        fs::write(
            dir.path().join("5/snapshot.json"),
            serde_json::to_string(&job).expect("json"),
        )
        .expect("write");
        for (index, file) in files.iter().enumerate() {
            write_png(&dir.path().join("5").join(file), 32, 24, index as u8 * 30);
        }
        let mut images = Assets::<Image>::default();
        let (mut jobs, _) = load_jobs(dir.path(), &mut images).expect("load");
        assert_eq!(jobs.monitors.len(), 1);
        assert_eq!(jobs.monitors[0].size, THUMBNAIL_SIZE);
        let monitor_handle = jobs.monitors[0].handle.clone();
        assert!(images.get(&monitor_handle).is_some());
        assert!(
            jobs.items[0]
                .screenshots
                .iter()
                .all(|image| image.handle == jobs.placeholder)
        );
        let first_key = CachedImageKey {
            job: 0,
            kind: JobImageKind::Screenshot,
            index: 0,
        };
        assert!(jobs.ensure_image(first_key, &mut images));
        let loaded_handle = jobs.items[0].screenshots[0].handle.clone();
        assert_eq!(jobs.items[0].screenshots[0].size, (32, 24));
        assert!(images.get(&loaded_handle).is_some());
        assert!(jobs.ensure_image(first_key, &mut images));
        for index in 1..=MAX_CACHED_IMAGES {
            assert!(jobs.ensure_image(
                CachedImageKey {
                    job: 0,
                    kind: JobImageKind::Screenshot,
                    index,
                },
                &mut images
            ));
        }
        assert!(jobs.items[0].screenshots[0].handle == jobs.placeholder);
        assert!(images.get(&loaded_handle).is_none());
        assert!(jobs.ensure_image(first_key, &mut images));
        assert_ne!(jobs.items[0].screenshots[0].handle, jobs.placeholder);
        let missing_key = CachedImageKey {
            job: 0,
            kind: JobImageKind::Needle,
            index: 0,
        };
        assert!(!jobs.ensure_image(missing_key, &mut images));
        assert_eq!(jobs.items[0].needles[0].handle, jobs.placeholder);
        assert_eq!(jobs.items[0].needles[0].size, jobs.placeholder_size);
        assert!(!jobs.ensure_image(
            CachedImageKey {
                job: 0,
                kind: JobImageKind::Screenshot,
                index: 99,
            },
            &mut images
        ));
        assert!(!jobs.ensure_image(
            CachedImageKey {
                job: 99,
                kind: JobImageKind::Screenshot,
                index: 0,
            },
            &mut images
        ));
        jobs.release_images(&mut images);
        assert!(
            jobs.items[0]
                .screenshots
                .iter()
                .all(|image| image.handle == jobs.placeholder)
        );
        assert!(images.get(&monitor_handle).is_some());
    }

    #[test]
    fn sync_visible_assets_loads_and_releases_screenshot_needle_and_log() {
        let dir = tempfile::tempdir().expect("tempdir");
        fs::create_dir_all(dir.path().join("6")).expect("dir");
        let mut job = snapshot(6);
        job.autoinst_log_path = Some("autoinst-log.txt".to_string());
        job.screenshots = vec!["screenshots/shot.png".to_string()];
        job.needle_images = vec!["needles/needle.png".to_string()];
        fs::write(
            dir.path().join("6/snapshot.json"),
            serde_json::to_string(&job).expect("json"),
        )
        .expect("write");
        write_png(&dir.path().join("6/screenshots/shot.png"), 32, 24, 10);
        write_png(&dir.path().join("6/needles/needle.png"), 20, 16, 20);
        fs::write(dir.path().join("6/autoinst-log.txt"), "full log line\n").expect("log");
        let mut images = Assets::<Image>::default();
        let (mut jobs, _) = load_jobs(dir.path(), &mut images).expect("load");
        let inspect_state = InspectState {
            job: 0,
            screenshot: 0,
            show_needle: false,
            log_source: 0,
            module: 0,
            step: 0,
            log_scroll: None,
            log_jump_line: None,
        };
        let inspect = Overlay::Inspect(inspect_state.clone());
        jobs.sync_visible_assets(&mut images, &inspect);
        assert!(jobs.full_log_loaded(0));
        assert!(jobs.items[0].screenshots[0].handle != jobs.placeholder);
        assert_eq!(jobs.items[0].needles[0].handle, jobs.placeholder);
        let screenshot_handle = jobs.items[0].screenshots[0].handle.clone();
        let needle_inspect = Overlay::Inspect(InspectState {
            show_needle: true,
            ..inspect_state
        });
        jobs.sync_visible_assets(&mut images, &needle_inspect);
        assert!(jobs.items[0].needles[0].handle != jobs.placeholder);
        assert_eq!(jobs.items[0].needles[0].size, (20, 16));
        let needle_handle = jobs.items[0].needles[0].handle.clone();
        assert!(images.get(&screenshot_handle).is_some());
        jobs.sync_visible_assets(&mut images, &Overlay::None);
        assert!(jobs.items[0].needles[0].handle == jobs.placeholder);
        assert!(jobs.items[0].screenshots[0].handle == jobs.placeholder);
        assert!(!jobs.full_log_loaded(0));
        assert!(images.get(&needle_handle).is_none());
        assert!(images.get(&screenshot_handle).is_none());
        jobs.sync_visible_assets(&mut images, &inspect);
        assert!(jobs.items[0].screenshots[0].handle != jobs.placeholder);
        let missing = Overlay::Inspect(InspectState {
            job: 99,
            screenshot: 0,
            show_needle: false,
            log_source: 0,
            module: 0,
            step: 0,
            log_scroll: None,
            log_jump_line: None,
        });
        jobs.sync_visible_assets(&mut images, &missing);
        assert!(jobs.items[0].screenshots[0].handle == jobs.placeholder);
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
        assert_eq!(jobs.items[0].snapshot.job_id, 8);
        let (all, _) = load_jobs(dir.path(), &mut images).expect("load all");
        assert_eq!(all.len(), 2);
    }
}
