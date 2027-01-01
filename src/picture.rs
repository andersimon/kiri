//! A PNG that comes inside the program (the mark), painted sharp at whatever size it is asked for. The engine
//! stretches images with a linear filter and no mipmaps: one of 256 px painted straight at 24 comes out grainy. So it is
//! shrunk here, once, to the pixels of the screen it will take, with each color weighed by how much it covers so that
//! what is transparent leaves no fringe; it is kept, and painted one pixel of its own to one of the screen.
//!
//! A hairline along its edge is made of it too, in one color (`Picture::Rim`).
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

/// What is painted: a PNG, or something made of one.
#[derive(Clone, Copy)]
pub enum Picture {
    /// The PNG as it is.
    Whole(&'static [u8]),
    /// A hairline just inside its edge, in that color (red, green, blue).
    Rim { png: &'static [u8], color: [u8; 3] },
}

/// The side of a picture for each pixel its hairline is thick: 1 when small, 3 at the size of the start screen.
const RIM: u32 = 96;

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
            Self::Rim { png, color: [red, green, blue] } => (1, at(png), u32::from_be_bytes([0, red, green, blue]) as usize),
        }
    }

    /// Its pixels with `room` on the longer side, blue first.
    fn made(self, room: u32) -> Option<image::RgbaImage> {
        match self {
            Self::Whole(png) => Some(shrunk(&read(png)?, room)),
            Self::Rim { png, color } => Some(rim(&shrunk(&read(png)?, room), (room / RIM).max(1), color)),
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

/// A line that thick just inside the edge of a picture, blue first: what it covers there less the least it covers around.
fn rim(shape: &image::RgbaImage, thick: u32, [red, green, blue]: [u8; 3]) -> image::RgbaImage {
    let reach = thick as i32;
    let covers = |x: i32, y: i32| match (u32::try_from(x), u32::try_from(y)) {
        (Ok(x), Ok(y)) => shape.get_pixel_checked(x, y).map_or(0, |pixel| pixel[3]),
        _ => 0,
    };
    let round = |(x, y): &(i32, i32)| x * x + y * y <= reach * reach;
    let around: Vec<_> = (-reach..=reach).flat_map(|y| (-reach..=reach).map(move |x| (x, y))).filter(round).collect();
    image::RgbaImage::from_fn(shape.width(), shape.height(), |x, y| {
        let (x, y) = (x as i32, y as i32);
        let least = around.iter().map(|(right, down)| covers(x + right, y + down)).min().unwrap_or(0);
        image::Rgba([blue, green, red, covers(x, y) - least])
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
    use super::{rim, shrunk};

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
    fn the_hairline_runs_inside_the_edge_and_nowhere_else() {
        let shape = image::RgbaImage::from_fn(9, 9, |x, y| {
            let inside = (1..8).contains(&x) && (1..8).contains(&y);
            image::Rgba([9, 9, 9, if inside { 255 } else { 0 }])
        });
        let line = rim(&shape, 1, [1, 2, 3]);
        // Outside, on the edge, and further in.
        assert_eq!([0, 1, 2, 4].map(|x| line.get_pixel(x, 4)[3]), [0, 255, 0, 0]);
        assert_eq!(line.get_pixel(1, 4).0[..3], [3, 2, 1], "blue first");
        // One that reaches the side of the picture has it there too.
        let full = image::RgbaImage::from_pixel(9, 9, image::Rgba([9, 9, 9, 255]));
        assert_eq!([0, 1].map(|x| rim(&full, 1, [1, 2, 3]).get_pixel(x, 4)[3]), [255, 0]);
    }
}
