//! Image decoding, compositing, trimming and saving.

use std::io::Cursor;
use std::path::Path;

use image::imageops::FilterType;
use image::{DynamicImage, ImageFormat, ImageReader, Rgba, RgbaImage};

use crate::color::Rgba as Color;
use crate::error::{Error, Result};
use crate::{MAX_IMAGE_DIMENSION, MAX_IMAGE_PIXELS};

/// Decode an image after checking its dimensions from the header, so a
/// decompression bomb is rejected before it can allocate the full buffer.
pub fn open_image(data: &[u8]) -> Result<RgbaImage> {
    let (width, height) = ImageReader::new(Cursor::new(data))
        .with_guessed_format()?
        .into_dimensions()?;
    if width > MAX_IMAGE_DIMENSION
        || height > MAX_IMAGE_DIMENSION
        || u64::from(width) * u64::from(height) > MAX_IMAGE_PIXELS
    {
        return Err(Error::ImageTooLarge { width, height });
    }
    let image = ImageReader::new(Cursor::new(data))
        .with_guessed_format()?
        .decode()?;
    Ok(image.to_rgba8())
}

/// A fully transparent canvas.
pub fn transparent(size: u32) -> RgbaImage {
    RgbaImage::from_pixel(size, size, Rgba(Color::TRANSPARENT.to_array()))
}

/// A solid-colour canvas.
pub fn solid(size: u32, colour: Color) -> RgbaImage {
    RgbaImage::from_pixel(size, size, Rgba(colour.to_array()))
}

/// Resize to an exact size (used where the legacy code distorted layers).
pub fn resize(image: &RgbaImage, width: u32, height: u32) -> RgbaImage {
    image::DynamicImage::ImageRgba8(image.clone())
        .resize_exact(width, height, FilterType::Lanczos3)
        .to_rgba8()
}

/// Alpha-composite `src` onto `dst` at an offset, straight-alpha source-over.
pub fn alpha_composite(dst: &mut RgbaImage, src: &RgbaImage, offset_x: i64, offset_y: i64) {
    for (x, y, pixel) in src.enumerate_pixels() {
        let target_x = x as i64 + offset_x;
        let target_y = y as i64 + offset_y;
        if target_x < 0
            || target_y < 0
            || target_x >= i64::from(dst.width())
            || target_y >= i64::from(dst.height())
        {
            continue;
        }
        blend_pixel(dst.get_pixel_mut(target_x as u32, target_y as u32), pixel);
    }
}

/// Composite two equally sized images.
pub fn alpha_composite_full(dst: &mut RgbaImage, src: &RgbaImage) {
    alpha_composite(dst, src, 0, 0);
}

fn blend_pixel(dst: &mut Rgba<u8>, src: &Rgba<u8>) {
    let source_alpha = f32::from(src[3]) / 255.0;
    if source_alpha <= 0.0 {
        return;
    }
    let destination_alpha = f32::from(dst[3]) / 255.0;
    let out_alpha = source_alpha + destination_alpha * (1.0 - source_alpha);
    if out_alpha <= 0.0 {
        *dst = Rgba([0, 0, 0, 0]);
        return;
    }
    for channel in 0..3 {
        let value = (f32::from(src[channel]) * source_alpha
            + f32::from(dst[channel]) * destination_alpha * (1.0 - source_alpha))
            / out_alpha;
        dst[channel] = value.round().clamp(0.0, 255.0) as u8;
    }
    dst[3] = (out_alpha * 255.0).round().clamp(0.0, 255.0) as u8;
}

/// Trim transparent borders, scale to fit `size`, and centre on a transparent
/// square. Returns `None` for a fully transparent image.
pub fn fit_icon(image: &RgbaImage, size: u32) -> Option<RgbaImage> {
    let min_alpha = image.pixels().map(|pixel| pixel[3]).min().unwrap_or(255);
    let trimmed = if min_alpha < 255 {
        let mut min_x = image.width();
        let mut min_y = image.height();
        let mut max_x = 0;
        let mut max_y = 0;
        let mut found = false;
        for (x, y, pixel) in image.enumerate_pixels() {
            if pixel[3] > 0 {
                found = true;
                min_x = min_x.min(x);
                min_y = min_y.min(y);
                max_x = max_x.max(x);
                max_y = max_y.max(y);
            }
        }
        if !found {
            return None;
        }
        image::imageops::crop_imm(image, min_x, min_y, max_x - min_x + 1, max_y - min_y + 1)
            .to_image()
    } else {
        image.clone()
    };

    let thumbnail = image::DynamicImage::ImageRgba8(trimmed)
        .resize(size, size, FilterType::Lanczos3)
        .to_rgba8();
    let mut canvas = transparent(size);
    let offset_x = (size.saturating_sub(thumbnail.width())) / 2;
    let offset_y = (size.saturating_sub(thumbnail.height())) / 2;
    alpha_composite(
        &mut canvas,
        &thumbnail,
        i64::from(offset_x),
        i64::from(offset_y),
    );
    Some(canvas)
}

/// Save as PNG regardless of the destination suffix.
pub fn save_png(image: &RgbaImage, path: &Path) -> Result<()> {
    DynamicImage::ImageRgba8(image.clone())
        .save_with_format(path, ImageFormat::Png)
        .map_err(Error::Image)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rejects_oversized_dimensions_before_decoding() {
        let mut buffer = Cursor::new(Vec::new());
        let width = MAX_IMAGE_DIMENSION + 1;
        let image = RgbaImage::from_pixel(width, 1, Rgba([0, 0, 0, 255]));
        DynamicImage::ImageRgba8(image)
            .write_to(&mut buffer, ImageFormat::Png)
            .unwrap();
        assert!(matches!(
            open_image(buffer.get_ref()),
            Err(Error::ImageTooLarge { .. })
        ));
    }

    #[test]
    fn fit_icon_rejects_transparent_image() {
        let image = transparent(10);
        assert!(fit_icon(&image, 64).is_none());
    }

    #[test]
    fn fit_icon_centres_inside_square() {
        let image = RgbaImage::from_pixel(10, 5, Rgba([255, 0, 0, 255]));
        let result = fit_icon(&image, 100).unwrap();
        assert_eq!(result.dimensions(), (100, 100));
        assert_eq!(result.get_pixel(50, 50), &Rgba([255, 0, 0, 255]));
        assert_eq!(result.get_pixel(2, 2), &Rgba([0, 0, 0, 0]));
    }

    #[test]
    fn compositing_uses_source_over() {
        let mut canvas = solid(
            2,
            Color {
                r: 255,
                g: 0,
                b: 0,
                a: 255,
            },
        );
        let overlay = solid(
            2,
            Color {
                r: 0,
                g: 0,
                b: 255,
                a: 128,
            },
        );
        alpha_composite_full(&mut canvas, &overlay);
        let pixel = canvas.get_pixel(0, 0);
        assert!(pixel[3] > 250);
        assert!(pixel[0] > 100 && pixel[2] > 100);
    }
}
