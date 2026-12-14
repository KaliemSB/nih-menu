//! Icons, prepared at the exact size they are drawn at.
//!
//! GPUI scales an image on the GPU with plain linear sampling, so shrinking a 256-pixel
//! application icon to 20 pixels skips most of its pixels and looks jagged. Instead each
//! icon is decoded once and resized here with a Lanczos filter, in premultiplied alpha so
//! transparent edges do not darken, and SVGs are drawn by resvg straight at the size.

use std::path::Path;
use std::sync::Arc;
use std::sync::atomic::{AtomicU32, Ordering};

use gpui_kit::RenderImage;
use image::imageops::{self, FilterType};
use image::{Rgba32FImage, RgbaImage};
use resvg::{tiny_skia, usvg};
use smallvec::smallvec;

/// Application and window icons, in logical pixels: as large as a 32-pixel row allows
/// with some air, since a round icon at 20 pixels has visibly stepped edges.
pub const SIZE: f32 = 24.;

/// The display's scale factor, as bits of an f32: icons are made for it.
static SCALE: AtomicU32 = AtomicU32::new(0x3f80_0000); // 1.0

/// Make icons for this scale factor from now on. Returns whether it changed, in which case
/// icons already made are the wrong size.
pub fn set_scale(scale: f32) -> bool {
    let bits = scale.max(0.5).to_bits();
    SCALE.swap(bits, Ordering::Relaxed) != bits
}

/// The size icons are made at, in device pixels.
pub fn pixels() -> u32 {
    (SIZE * f32::from_bits(SCALE.load(Ordering::Relaxed))).round().max(1.) as u32
}

/// An icon file (PNG, SVG and the other formats the image crate reads), ready to draw.
pub fn load(path: &Path) -> Option<Arc<RenderImage>> {
    let size = pixels();
    let extension = path.extension().and_then(|extension| extension.to_str()).unwrap_or_default();
    let image = if extension.eq_ignore_ascii_case("svg") || extension.eq_ignore_ascii_case("svgz") {
        rasterize(&std::fs::read(path).ok()?, size)?
    } else {
        fit(image::open(path).ok()?.into_rgba8(), size)
    };
    Some(render_image(image))
}

/// An image in straight-alpha RGBA, at any size, ready to draw.
pub fn from_rgba(image: RgbaImage) -> Arc<RenderImage> {
    render_image(fit(image, pixels()))
}

/// Scale `image` to fit a `size` square, keeping its proportions, and center it there.
fn fit(image: RgbaImage, size: u32) -> RgbaImage {
    let (width, height) = image.dimensions();
    if (width, height) == (size, size) {
        return image;
    }
    let scale = size as f32 / width.max(height) as f32;
    let new_width = ((width as f32 * scale).round() as u32).clamp(1, size);
    let new_height = ((height as f32 * scale).round() as u32).clamp(1, size);

    // Resize premultiplied: in straight alpha, the color of transparent pixels (often
    // black) would bleed into the edges.
    let mut premultiplied: Rgba32FImage = image::DynamicImage::ImageRgba8(image).into_rgba32f();
    for pixel in premultiplied.pixels_mut() {
        let alpha = pixel[3];
        pixel[0] *= alpha;
        pixel[1] *= alpha;
        pixel[2] *= alpha;
    }
    // Lanczos when shrinking keeps edges sharp; Catmull-Rom when growing a small icon
    // rings less.
    let filter = if scale < 1. { FilterType::Lanczos3 } else { FilterType::CatmullRom };
    let resized = imageops::resize(&premultiplied, new_width, new_height, filter);

    let mut canvas = RgbaImage::new(size, size);
    let (left, top) = ((size - new_width) / 2, (size - new_height) / 2);
    for (x, y, pixel) in resized.enumerate_pixels() {
        let alpha = pixel[3].clamp(0., 1.);
        let channel = |value: f32| {
            let straight = if alpha > 0. { value / alpha } else { 0. };
            (straight.clamp(0., 1.) * 255.).round() as u8
        };
        let rgba = [channel(pixel[0]), channel(pixel[1]), channel(pixel[2]), (alpha * 255.).round() as u8];
        canvas.put_pixel(left + x, top + y, image::Rgba(rgba));
    }
    canvas
}

/// Draw an SVG to fit a `size` square, centered, in straight-alpha RGBA.
fn rasterize(data: &[u8], size: u32) -> Option<RgbaImage> {
    let tree = usvg::Tree::from_data(data, &usvg::Options::default()).ok()?;
    let (width, height) = (tree.size().width(), tree.size().height());
    let scale = size as f32 / width.max(height);
    let left = (size as f32 - width * scale) / 2.;
    let top = (size as f32 - height * scale) / 2.;
    let mut pixmap = tiny_skia::Pixmap::new(size, size)?;
    let transform = tiny_skia::Transform::from_scale(scale, scale).post_translate(left, top);
    resvg::render(&tree, transform, &mut pixmap.as_mut());
    let mut image = RgbaImage::from_raw(size, size, pixmap.take())?;
    // tiny-skia draws premultiplied.
    for pixel in image.pixels_mut() {
        let alpha = pixel[3];
        if alpha > 0 && alpha < 255 {
            for channel in &mut pixel.0[..3] {
                *channel = ((*channel as u32 * 255 + alpha as u32 / 2) / alpha as u32).min(255) as u8;
            }
        }
    }
    Some(image)
}

/// GPUI draws BGRA.
fn render_image(mut image: RgbaImage) -> Arc<RenderImage> {
    for pixel in image.pixels_mut() {
        pixel.0.swap(0, 2);
    }
    Arc::new(RenderImage::new(smallvec![image::Frame::new(image)]))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn images_are_fitted_and_centered_in_a_square() {
        // A wide opaque red image becomes a centered band, with clear space above and below.
        let wide = RgbaImage::from_pixel(200, 100, image::Rgba([255, 0, 0, 255]));
        let fitted = fit(wide, 20);
        assert_eq!(fitted.dimensions(), (20, 20));
        assert_eq!(fitted.get_pixel(10, 10).0, [255, 0, 0, 255]);
        assert_eq!(fitted.get_pixel(10, 1).0[3], 0);
    }

    #[test]
    fn transparent_edges_keep_their_color() {
        // Red on transparent black: shrinking must not darken the red at the edge.
        let mut image = RgbaImage::new(64, 64);
        for (x, _, pixel) in image.enumerate_pixels_mut() {
            if x >= 32 {
                *pixel = image::Rgba([255, 0, 0, 255]);
            }
        }
        let fitted = fit(image, 20);
        for pixel in fitted.pixels().filter(|pixel| pixel[3] > 20) {
            assert!(pixel[0] > 240 && pixel[1] < 10, "{pixel:?}");
        }
    }

    #[test]
    fn svgs_are_drawn_at_the_size() {
        let svg = br##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 100 100"><rect width="100" height="100" fill="#0000ff"/></svg>"##;
        let image = rasterize(svg, 20).unwrap();
        assert_eq!(image.dimensions(), (20, 20));
        assert_eq!(image.get_pixel(10, 10).0, [0, 0, 255, 255]);
    }
}
