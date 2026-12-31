//! A PNG that comes inside the program (the mark, the mascot), painted sharp at whatever size it is asked for. The engine
//! stretches images with a linear filter and no mipmaps: one of 256 px painted straight at 24 comes out grainy. So it is
//! shrunk here, once, to the pixels of the screen it will take, with each color weighed by how much it covers so that
//! what is transparent leaves no fringe; it is kept, and painted one pixel of its own to one of the screen.
//!
//! The engine paints an image as strong as it is, unless what holds it says otherwise, and that cannot be said in the
//! moving layer: a fainter one is made of it, in a few steps, and kept too.

use std::sync::Arc;

use gpui_kit::*;
use image::imageops::FilterType;

/// The steps from nothing to all of a fainter one.
const STEPS: u32 = 32;
/// The most that are kept: more than the pictures, sizes and steps of what breathes, unless the screen changes its scale.
const KEPT: usize = 96;

/// Which picture, in how many pixels of the screen and in which step.
type Key = (usize, u32, u32);

/// What has been shrunk already, the oldest first.
#[derive(Default)]
struct Shrunk(Vec<(Key, Arc<RenderImage>)>);

impl Global for Shrunk {}

/// That PNG in a square of that side: as large as fits, centered, and never larger than it is.
pub fn picture(png: &'static [u8], side: Pixels) -> Canvas<()> {
    canvas(|_, _, _| {}, move |zone, _, window, cx| paint(png, zone, 1., window, cx)).size(side).flex_none()
}

/// The same, painted into `zone` while something is painted, that strong: from 0 to 1.
pub fn paint(png: &'static [u8], zone: Bounds<Pixels>, strength: f32, window: &mut Window, cx: &mut App) {
    let scale = window.scale_factor();
    let room = (f32::from(zone.size.width.min(zone.size.height)) * scale).round() as u32;
    let step = (strength.clamp(0., 1.) * STEPS as f32).round() as u32;
    if step == 0 {
        return;
    }
    let Some(image) = kept((png.as_ptr() as usize, room, step), png, window, cx) else { return };
    let taken = image.size(0);
    let (wide, high) = (taken.width.0 as f32, taken.height.0 as f32);
    // Where it starts and how much it takes are whole pixels of the screen: anything else would be blurred.
    let at = |from: Pixels, room: Pixels, taken: f32| px(((f32::from(from) + f32::from(room) / 2.) * scale - taken / 2.).round() / scale);
    let origin = point(at(zone.origin.x, zone.size.width, wide), at(zone.origin.y, zone.size.height, high));
    let held = Bounds::new(origin, size(px(wide / scale), px(high / scale)));
    window.paint_image(held, held, Corners::default(), image, 0, false).ok();
}

fn kept(key: Key, png: &'static [u8], window: &mut Window, cx: &mut App) -> Option<Arc<RenderImage>> {
    if let Some((_, image)) = cx.default_global::<Shrunk>().0.iter().find(|(kept, _)| *kept == key) {
        return Some(image.clone());
    }
    let (of, room, step) = key;
    let pixels = match step {
        STEPS => shrunk(png, room)?,
        _ => {
            let full = kept((of, room, STEPS), png, window, cx)?;
            faint(full.as_bytes(0)?, full.size(0).width.0 as u32, step)?
        }
    };
    let image = Arc::new(RenderImage::new(vec![image::Frame::new(pixels)]));
    let all = &mut cx.default_global::<Shrunk>().0;
    all.push((key, image.clone()));
    if all.len() > KEPT {
        let (_, oldest) = all.remove(0);
        window.drop_image(oldest).ok();
    }
    Some(image)
}

/// Those pixels, covering as much less as the step says.
fn faint(pixels: &[u8], wide: u32, step: u32) -> Option<image::RgbaImage> {
    let mut pixels = pixels.to_vec();
    for pixel in pixels.chunks_exact_mut(4) {
        pixel[3] = ((u32::from(pixel[3]) * step + STEPS / 2) / STEPS) as u8;
    }
    let high = pixels.len() as u32 / (wide.max(1) * 4);
    image::RgbaImage::from_raw(wide, high, pixels)
}

/// The PNG with `room` pixels on its longer side, or its own if it has fewer: blue first and not premultiplied, as the
/// window wants it.
fn shrunk(png: &[u8], room: u32) -> Option<image::RgbaImage> {
    let mut picture = image::load_from_memory_with_format(png, image::ImageFormat::Png).ok()?.into_rgba32f();
    for pixel in picture.pixels_mut() {
        let [red, green, blue, alpha] = pixel.0;
        pixel.0 = [red * alpha, green * alpha, blue * alpha, alpha];
    }
    let (wide, high) = picture.dimensions();
    let longer = wide.max(high);
    if room < longer {
        let side = |own: u32| ((own * room + longer / 2) / longer).max(1);
        picture = image::imageops::resize(&picture, side(wide), side(high), FilterType::CatmullRom);
    }
    Some(image::RgbaImage::from_fn(picture.width(), picture.height(), |x, y| {
        let [red, green, blue, alpha] = picture.get_pixel(x, y).0;
        let covers = (alpha * 255.).round() as u8;
        // Where nothing is covered there is no color to give back.
        let color = |part: f32| if covers == 0 { 0 } else { ((part / alpha).clamp(0., 1.) * 255.).round() as u8 };
        image::Rgba([color(blue), color(green), color(red), covers])
    }))
}

#[cfg(test)]
mod tests {
    use super::shrunk;

    /// A red square with soft edges among transparent green, as editors leave color in what cannot be seen.
    #[test]
    fn what_is_shrunk_comes_out_at_that_size_with_no_fringe_of_what_cannot_be_seen() {
        let drawn = image::RgbaImage::from_fn(64, 64, |x, y| match x.max(y) {
            0..30 => image::Rgba([255, 0, 0, 255]),
            30..34 => image::Rgba([255, 0, 0, 128]),
            _ => image::Rgba([0, 255, 0, 0]),
        });
        let mut png = Vec::new();
        drawn.write_to(&mut std::io::Cursor::new(&mut png), image::ImageFormat::Png).unwrap();
        let small = shrunk(&png, 14).unwrap();
        assert_eq!(small.dimensions(), (14, 14));
        for pixel in small.pixels().filter(|pixel| pixel[3] > 0) {
            // Blue first: all of it red.
            assert_eq!(pixel.0[..3], [0, 0, 255], "{pixel:?}");
        }
        assert_eq!((small.get_pixel(0, 0)[3], small.get_pixel(13, 13)[3]), (255, 0));
        // Never larger than it is.
        assert_eq!(shrunk(&png, 200).unwrap().dimensions(), (64, 64));
    }
}
