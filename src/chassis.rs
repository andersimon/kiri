//! The chassis: the ground the window stands on, seen wherever no plate covers it. Never behind a chat, code or a file.
//!
//! Silk is a gradient of the GPU from the theme's chrome down to a darker foot, a soft light from the top left and a
//! grain; Grain is the chrome and the grain; Clean the chrome alone. The two textures are small, painted once and kept: a
//! tile of 128 px of grain, repeated, and the light at 256 px, stretched. Nothing here is as big as the window and nothing
//! moves: it goes in the still layer (`capas.rs`) and asks for no frames.

use std::collections::HashMap;
use std::sync::Arc;

use gpui_kit::*;

use crate::guardado::Finish;
use crate::motion::{smoke::hash, suave};
use crate::tema::ConTintes as _;

const GRAIN_SIDE: u32 = 128;
const LIGHT_SIDE: u32 = 256;
/// The most a speck of grain covers. On average it is half of this.
const GRAIN: f32 = 0.035;
/// The most the light covers, in its corner.
const LIGHT: f32 = 0.25;
/// How far the light reaches, of the width and of the height.
const REACH: (f32, f32) = (0.7, 0.8);

/// The ground, filling what it is put in. It goes first in a `relative` element, so that the rest is painted over it.
pub fn chassis(finish: Finish) -> impl IntoElement {
    let paint = move |zone: Bounds<Pixels>, _, window: &mut Window, cx: &mut App| paint(finish, zone, window, cx);
    canvas(|_, _, _| {}, paint).absolute().inset_0()
}

fn paint(finish: Finish, zone: Bounds<Pixels>, window: &mut Window, cx: &mut App) {
    let t = cx.t();
    if finish == Finish::Silk {
        let silk = linear_gradient(180., linear_color_stop(t.chrome(), 0.), linear_color_stop(t.chassis_foot(), 1.));
        window.paint_quad(fill(zone, silk));
        if let Some(light) = texture(Texture::Light(t.chassis_light), cx) {
            // The engine blends the outermost pixels of an image with whatever it keeps beside it, which shows as a line
            // where the image is stretched: it is laid a pixel of its own past each side and cut back.
            let reach = size(zone.size.width * REACH.0, zone.size.height * REACH.1);
            let past = point(reach.width / (LIGHT_SIDE - 2) as f32, reach.height / (LIGHT_SIDE - 2) as f32);
            let laid = Bounds::new(zone.origin - past, size(reach.width + past.x * 2., reach.height + past.y * 2.));
            let seen = Bounds::new(zone.origin, reach).intersect(&zone);
            window.paint_image(seen, laid, Corners::default(), light, 0, false).ok();
        }
    } else {
        window.paint_quad(fill(zone, t.chrome()));
    }
    if finish == Finish::Clean {
        return;
    }
    let Some(grain) = texture(Texture::Grain, cx) else { return };
    // One pixel of the tile to one of the screen: stretched, the grain would turn to mush.
    let side = px(GRAIN_SIDE as f32 / window.scale_factor());
    let (across, down) = ((zone.size.width / side).ceil() as u32, (zone.size.height / side).ceil() as u32);
    for row in 0..down {
        for column in 0..across {
            let at = zone.origin + point(side * column as f32, side * row as f32);
            let tile = Bounds::new(at, size(side, side));
            window.paint_image(zone, tile, Corners::default(), grain.clone(), 0, false).ok();
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
enum Texture {
    Grain,
    /// The light, of that color.
    Light(u32),
}

/// What has been painted already.
#[derive(Default)]
struct Textures(HashMap<Texture, Arc<RenderImage>>);

impl Global for Textures {}

fn texture(which: Texture, cx: &mut App) -> Option<Arc<RenderImage>> {
    if let Some(kept) = cx.default_global::<Textures>().0.get(&which) {
        return Some(kept.clone());
    }
    let side = match which {
        Texture::Grain => GRAIN_SIDE,
        Texture::Light(_) => LIGHT_SIDE,
    };
    let frame = image::Frame::new(image::RgbaImage::from_raw(side, side, pixels(which, side))?);
    let painted = Arc::new(RenderImage::new(vec![frame]));
    cx.default_global::<Textures>().0.insert(which, painted.clone());
    Some(painted)
}

/// Four bytes each, blue first, as the window wants them, and not premultiplied.
fn pixels(which: Texture, side: u32) -> Vec<u8> {
    let mut out = Vec::with_capacity((side * side * 4) as usize);
    for y in 0..side {
        for x in 0..side {
            let ([blue, green, red], alpha) = match which {
                Texture::Grain => {
                    let speck = hash(x, y, 11) * 2. - 1.;
                    ([if speck > 0. { 0xFF } else { 0 }; 3], speck.abs() * GRAIN)
                }
                Texture::Light(color) => {
                    let (u, v) = (x as f32 / (side - 1) as f32, y as f32 / (side - 1) as f32);
                    let [_, red, green, blue] = color.to_be_bytes();
                    ([blue, green, red], (1. - suave(u.hypot(v))) * LIGHT)
                }
            };
            out.extend([blue, green, red, (alpha * 255.).round() as u8]);
        }
    }
    out
}
