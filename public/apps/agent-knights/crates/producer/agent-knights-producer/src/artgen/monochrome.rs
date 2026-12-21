//! Deterministic grayscale enforcement for generated manga art.
//!
//! The image model sometimes leaks color from the full-color card art
//! references despite the black-and-white prompt. Screentone manga should be
//! monochrome, so generated sheets/panels get converted to Luma before saving
//! (and cached files are healed in place).

use std::{fs, io::Cursor, path::Path};

use agent_knights_artifacts::sniff_image_mime;
use anyhow::{Context, Result};
use image::{DynamicImage, ImageFormat, codecs::jpeg::JpegEncoder};

/// Channel spread below this is JPEG chroma noise, not intentional color.
const CHROMA_TOLERANCE: u8 = 16;
const JPEG_QUALITY: u8 = 92;

pub struct MonochromeImage {
    pub bytes: Vec<u8>,
    pub mime_type: &'static str,
}

/// Decode an image; return grayscale-encoded bytes if it has real color,
/// otherwise `None` so already-monochrome files stay untouched.
pub fn to_monochrome_if_needed(bytes: &[u8]) -> Result<Option<MonochromeImage>> {
    let image = image::load_from_memory(bytes).context("decode generated image for grayscale enforcement")?;
    if !has_color(&image) {
        return Ok(None);
    }

    let is_png = sniff_image_mime(bytes) == Some("image/png");
    let gray = DynamicImage::ImageLuma8(image.to_luma8());
    let mut cursor = Cursor::new(Vec::new());
    let mime_type = if is_png {
        gray.write_to(&mut cursor, ImageFormat::Png)
            .context("encode monochrome PNG")?;
        "image/png"
    } else {
        let mut encoder = JpegEncoder::new_with_quality(&mut cursor, JPEG_QUALITY);
        encoder.encode_image(&gray).context("encode monochrome JPEG")?;
        "image/jpeg"
    };
    Ok(Some(MonochromeImage {
        bytes: cursor.into_inner(),
        mime_type,
    }))
}

/// Convert a cached generated image on disk if it has color.
pub fn enforce_monochrome_file(path: &Path) -> Result<()> {
    let bytes = fs::read(path).with_context(|| format!("read cached image {}", path.display()))?;
    let Some(mono) = to_monochrome_if_needed(&bytes).with_context(|| format!("check monochrome for {}", path.display()))? else {
        return Ok(());
    };
    fs::write(path, &mono.bytes).with_context(|| format!("write monochrome image {}", path.display()))?;
    Ok(())
}

fn has_color(image: &DynamicImage) -> bool {
    image.to_rgb8().pixels().any(|pixel| {
        let [red, green, blue] = pixel.0;
        let max = red.max(green).max(blue);
        let min = red.min(green).min(blue);
        max - min > CHROMA_TOLERANCE
    })
}

#[cfg(test)]
mod tests {
    use image::{Rgb, RgbImage};

    use super::*;

    fn png_bytes(color: Rgb<u8>) -> Vec<u8> {
        let image = RgbImage::from_pixel(4, 4, color);
        let mut cursor = Cursor::new(Vec::new());
        DynamicImage::ImageRgb8(image)
            .write_to(&mut cursor, ImageFormat::Png)
            .unwrap();
        cursor.into_inner()
    }

    #[test]
    fn colored_images_are_converted_to_grayscale_png() {
        let colored = png_bytes(Rgb([220, 30, 40]));
        let mono = to_monochrome_if_needed(&colored)
            .unwrap()
            .expect("colored image should convert");
        assert_eq!(mono.mime_type, "image/png");
        assert_eq!(sniff_image_mime(&mono.bytes), Some("image/png"));
        let decoded = image::load_from_memory(&mono.bytes).unwrap();
        assert!(!has_color(&decoded));
        let pixel = decoded.to_rgb8().get_pixel(0, 0).0;
        assert_eq!(pixel[0], pixel[1]);
        assert_eq!(pixel[1], pixel[2]);
    }

    #[test]
    fn grayscale_images_are_left_byte_identical() {
        let gray = png_bytes(Rgb([128, 128, 128]));
        assert!(to_monochrome_if_needed(&gray).unwrap().is_none());
        let near_gray = png_bytes(Rgb([128, 135, 130]));
        assert!(to_monochrome_if_needed(&near_gray).unwrap().is_none());
    }

    #[test]
    fn enforce_monochrome_file_rewrites_only_colored_files() {
        let dir = std::env::temp_dir().join(format!("agent-knights-mono-{}", std::process::id()));
        fs::create_dir_all(&dir).unwrap();
        let colored_path = dir.join("colored.png");
        let colored = png_bytes(Rgb([10, 200, 80]));
        fs::write(&colored_path, &colored).unwrap();
        enforce_monochrome_file(&colored_path).unwrap();
        let converted = fs::read(&colored_path).unwrap();
        assert_ne!(converted, colored);
        assert!(!has_color(&image::load_from_memory(&converted).unwrap()));

        let gray_path = dir.join("gray.png");
        let gray = png_bytes(Rgb([64, 64, 64]));
        fs::write(&gray_path, &gray).unwrap();
        enforce_monochrome_file(&gray_path).unwrap();
        assert_eq!(fs::read(&gray_path).unwrap(), gray);
        let _ = fs::remove_dir_all(&dir);
    }
}
