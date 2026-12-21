use std::path::Path;

/// Extensions decoded by the `image` crate with default features.
pub const SUPPORTED_EXTENSIONS: &[&str] = &[
    "jpg", "jpeg", "jpe", "jfif", "png", "gif", "webp", "bmp", "dib", "tif", "tiff", "ico", "tga",
    "qoi", "pnm", "ppm", "pgm", "pbm", "hdr", "exr", "dds", "ff", "avif",
];

pub fn is_supported_image(path: &Path) -> bool {
    path.extension()
        .and_then(|ext| ext.to_str())
        .is_some_and(|ext| {
            SUPPORTED_EXTENSIONS
                .iter()
                .any(|candidate| ext.eq_ignore_ascii_case(candidate))
        })
}

pub fn dialog_extensions() -> Vec<&'static str> {
    SUPPORTED_EXTENSIONS.to_vec()
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::PathBuf;

    #[test]
    fn accepts_common_image_extensions_case_insensitively() {
        assert!(is_supported_image(&PathBuf::from("photo.JPG")));
        assert!(is_supported_image(&PathBuf::from("scan.WebP")));
        assert!(is_supported_image(&PathBuf::from("icon.png")));
    }

    #[test]
    fn rejects_non_image_extensions() {
        assert!(!is_supported_image(&PathBuf::from("notes.txt")));
        assert!(!is_supported_image(&PathBuf::from("archive.zip")));
        assert!(!is_supported_image(&PathBuf::from("no-extension")));
    }
}
