//! 缩略图磁盘缓存：同一张图片（路径、大小、修改时间都没变）只解码一次。
//!
//! 每个缩略图一个文件，内容是一个小文件头加原始 RGBA 像素。文件名由路径和缩略图边长哈希得到，
//! 文件头里记录源文件的大小与修改时间；源文件一旦变化，缓存就被视为失效并被覆盖。
//! 任何读写失败都只会退化为“重新生成”，不会影响显示。

use std::fs;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::UNIX_EPOCH;

use image::RgbaImage;

const MAGIC: &[u8; 4] = b"PVT1";
const HEADER_LEN: usize = 4 + 4 + 8 + 8 + 4 + 4 + 4;
/// 缓存目录总大小超过上限时，从最旧的文件开始清理，直到降到目标值以下。
const MAX_CACHE_BYTES: u64 = 512 * 1024 * 1024;
const PRUNE_TARGET_BYTES: u64 = 384 * 1024 * 1024;

/// 源文件的“指纹”，用来判断缓存是否过期。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct SourceStamp {
    len: u64,
    secs: u64,
    nanos: u32,
}

impl SourceStamp {
    pub fn of(path: &Path) -> Option<Self> {
        let meta = fs::metadata(path).ok()?;
        let modified = meta.modified().ok()?.duration_since(UNIX_EPOCH).ok()?;
        Some(Self {
            len: meta.len(),
            secs: modified.as_secs(),
            nanos: modified.subsec_nanos(),
        })
    }
}

pub fn read(path: &Path, max_side: u32, stamp: SourceStamp) -> Option<RgbaImage> {
    let file = cache_file(path, max_side)?;
    let bytes = fs::read(file).ok()?;
    decode(&bytes, max_side, stamp)
}

pub fn write(path: &Path, max_side: u32, stamp: SourceStamp, image: &RgbaImage) {
    let Some(file) = cache_file(path, max_side) else {
        return;
    };
    let Some(dir) = file.parent() else {
        return;
    };
    if fs::create_dir_all(dir).is_err() {
        return;
    }

    // 先写临时文件再改名，避免读到写了一半的缓存。
    static COUNTER: AtomicU64 = AtomicU64::new(0);
    let tmp = dir.join(format!(
        ".tmp-{}-{}",
        std::process::id(),
        COUNTER.fetch_add(1, Ordering::Relaxed)
    ));
    let bytes = encode(max_side, stamp, image);
    let written = fs::File::create(&tmp).and_then(|mut f| f.write_all(&bytes));
    if written.is_err() || fs::rename(&tmp, &file).is_err() {
        let _ = fs::remove_file(&tmp);
    }
}

/// 在后台线程里调用一次即可：缓存过大时清理最旧的文件。
pub fn prune() {
    let Some(dir) = cache_dir() else {
        return;
    };
    let Ok(entries) = fs::read_dir(&dir) else {
        return;
    };

    let mut files = Vec::new();
    let mut total = 0u64;
    for entry in entries.filter_map(|entry| entry.ok()) {
        let Ok(meta) = entry.metadata() else {
            continue;
        };
        if !meta.is_file() {
            continue;
        }
        total += meta.len();
        let modified = meta.modified().unwrap_or(UNIX_EPOCH);
        files.push((modified, meta.len(), entry.path()));
    }
    if total <= MAX_CACHE_BYTES {
        return;
    }

    files.sort_by_key(|(modified, _, _)| *modified);
    for (_, len, path) in files {
        if total <= PRUNE_TARGET_BYTES {
            break;
        }
        if fs::remove_file(path).is_ok() {
            total = total.saturating_sub(len);
        }
    }
}

fn encode(max_side: u32, stamp: SourceStamp, image: &RgbaImage) -> Vec<u8> {
    let mut out = Vec::with_capacity(HEADER_LEN + image.as_raw().len());
    out.extend_from_slice(MAGIC);
    out.extend_from_slice(&max_side.to_le_bytes());
    out.extend_from_slice(&stamp.len.to_le_bytes());
    out.extend_from_slice(&stamp.secs.to_le_bytes());
    out.extend_from_slice(&stamp.nanos.to_le_bytes());
    out.extend_from_slice(&image.width().to_le_bytes());
    out.extend_from_slice(&image.height().to_le_bytes());
    out.extend_from_slice(image.as_raw());
    out
}

fn decode(bytes: &[u8], max_side: u32, stamp: SourceStamp) -> Option<RgbaImage> {
    if bytes.len() < HEADER_LEN || &bytes[..4] != MAGIC {
        return None;
    }
    let u32_at = |offset: usize| u32::from_le_bytes(bytes[offset..offset + 4].try_into().unwrap());
    let u64_at = |offset: usize| u64::from_le_bytes(bytes[offset..offset + 8].try_into().unwrap());

    let cached_side = u32_at(4);
    let cached = SourceStamp {
        len: u64_at(8),
        secs: u64_at(16),
        nanos: u32_at(24),
    };
    let width = u32_at(28);
    let height = u32_at(32);
    if cached_side != max_side || cached != stamp {
        return None;
    }
    if width == 0 || height == 0 || width > max_side || height > max_side {
        return None;
    }
    let pixels = &bytes[HEADER_LEN..];
    if pixels.len() != width as usize * height as usize * 4 {
        return None;
    }
    RgbaImage::from_raw(width, height, pixels.to_vec())
}

fn cache_file(path: &Path, max_side: u32) -> Option<PathBuf> {
    let mut hash = fnv1a(0xcbf2_9ce4_8422_2325, path.as_os_str().as_encoded_bytes());
    hash = fnv1a(hash, &max_side.to_le_bytes());
    Some(cache_dir()?.join(format!("{hash:016x}.thumb")))
}

fn cache_dir() -> Option<PathBuf> {
    let env_dir = |name: &str| {
        std::env::var_os(name)
            .map(PathBuf::from)
            .filter(|dir| dir.is_absolute())
    };

    let base = if cfg!(target_os = "macos") {
        env_dir("HOME")?.join("Library/Caches")
    } else if cfg!(target_os = "windows") {
        env_dir("LOCALAPPDATA")?
    } else {
        env_dir("XDG_CACHE_HOME").or_else(|| env_dir("HOME").map(|home| home.join(".cache")))?
    };
    Some(base.join("PicViewer").join("thumbnails"))
}

/// FNV-1a。不用标准库的 `DefaultHasher`，因为它的结果不保证跨 Rust 版本稳定。
fn fnv1a(mut hash: u64, bytes: &[u8]) -> u64 {
    for byte in bytes {
        hash ^= u64::from(*byte);
        hash = hash.wrapping_mul(0x0000_0100_0000_01b3);
    }
    hash
}

#[cfg(test)]
mod tests {
    use super::*;
    use image::Rgba;

    fn sample() -> RgbaImage {
        RgbaImage::from_pixel(8, 4, Rgba([10, 20, 30, 200]))
    }

    const STAMP: SourceStamp = SourceStamp {
        len: 123,
        secs: 456,
        nanos: 789,
    };

    #[test]
    fn round_trips_pixels() {
        let bytes = encode(96, STAMP, &sample());
        let image = decode(&bytes, 96, STAMP).expect("decode");
        assert_eq!(image, sample());
    }

    #[test]
    fn rejects_changed_source() {
        let bytes = encode(96, STAMP, &sample());
        let changed = SourceStamp { secs: 457, ..STAMP };
        assert!(decode(&bytes, 96, changed).is_none());
        let resized = SourceStamp { len: 124, ..STAMP };
        assert!(decode(&bytes, 96, resized).is_none());
    }

    #[test]
    fn rejects_other_thumbnail_size_and_truncated_data() {
        let bytes = encode(96, STAMP, &sample());
        assert!(decode(&bytes, 128, STAMP).is_none());
        assert!(decode(&bytes[..bytes.len() - 1], 96, STAMP).is_none());
        assert!(decode(b"junk", 96, STAMP).is_none());
    }
}
