//! A PNG that comes inside the program (the mark, the mascot), painted sharp at whatever size it is asked for. The engine
//! stretches images with a linear filter and no mipmaps: one of 256 px painted straight at 24 comes out grainy. So it is
//! shrunk here, once, to the pixels of the screen it will take, with each color weighed by how much it covers so that
//! what is transparent leaves no fringe; it is kept, and painted one pixel of its own to one of the screen.
//!
//! Two things are made of the pictures too: what of one covers fully, to lay over another of the same outline, and the
//! light one has that another does not (`Picture`).
//!
//! The engine paints an image as strong as it is, unless what holds it says otherwise, and that cannot be said in the
//! moving layer: a fainter one is made of it, in a few steps, and kept too.

use std::sync::Arc;

use gpui_kit::*;
use image::imageops::FilterType;

use crate::motion::suave;

/// The steps from nothing to all of a fainter one.
const STEPS: u32 = 32;
/// The most that are kept: more than the pictures, sizes and steps of what breathes, unless the screen changes its scale.
const KEPT: usize = 96;

/// What is painted: a PNG, or something made of one or two.
#[derive(Clone, Copy)]
pub enum Picture {
    /// The PNG as it is.
    Whole(&'static [u8]),
    /// Only what of it covers fully: laid over one of the same outline, the soft rim is not covered twice.
    Inside(&'static [u8]),
    /// The light that `lit` has and `rest` does not: clear where they are alike and where `rest` does not cover fully.
    Light { rest: &'static [u8], lit: &'static [u8] },
}

/// How far apart, in the channel where they are farthest, a pixel of two pictures is no light at all, and all light.
const ALIKE: f32 = 14.;
const UNLIKE: f32 = 44.;

/// Which picture, in how many pixels of the screen and in which step.
type Key = ((u8, usize, usize), u32, u32);

/// What has been made already, the oldest first. One that cannot be read is kept too, as nothing, so that it is not tried
/// again at every paint.
#[derive(Default)]
struct Shrunk(Vec<(Key, Option<Arc<RenderImage>>)>);

impl Global for Shrunk {}

impl Picture {
    fn which(self) -> (u8, usize, usize) {
        let at = |png: &[u8]| png.as_ptr() as usize;
        match self {
            Self::Whole(png) => (0, at(png), 0),
            Self::Inside(png) => (1, at(png), 0),
            Self::Light { rest, lit } => (2, at(lit), at(rest)),
        }
    }

    /// Its pixels with `room` on the longer side, blue first.
    fn made(self, room: u32) -> Option<image::RgbaImage> {
        match self {
            Self::Whole(png) => Some(shrunk(&read(png)?, room)),
            Self::Inside(png) => {
                let mut inside = shrunk(&read(png)?, room);
                inside.pixels_mut().filter(|pixel| pixel[3] < 255).for_each(|pixel| pixel[3] = 0);
                Some(inside)
            }
            Self::Light { rest, lit } => Some(shrunk(&light(&read(rest)?, &read(lit)?)?, room)),
        }
    }
}

/// It in a square of that side: as large as fits, centered, and never larger than it is.
pub fn picture(what: Picture, side: Pixels) -> Canvas<()> {
    canvas(|_, _, _| {}, move |zone, _, window, cx| paint(what, zone, 1., window, cx)).size(side).flex_none()
}

/// The same, painted into `zone` while something is painted, that strong: from 0 to 1.
pub fn paint(what: Picture, zone: Bounds<Pixels>, strength: f32, window: &mut Window, cx: &mut App) {
    let scale = window.scale_factor();
    let room = (f32::from(zone.size.width.min(zone.size.height)) * scale).round() as u32;
    let step = (strength.clamp(0., 1.) * STEPS as f32).round() as u32;
    if step == 0 {
        return;
    }
    let Some(image) = kept(what, room, step, window, cx) else { return };
    let taken = image.size(0);
    let (wide, high) = (taken.width.0 as f32, taken.height.0 as f32);
    // Where it starts and how much it takes are whole pixels of the screen: anything else would be blurred.
    let at = |from: Pixels, room: Pixels, taken: f32| px(((f32::from(from) + f32::from(room) / 2.) * scale - taken / 2.).round() / scale);
    let origin = point(at(zone.origin.x, zone.size.width, wide), at(zone.origin.y, zone.size.height, high));
    let held = Bounds::new(origin, size(px(wide / scale), px(high / scale)));
    window.paint_image(held, held, Corners::default(), image, 0, false).ok();
}

fn kept(what: Picture, room: u32, step: u32, window: &mut Window, cx: &mut App) -> Option<Arc<RenderImage>> {
    let key = (what.which(), room, step);
    if let Some((_, image)) = cx.default_global::<Shrunk>().0.iter().find(|(kept, _)| *kept == key) {
        return image.clone();
    }
    let pixels = match step {
        STEPS => what.made(room),
        _ => kept(what, room, STEPS, window, cx)
            .and_then(|full| faint(full.as_bytes(0)?, full.size(0).width.0 as u32, step)),
    };
    let image = pixels.map(|pixels| Arc::new(RenderImage::new(vec![image::Frame::new(pixels)])));
    let all = &mut cx.default_global::<Shrunk>().0;
    all.push((key, image.clone()));
    if all.len() > KEPT
        && let (_, Some(oldest)) = all.remove(0)
    {
        window.drop_image(oldest).ok();
    }
    image
}

fn read(png: &[u8]) -> Option<image::RgbaImage> {
    Some(image::load_from_memory_with_format(png, image::ImageFormat::Png).ok()?.into_rgba8())
}

/// `lit` where it is unlike `rest`, the more the farther apart, with a soft step between. Nothing if their sizes differ.
fn light(rest: &image::RgbaImage, lit: &image::RgbaImage) -> Option<image::RgbaImage> {
    (rest.dimensions() == lit.dimensions()).then(|| {
        image::RgbaImage::from_fn(lit.width(), lit.height(), |x, y| {
            let (under, over) = (rest.get_pixel(x, y), lit.get_pixel(x, y));
            let apart = (0..3).map(|channel| under[channel].abs_diff(over[channel])).max().unwrap_or(0);
            let part = if under[3] == 255 { suave((f32::from(apart) - ALIKE) / (UNLIKE - ALIKE)) } else { 0. };
            image::Rgba([over[0], over[1], over[2], (part * f32::from(over[3])).round() as u8])
        })
    })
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

/// That picture with `room` pixels on its longer side, or its own if it has fewer: blue first and not premultiplied, as
/// the window wants it.
fn shrunk(drawn: &image::RgbaImage, room: u32) -> image::RgbaImage {
    let mut picture = image::DynamicImage::ImageRgba8(drawn.clone()).into_rgba32f();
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
    image::RgbaImage::from_fn(picture.width(), picture.height(), |x, y| {
        let [red, green, blue, alpha] = picture.get_pixel(x, y).0;
        let covers = (alpha * 255.).round() as u8;
        // Where nothing is covered there is no color to give back.
        let color = |part: f32| if covers == 0 { 0 } else { ((part / alpha).clamp(0., 1.) * 255.).round() as u8 };
        image::Rgba([color(blue), color(green), color(red), covers])
    })
}

#[cfg(test)]
mod tests {
    use super::{light, shrunk};

    /// A red square with soft edges among transparent green, as editors leave color in what cannot be seen.
    #[test]
    fn what_is_shrunk_comes_out_at_that_size_with_no_fringe_of_what_cannot_be_seen() {
        let drawn = image::RgbaImage::from_fn(64, 64, |x, y| match x.max(y) {
            0..30 => image::Rgba([255, 0, 0, 255]),
            30..34 => image::Rgba([255, 0, 0, 128]),
            _ => image::Rgba([0, 255, 0, 0]),
        });
        let small = shrunk(&drawn, 14);
        assert_eq!(small.dimensions(), (14, 14));
        for pixel in small.pixels().filter(|pixel| pixel[3] > 0) {
            // Blue first: all of it red.
            assert_eq!(pixel.0[..3], [0, 0, 255], "{pixel:?}");
        }
        assert_eq!((small.get_pixel(0, 0)[3], small.get_pixel(13, 13)[3]), (255, 0));
        // Never larger than it is.
        assert_eq!(shrunk(&drawn, 200).dimensions(), (64, 64));
    }

    #[test]
    fn the_light_is_only_what_one_has_and_the_other_does_not() {
        let grey = |level, covers| image::Rgba([level, level, level, covers]);
        let rest = image::RgbaImage::from_fn(3, 1, |x, _| grey(10, if x == 2 { 200 } else { 255 }));
        let lit = image::RgbaImage::from_fn(3, 1, |x, _| grey(if x == 0 { 22 } else { 200 }, 255));
        let light = light(&rest, &lit).unwrap();
        // Alike, unlike, and unlike where the body does not cover fully.
        assert_eq!([0, 1, 2].map(|x| light.get_pixel(x, 0)[3]), [0, 255, 0]);
    }
}
