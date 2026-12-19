//! Import CF_HDROP files as ordinary clips, without replacing the original drop.
use crate::store::{Clip, Settings};
use anyhow::{Context, Result, ensure};
use image::{DynamicImage, ImageDecoder, ImageReader, RgbaImage};
use std::{
    fs::{self, File},
    io::{Cursor, Read},
    os::windows::fs::MetadataExt,
    path::{Component, Path, Prefix},
};
use windows_sys::Win32::{
    Storage::FileSystem::*,
    System::WindowsProgramming::{DRIVE_CDROM, DRIVE_FIXED, DRIVE_RAMDISK, DRIVE_REMOVABLE},
};

const MIB: u64 = 1024 * 1024;
const MAX_PIXELS: u64 = 40_000_000;
const IMAGES: &[&str] = &[
    "png", "jpg", "jpeg", "jpe", "jfif", "avif", "webp", "gif", "bmp", "tif", "tiff", "ico",
];
const DOCUMENTS: &[&str] = &[
    "txt",
    "text",
    "log",
    "md",
    "mdx",
    "markdown",
    "rst",
    "json",
    "jsonc",
    "jsonl",
    "ndjson",
    "geojson",
    "htm",
    "html",
    "xhtml",
    "xml",
    "svg",
    "css",
    "scss",
    "less",
    "sass",
    "csv",
    "tsv",
    "toml",
    "ini",
    "cfg",
    "conf",
    "properties",
    "yaml",
    "yml",
    "sql",
    "rs",
    "py",
    "js",
    "jsx",
    "mjs",
    "cjs",
    "ts",
    "tsx",
    "vue",
    "svelte",
    "java",
    "c",
    "cpp",
    "h",
    "hpp",
    "cs",
    "go",
    "rb",
    "php",
    "lua",
    "kt",
    "swift",
    "dart",
    "sh",
    "ps1",
    "bat",
    "cmd",
    "srt",
    "vtt",
    "tex",
    "diff",
    "patch",
];

fn is_local(path: &Path) -> bool {
    if !path.is_absolute() {
        return false;
    }
    let Some(Component::Prefix(p)) = path.components().next() else {
        return false;
    };
    let (Prefix::Disk(d) | Prefix::VerbatimDisk(d)) = p.kind() else {
        return false;
    };
    let root = [d as u16, 58, 92, 0];
    matches!(
        unsafe { GetDriveTypeW(root.as_ptr()) },
        DRIVE_FIXED | DRIVE_REMOVABLE | DRIVE_CDROM | DRIVE_RAMDISK
    )
}

pub fn import(path: &Path, s: &Settings) -> Result<Option<Clip>> {
    let ext = path
        .extension()
        .and_then(|v| v.to_str())
        .unwrap_or_default()
        .to_ascii_lowercase();
    let image = s.import_images && IMAGES.contains(&ext.as_str());
    if !(image || s.import_text && DOCUMENTS.contains(&ext.as_str())) || !is_local(path) {
        return Ok(None);
    }
    let max = if image {
        64 * MIB
    } else {
        (s.text_mb * MIB as f64).floor() as u64
    };
    let meta = fs::symlink_metadata(path)?;
    let skip = FILE_ATTRIBUTE_OFFLINE
        | FILE_ATTRIBUTE_RECALL_ON_DATA_ACCESS
        | FILE_ATTRIBUTE_RECALL_ON_OPEN
        | FILE_ATTRIBUTE_REPARSE_POINT;
    if !meta.is_file() || meta.file_attributes() & skip != 0 || meta.len() == 0 || meta.len() > max
    {
        return Ok(None);
    }
    if !is_local(&path.canonicalize()?) {
        return Ok(None);
    }
    // Check before opening and bound the actual read in case a file grows.
    let mut bytes = Vec::with_capacity(meta.len() as usize);
    File::open(path)?.take(max + 1).read_to_end(&mut bytes)?;
    if bytes.is_empty() || bytes.len() as u64 > max {
        return Ok(None);
    }
    if image {
        return Ok(Some(Clip::Image(pixels(&bytes)?)));
    }
    let text = decode_text(&bytes)
        .filter(|t| !t.is_empty() && !t.contains('\0') && t.len() <= 16 * 1024 * 1024);
    Ok(text.map(Clip::Text))
}

fn decode_text(data: &[u8]) -> Option<String> {
    if let Some((encoding, start)) = encoding_rs::Encoding::for_bom(data) {
        return encoding
            .decode_without_bom_handling_and_without_replacement(&data[start..])
            .map(|s| s.into_owned());
    }
    if let Ok(s) = std::str::from_utf8(data) {
        return Some(s.to_owned());
    }
    encoding_rs::GB18030
        .decode_without_bom_handling_and_without_replacement(data)
        .map(|s| s.into_owned())
}

fn dimensions(w: u32, h: u32) -> Result<()> {
    ensure!(
        w > 0 && h > 0 && u64::from(w) * u64::from(h) <= MAX_PIXELS,
        "图片超过 4000 万像素"
    );
    Ok(())
}

fn pixels(data: &[u8]) -> Result<RgbaImage> {
    if data.get(4..8) == Some(b"ftyp") {
        return avif(data);
    }
    let mut decoder = ImageReader::new(Cursor::new(data))
        .with_guessed_format()?
        .into_decoder()?;
    let (w, h) = decoder.dimensions();
    dimensions(w, h)?;
    let orientation = decoder
        .orientation()
        .unwrap_or(image::metadata::Orientation::NoTransforms);
    let mut img = DynamicImage::from_decoder(decoder)?;
    img.apply_orientation(orientation);
    Ok(img.into_rgba8())
}

fn avif(data: &[u8]) -> Result<RgbaImage> {
    use avif_decode::Image;
    {
        let parsed = avif_parse::read_avif(&mut &data[..])?;
        for m in [
            Some(parsed.primary_item_metadata()?),
            parsed.alpha_item_metadata()?,
        ]
        .into_iter()
        .flatten()
        {
            dimensions(m.max_frame_width.get(), m.max_frame_height.get())?;
        }
    }
    macro_rules! rgba {
        ($img:expr,$p:ident,$pixel:expr) => {{
            let (pixels, w, h) = $img.into_contiguous_buf();
            let mut result = Vec::<u8>::with_capacity(w * h * 4);
            for $p in pixels {
                result.extend_from_slice(&$pixel)
            }
            RgbaImage::from_raw(w as u32, h as u32, result).context("无效的 AVIF 像素")
        }};
    }
    let byte = |x: u16| ((u32::from(x) + 128) / 257) as u8;
    match avif_decode::Decoder::from_avif(data)?.to_image()? {
        Image::Rgb8(i) => rgba!(i, p, [p.r, p.g, p.b, 255]),
        Image::Rgba8(i) => rgba!(i, p, [p.r, p.g, p.b, p.a]),
        Image::Rgb16(i) => rgba!(i, p, [byte(p.r), byte(p.g), byte(p.b), 255]),
        Image::Rgba16(i) => rgba!(i, p, [byte(p.r), byte(p.g), byte(p.b), byte(p.a)]),
        Image::Gray8(i) => rgba!(i, p, [p.value(), p.value(), p.value(), 255]),
        Image::Gray16(i) => rgba!(
            i,
            p,
            [byte(p.value()), byte(p.value()), byte(p.value()), 255]
        ),
    }
}
