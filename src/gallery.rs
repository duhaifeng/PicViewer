use std::fs;
use std::path::{Path, PathBuf};

use crate::formats::is_supported_image;

pub fn scan_siblings(path: &Path) -> Vec<PathBuf> {
    let Some(parent) = path.parent() else {
        return fallback_single(path);
    };

    let entries = match fs::read_dir(parent) {
        Ok(entries) => entries,
        Err(_) => return fallback_single(path),
    };

    let mut files: Vec<PathBuf> = entries
        .filter_map(|entry| entry.ok())
        .map(|entry| entry.path())
        .filter(|candidate| candidate.is_file() && is_supported_image(candidate))
        .collect();

    files.sort_by(|left, right| compare_file_names(left, right));

    if files.is_empty() {
        return fallback_single(path);
    }

    if index_of(&files, path).is_none() && path.is_file() {
        files.push(path.to_path_buf());
        files.sort_by(|left, right| compare_file_names(left, right));
    }

    files
}

pub fn index_of(files: &[PathBuf], path: &Path) -> Option<usize> {
    files
        .iter()
        .position(|candidate| same_path(candidate, path))
}

pub fn same_path(left: &Path, right: &Path) -> bool {
    match (left.canonicalize(), right.canonicalize()) {
        (Ok(left), Ok(right)) => left == right,
        _ => left == right,
    }
}

fn fallback_single(path: &Path) -> Vec<PathBuf> {
    if path.is_file() {
        vec![path.to_path_buf()]
    } else {
        Vec::new()
    }
}

fn compare_file_names(left: &Path, right: &Path) -> std::cmp::Ordering {
    let left_name = left
        .file_name()
        .map(|name| name.to_string_lossy().to_lowercase())
        .unwrap_or_default();
    let right_name = right
        .file_name()
        .map(|name| name.to_string_lossy().to_lowercase())
        .unwrap_or_default();
    left_name.cmp(&right_name).then_with(|| left.cmp(right))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs::File;

    fn touch(path: &Path) {
        File::create(path).unwrap();
    }

    #[test]
    fn lists_only_supported_images_sorted_by_name() {
        let dir = std::env::temp_dir().join("picviewer-gallery-scan");
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();

        touch(&dir.join("b.png"));
        touch(&dir.join("A.JPG"));
        touch(&dir.join("notes.txt"));
        touch(&dir.join("c.webp"));
        fs::create_dir(dir.join("nested")).unwrap();

        let files = scan_siblings(&dir.join("b.png"));
        let names: Vec<String> = files
            .iter()
            .map(|path| path.file_name().unwrap().to_string_lossy().into_owned())
            .collect();

        assert_eq!(names, vec!["A.JPG", "b.png", "c.webp"]);
        assert_eq!(index_of(&files, &dir.join("b.png")), Some(1));

        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn keeps_opened_file_when_directory_scan_misses_it() {
        let dir = std::env::temp_dir().join("picviewer-gallery-keep");
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();

        let opened = dir.join("photo.custom");
        touch(&opened);
        touch(&dir.join("other.png"));

        let files = scan_siblings(&opened);
        assert!(index_of(&files, &opened).is_some());
        assert!(files.iter().any(|path| path.ends_with("other.png")));

        let _ = fs::remove_dir_all(&dir);
    }
}
