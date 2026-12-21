use std::path::Path;

use eframe::egui::ColorImage;
use image::{DynamicImage, GenericImageView, ImageReader, RgbaImage};

use crate::thumb_cache::{self, SourceStamp};

pub const THUMBNAIL_MAX_SIDE: u32 = 96;

/// 解码完成、可以直接上传为纹理的整张图片。
pub struct LoadedImage {
    pub image: ColorImage,
    pub has_alpha: bool,
}

/// 解码整张图片。耗时操作（解码、像素格式转换、透明度检测）都在这里完成，应当在后台线程调用。
pub fn load_full_image(path: &Path) -> Result<LoadedImage, String> {
    let image = decode_dynamic(path)?;
    let has_alpha = image.color().has_alpha();
    let rgba = image.into_rgba8();
    let has_alpha = has_alpha && rgba.pixels().any(|pixel| pixel.0[3] < 255);
    Ok(LoadedImage {
        image: rgba_to_color_image(&rgba),
        has_alpha,
    })
}

/// 读取缩略图：优先使用磁盘缓存，未命中时解码并写入缓存。
pub fn load_thumbnail_cached(path: &Path, max_side: u32) -> Result<ColorImage, String> {
    let stamp = SourceStamp::of(path);
    if let Some(stamp) = stamp
        && let Some(cached) = thumb_cache::read(path, max_side, stamp)
    {
        return Ok(rgba_to_color_image(&cached));
    }

    let thumbnail = make_thumbnail(path, max_side)?;
    if let Some(stamp) = stamp {
        thumb_cache::write(path, max_side, stamp, &thumbnail);
    }
    Ok(rgba_to_color_image(&thumbnail))
}

fn make_thumbnail(path: &Path, max_side: u32) -> Result<RgbaImage, String> {
    let image = decode_dynamic(path)?;
    let (width, height) = image.dimensions();
    let thumbnail = if width <= max_side && height <= max_side {
        image
    } else {
        // `thumbnail` 会先整数倍快速缩小再精细缩放，对大图比 `resize` 快得多。
        image.thumbnail(max_side, max_side)
    };
    Ok(thumbnail.into_rgba8())
}

fn decode_dynamic(path: &Path) -> Result<DynamicImage, String> {
    let reader = ImageReader::open(path).map_err(|err| crate::tr!("无法读取文件: {err}", err = err))?;
    let reader = reader
        .with_guessed_format()
        .map_err(|err| crate::tr!("无法识别图片格式: {err}", err = err))?;
    reader
        .decode()
        .map_err(|err| crate::tr!("无法解码图片: {err}", err = err))
}

fn rgba_to_color_image(rgba: &RgbaImage) -> ColorImage {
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

        let loaded = load_full_image(&path).expect("decode");
        assert_eq!(loaded.image.resolution(), [40, 20]);
        assert!(!loaded.has_alpha);

        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn thumbnail_fits_inside_max_side() {
        let dir = std::env::temp_dir().join("picviewer-decode-thumb");
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        let path = dir.join("wide.png");
        write_png(&path, 300, 100);

        let image = rgba_to_color_image(&make_thumbnail(&path, THUMBNAIL_MAX_SIDE).expect("thumbnail"));
        let [width, height] = image.resolution();
        assert!(width <= THUMBNAIL_MAX_SIDE as usize);
        assert!(height <= THUMBNAIL_MAX_SIDE as usize);
        assert_eq!(width, THUMBNAIL_MAX_SIDE as usize);

        let _ = fs::remove_dir_all(&dir);
    }
}
