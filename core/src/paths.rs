use std::path::{Path, PathBuf};

pub const APP_DIR_NAME: &str = "openqa-control-room";
pub const LOCAL_DATA_DIR: &str = "./data";

pub fn default_data_dir() -> PathBuf {
    let xdg_data_home = std::env::var_os("XDG_DATA_HOME").map(PathBuf::from);
    let home = std::env::var_os("HOME").map(PathBuf::from);
    default_data_dir_from(
        Path::new(LOCAL_DATA_DIR),
        xdg_data_home.as_deref(),
        home.as_deref(),
    )
}

pub fn default_data_dir_from(
    local_data: &Path,
    xdg_data_home: Option<&Path>,
    home: Option<&Path>,
) -> PathBuf {
    if local_data.exists() {
        return local_data.to_path_buf();
    }
    let base = match xdg_data_home {
        Some(path) if !path.as_os_str().is_empty() => path.to_path_buf(),
        _ => home.unwrap_or_else(|| Path::new("")).join(".local/share"),
    };
    base.join(APP_DIR_NAME)
}

pub fn resolve_data_dir(explicit: Option<&Path>) -> PathBuf {
    explicit
        .map(Path::to_path_buf)
        .unwrap_or_else(default_data_dir)
}

pub fn resolve_judgments_path(explicit: Option<&Path>, data_dir: &Path) -> PathBuf {
    explicit
        .map(Path::to_path_buf)
        .unwrap_or_else(|| data_dir.join("judgments.jsonl"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn explicit_data_path_wins() {
        let dir = tempfile::tempdir().expect("tempdir");
        let explicit = dir.path().join("chosen");
        assert_eq!(
            resolve_data_dir(Some(&explicit)),
            explicit,
            "explicit path is selected before defaults"
        );
    }

    #[test]
    fn existing_local_data_dir_keeps_checkout_behavior() {
        let dir = tempfile::tempdir().expect("tempdir");
        let local = dir.path().join("data");
        std::fs::create_dir_all(&local).expect("mkdir");
        let xdg = dir.path().join("xdg");
        let home = dir.path().join("home");
        assert_eq!(
            default_data_dir_from(&local, Some(&xdg), Some(&home)),
            local
        );
    }

    #[test]
    fn missing_local_data_dir_uses_xdg_data_home() {
        let dir = tempfile::tempdir().expect("tempdir");
        let local = dir.path().join("data");
        let xdg = dir.path().join("xdg");
        let home = dir.path().join("home");
        assert_eq!(
            default_data_dir_from(&local, Some(&xdg), Some(&home)),
            xdg.join(APP_DIR_NAME)
        );
    }

    #[test]
    fn missing_or_empty_xdg_data_home_falls_back_to_home() {
        let dir = tempfile::tempdir().expect("tempdir");
        let local = dir.path().join("data");
        let home = dir.path().join("home");
        let expected = home.join(".local/share").join(APP_DIR_NAME);
        assert_eq!(default_data_dir_from(&local, None, Some(&home)), expected);
        assert_eq!(
            default_data_dir_from(&local, Some(Path::new("")), Some(&home)),
            expected
        );
    }

    #[test]
    fn missing_home_falls_back_to_relative_share_dir() {
        let dir = tempfile::tempdir().expect("tempdir");
        let local = dir.path().join("data");
        assert_eq!(
            default_data_dir_from(&local, None, None),
            PathBuf::from(".local/share").join(APP_DIR_NAME)
        );
    }

    #[test]
    fn judgments_path_defaults_into_data_dir() {
        let data = Path::new("/snapshots");
        assert_eq!(
            resolve_judgments_path(None, data),
            data.join("judgments.jsonl")
        );
        let explicit = Path::new("/other/custom.jsonl");
        assert_eq!(
            resolve_judgments_path(Some(explicit), data),
            explicit.to_path_buf()
        );
    }

    #[test]
    fn default_data_dir_reads_environment() {
        let path = default_data_dir();
        assert!(!path.as_os_str().is_empty());
        let resolved = resolve_data_dir(None);
        assert!(!resolved.as_os_str().is_empty());
    }
}
