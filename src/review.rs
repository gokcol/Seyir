//! Store-only, local invitation. No usage log or network request.
use std::{
    fs,
    path::Path,
    time::{Duration, SystemTime},
};

#[derive(Clone, Copy, PartialEq, Eq, Default, Debug)]
pub(crate) enum Review {
    #[default]
    Unavailable,
    Available,
    Due,
}

impl Review {
    #[cfg(windows)]
    pub(crate) fn detect() -> Self {
        if !crate::updates::store_install() {
            return Self::Unavailable;
        }
        crate::path_list::config_path("review-started")
            .map_or(Self::Available, |p| Self::at(&p, SystemTime::now()))
    }

    fn at(start: &Path, now: SystemTime) -> Self {
        let Some(parent) = start.parent() else {
            return Self::Available;
        };
        if fs::create_dir_all(parent).is_err() || fs::File::create_new(start).is_ok() {
            return Self::Available;
        }
        let elapsed = fs::metadata(start)
            .and_then(|m| m.modified())
            .ok()
            .and_then(|time| now.duration_since(time).ok())
            .unwrap_or_default();
        if elapsed >= Duration::from_secs(7 * 86400)
            && !start.with_file_name("review-dismissed").exists()
        {
            Self::Due
        } else {
            Self::Available
        }
    }

    #[cfg(windows)]
    pub(crate) fn dismiss(&mut self) {
        *self = Self::Available;
        if let Some(path) = crate::path_list::config_path("review-dismissed") {
            let _ = fs::File::create_new(path);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn reviews_wait_a_week_and_respect_dismissal() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("review-started");
        assert_eq!(Review::default(), Review::Unavailable);
        assert_eq!(Review::at(&path, SystemTime::now()), Review::Available);
        let start = fs::metadata(&path).unwrap().modified().unwrap();
        assert_eq!(
            Review::at(&path, start + Duration::from_secs(604799)),
            Review::Available
        );
        let later = start + Duration::from_secs(604800);
        assert_eq!(Review::at(&path, later), Review::Due);
        fs::File::create_new(dir.path().join("review-dismissed")).unwrap();
        assert_eq!(Review::at(&path, later), Review::Available);
    }
}
