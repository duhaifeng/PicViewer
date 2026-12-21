use std::path::Path;

use eframe::egui::ColorImage;
use image::imageops::FilterType;
use image::{DynamicImage, GenericImageView, ImageReader};

pub const THUMBNAIL_MAX_SIDE: u32 = 96;

pub fn load_color_image(path: &Path) -> Result<ColorImage, String> {
    let image = decode_dynamic(path)?;
    Ok(dynamic_to_color_image(&image))
}

pub fn load_thumbnail(path: &Path, max_side: u32) -> Result<ColorImage, String> {
    let image = decode_dynamic(path)?;
    let (width, height) = image.dimensions();
    let thumbnail = if width <= max_side && height <= max_side {
        image
    } else {
        image.resize(max_side, max_side, FilterType::Triangle)
    };
    Ok(dynamic_to_color_image(&thumbnail))
}

fn decode_dynamic(path: &Path) -> Result<DynamicImage, String> {
    let reader = ImageReader::open(path).map_err(|err| format!("无法读取文件: {err}"))?;
    let reader = reader
        .with_guessed_format()
        .map_err(|err| format!("无法识别图片格式: {err}"))?;
    reader
        .decode()
        .map_err(|err| format!("无法解码图片: {err}"))
}

fn dynamic_to_color_image(image: &DynamicImage) -> ColorImage {
    let rgba = image.to_rgba8();
    let size = [rgba.width() as usize, rgba.height() as usize];
    ColorImage::from_rgba_unmultiplied(size, rgba.as_raw())
}

#[cfg(test)]
mod tests {
    use super::*;
    use image::{ImageBuffer, Rgba};
    use std::fs;

    fn write_png(path: &Path, width: u32, height: u32) {
        let buffer: ImageBuffer<Rgba<u8>, Vec<u8>> =
            ImageBuffer::from_pixel(width, height, Rgba([32, 96, 160, 255]));
        buffer.save(path).expect("write png");
    }

    #[test]
    fn loads_png_as_color_image() {
        let dir = std::env::temp_dir().join("picviewer-decode-load");
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        let path = dir.join("sample.png");
        write_png(&path, 40, 20);

        let image = load_color_image(&path).expect("decode");
        assert_eq!(image.resolution(), [40, 20]);

        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn thumbnail_fits_inside_max_side() {
        let dir = std::env::temp_dir().join("picviewer-decode-thumb");
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        let path = dir.join("wide.png");
        write_png(&path, 300, 100);

        let image = load_thumbnail(&path, THUMBNAIL_MAX_SIDE).expect("thumbnail");
        let [width, height] = image.resolution();
        assert!(width <= THUMBNAIL_MAX_SIDE as usize);
        assert!(height <= THUMBNAIL_MAX_SIDE as usize);
        assert_eq!(width, THUMBNAIL_MAX_SIDE as usize);

        let _ = fs::remove_dir_all(&dir);
    }
}
