//! The smoke: the one texture of kiri. A gradient from the accent through brass to the hairline color, stirred by smooth
//! value noise, with a fine grain and an 8x8 ordered dither. No glow, no blur.
//!
//! It is painted into pixels once for each size and theme, and kept: never per frame.

use std::collections::HashMap;
use std::f32::consts::PI;
use std::sync::Arc;

use gpui_kit::*;

use crate::tema::{ConTintes as _, Tintes};

/// How strong the grain is, of the whole range of a channel.
const GRAIN: f32 = 0.06;
/// The most the seal covers what is behind it: it reads as ink smoke, not as a blob.
const SEAL_ALPHA: f32 = 0.35;
/// How many pixels long a strip is painted. It is stretched to whatever it has to cover.
const STRIP_WIDTH: u32 = 512;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Shape {
    /// Round, fading to nothing at its edge.
    Seal,
    /// A bar, from the accent at the left to the hairline color at the right.
    Strip,
}

/// The colors of the smoke in a theme.
pub fn stops(t: &Tintes) -> [u32; 3] {
    // A hairline that lets through has no color of its own to end on.
    [t.accent, t.brass, if t.line_alpha == 0xFF { t.line } else { t.line_strong }]
}

/// The pixels of a shape, four bytes each: red, green, blue and alpha, not premultiplied. The same asked for, the same
/// got.
pub fn pixels(shape: Shape, width: u32, height: u32, stops: [u32; 3]) -> Vec<u8> {
    let mut out = Vec::with_capacity((width * height * 4) as usize);
    for y in 0..height {
        for x in 0..width {
            let (u, v) = ((x as f32 + 0.5) / width as f32, (y as f32 + 0.5) / height as f32);
            let grain = (hash(x, y, 7) - 0.5) * 2. * GRAIN;
            let (along, alpha) = match shape {
                Shape::Seal => {
                    let out_from = (2. * u - 1.).hypot(2. * v - 1.);
                    let fade = 1. - super::suave((out_from - 0.3) / 0.7);
                    // Wisps within wisps, and the grain in how much it covers too: ink on paper, not a halo.
                    let thick = 0.2 + 0.8 * (0.6 * smoke(u * 4., v * 4., 2) + 0.4 * smoke(u * 11., v * 11., 3));
                    ((u + v) / 2. + (smoke(u * 4., v * 4., 1) - 0.5) * 0.9, SEAL_ALPHA * fade * thick * (1. + grain * 6.))
                }
                Shape::Strip => {
                    let along = x as f32 / (width.max(2) - 1) as f32;
                    let drift = (smoke(u * 24., v, 1) - 0.5) * 0.3 * (along * PI).sin();
                    (along + drift, 0.72 + 0.28 * smoke(u * 16., v, 2))
                }
            };
            let dither = bayer(x, y);
            let step = |value: f32, levels: f32| (value.clamp(0., 1.) * levels + dither).floor().min(levels) / levels;
            for channel in gradient(stops, along) {
                out.push((step(channel + grain, 31.) * 255.).round() as u8);
            }
            let most = if shape == Shape::Seal { SEAL_ALPHA } else { 1. };
            out.push((step(alpha, 63.).min(most) * 255.) as u8);
        }
    }
    out
}

/// Red, green and blue, from 0 to 1, at a place of the gradient.
fn gradient(stops: [u32; 3], along: f32) -> [f32; 3] {
    let along = along.clamp(0., 1.) * 2.;
    let (from, to, part) = if along < 1. { (stops[0], stops[1], along) } else { (stops[1], stops[2], along - 1.) };
    [16, 8, 0].map(|shift| {
        let channel = |color: u32| ((color >> shift) & 0xFF) as f32 / 255.;
        channel(from) + (channel(to) - channel(from)) * part
    })
}

/// A number from 0 to 1 that looks random and is always the same for the same place.
pub(crate) fn hash(x: u32, y: u32, seed: u32) -> f32 {
    let mixed = x.wrapping_mul(0x8DA6_B343) ^ y.wrapping_mul(0xD816_3841) ^ seed.wrapping_mul(0xCB1A_B31F);
    let mixed = (mixed ^ (mixed >> 13)).wrapping_mul(0x5BD1_E995);
    ((mixed ^ (mixed >> 15)) >> 8) as f32 / (1u32 << 24) as f32
}

/// Value noise: the numbers at the corners of a grid, joined smoothly.
fn smoke(x: f32, y: f32, seed: u32) -> f32 {
    let (left, top) = (x.floor() as u32, y.floor() as u32);
    let (across, down) = (super::suave(x.fract()), super::suave(y.fract()));
    let row = |y: u32| {
        let (a, b) = (hash(left, y, seed), hash(left + 1, y, seed));
        a + (b - a) * across
    };
    row(top) + (row(top + 1) - row(top)) * down
}

/// The threshold of the 8x8 ordered dither at a pixel, between 0 and 1.
fn bayer(x: u32, y: u32) -> f32 {
    let place = (0..3).fold(0, |place, bit| {
        let (crossed, row) = (((x ^ y) >> bit) & 1, (y >> bit) & 1);
        (place << 2) | (crossed << 1) | row
    });
    (place as f32 + 0.5) / 64.
}

/// What has been painted already, by shape, size and colors.
#[derive(Default)]
struct Textures(HashMap<(Shape, u32, u32, [u32; 3]), Arc<RenderImage>>);

impl Global for Textures {}

fn texture(shape: Shape, width: u32, height: u32, cx: &mut App) -> Option<Arc<RenderImage>> {
    let colors = stops(&cx.t());
    let key = (shape, width, height, colors);
    if let Some(kept) = cx.default_global::<Textures>().0.get(&key) {
        return Some(kept.clone());
    }
    let mut bytes = pixels(shape, width, height, colors);
    // The window wants blue first.
    bytes.chunks_exact_mut(4).for_each(|pixel| pixel.swap(0, 2));
    let frame = image::Frame::new(image::RgbaImage::from_raw(width, height, bytes)?);
    let painted = Arc::new(RenderImage::new(vec![frame]));
    cx.default_global::<Textures>().0.insert(key, painted.clone());
    Some(painted)
}

/// A round seal of smoke of that side.
pub fn seal(side: f32) -> impl IntoElement {
    let paint = move |zone: Bounds<Pixels>, _, window: &mut Window, cx: &mut App| {
        let pixels = (side * window.scale_factor()).round().max(1.) as u32;
        if let Some(image) = texture(Shape::Seal, pixels, pixels, cx) {
            window.paint_image(zone, zone, Corners::default(), image, 0, false).ok();
        }
    };
    canvas(|_, _, _| {}, paint).size(px(side)).flex_none()
}

/// Paints a strip laid over the whole of `zone`, seen up to `part` of it, slid `shift` of its width to the right: what
/// goes out on one side comes back in on the other.
pub fn paint_strip(zone: Bounds<Pixels>, part: f32, shift: f32, window: &mut Window, cx: &mut App) {
    let pixels = (f32::from(zone.size.height) * window.scale_factor()).round().max(1.) as u32;
    let Some(image) = texture(Shape::Strip, STRIP_WIDTH, pixels, cx) else { return };
    let seen = Bounds::new(zone.origin, size(zone.size.width * part.clamp(0., 1.), zone.size.height));
    let slid = zone.size.width * shift.fract();
    for from in [slid, slid - zone.size.width] {
        let laid = Bounds::new(zone.origin + point(from, px(0.)), zone.size);
        window.paint_image(seen, laid, Corners::default(), image.clone(), 0, false).ok();
    }
}

/// A still strip as wide as it is let be, seen up to `part` of it.
pub fn strip(part: f32, height: Pixels) -> impl IntoElement + Styled {
    let paint = move |zone, _, window: &mut Window, cx: &mut App| paint_strip(zone, part, 0., window, cx);
    canvas(|_, _, _| {}, paint).w_full().h(height)
}

#[cfg(test)]
mod tests {
    use super::{SEAL_ALPHA, Shape, bayer, pixels};
    use crate::tema::{TETSU, WASHI};

    #[test]
    fn the_same_asked_for_gives_the_same_pixels() {
        for shape in [Shape::Seal, Shape::Strip] {
            let (once, again) = (pixels(shape, 48, 48, super::stops(&TETSU)), pixels(shape, 48, 48, super::stops(&TETSU)));
            assert_eq!(once.len(), 48 * 48 * 4);
            assert_eq!(once, again);
            assert_ne!(once, pixels(shape, 48, 48, super::stops(&WASHI)));
        }
    }

    #[test]
    fn the_edge_of_the_seal_is_fully_transparent_and_it_never_covers_much() {
        const SIDE: usize = 112;
        let seal = pixels(Shape::Seal, SIDE as u32, SIDE as u32, super::stops(&TETSU));
        let alpha = |x: usize, y: usize| seal[(y * SIDE + x) * 4 + 3];
        for n in 0..SIDE {
            assert_eq!([alpha(n, 0), alpha(n, SIDE - 1), alpha(0, n), alpha(SIDE - 1, n)], [0; 4], "{n}");
        }
        let most = seal.iter().skip(3).step_by(4).copied().max().unwrap();
        assert!(most > 30 && f32::from(most) <= SEAL_ALPHA * 255., "{most}");
    }

    #[test]
    fn the_strip_goes_from_the_accent_to_the_hairline_color() {
        for t in [TETSU, WASHI] {
            let strip = pixels(Shape::Strip, 512, 4, super::stops(&t));
            let near = |at: usize, color: u32| {
                let wanted = [16, 8, 0].map(|shift| ((color >> shift) & 0xFF) as i32);
                for y in 0..4 {
                    let pixel = &strip[(y * 512 + at) * 4..][..3];
                    for (got, wanted) in pixel.iter().zip(wanted) {
                        assert!((i32::from(*got) - wanted).abs() <= 26, "{at}: {pixel:?} {color:06X}");
                    }
                }
            };
            near(0, t.accent);
            near(511, t.line);
        }
    }

    #[test]
    fn the_dither_has_each_of_its_sixty_four_thresholds_once() {
        let mut all: Vec<u32> = (0..64).map(|n| (bayer(n % 8, n / 8) * 64.) as u32).collect();
        all.sort_unstable();
        assert_eq!(all, (0..64).collect::<Vec<_>>());
    }
}
