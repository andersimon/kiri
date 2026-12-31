//! The chassis: the ground the window stands on, seen wherever no plate covers it. Never behind a chat, code or a file.
//! Here too is what stands on it: the plate every panel is, the gaps between them that resize them, and the ribbed glass
//! behind the name on the start screen.
//!
//! Silk is a gradient of the GPU from the theme's chrome down to a darker foot, a soft light from the top left and a
//! grain; Grain is the chrome and the grain; Clean the chrome alone. The two textures are small, painted once and kept: a
//! tile of 128 px of grain, repeated, and the light at 256 px, stretched. Nothing here is as big as the window and nothing
//! moves: it goes in the still layer (`capas.rs`) and asks for no frames.

use std::collections::HashMap;
use std::rc::Rc;
use std::sync::Arc;

use gpui_kit::base::{ResizeHandleRenderer, ResizeHandleState};
use gpui_kit::*;

use crate::guardado::Finish;
use crate::motion::{smoke::hash, spring, suave};
use crate::tema::{ConTintes as _, Tintes};

const GRAIN_SIDE: u32 = 128;
const LIGHT_SIDE: u32 = 256;
/// The most a speck of grain covers. On average it is half of this.
const GRAIN: f32 = 0.035;
/// The most the light covers, in its corner.
const LIGHT: f32 = 0.25;
/// How far the light reaches, of the width and of the height.
const REACH: (f32, f32) = (0.7, 0.8);

/// Between plates, and around them. Each panel keeps half of it on each side, and so does what holds them all.
pub const GAP: Pixels = px(8.);
pub const HALF_GAP: Pixels = px(4.);
/// The corners of a plate.
const RADIUS: Pixels = px(10.);
/// The corners of what paints its own ground in a corner of a plate: the same curve, inside its border.
pub const INSIDE: Pixels = px(9.);

const GLASS_SIDE: u32 = 256;
/// How wide each rib of the glass is, in pixels of its texture.
const RIB: f32 = 14.;

/// A panel of the window: a plate on the chassis, with a hairline of `border` around it and a light along its top edge,
/// which goes over what is on it.
pub fn plate(content: impl IntoElement, border: Hsla, t: &Tintes) -> Div {
    let edge = div().absolute().top_0().left_0().right_0().h(RADIUS * 2.).rounded_t(INSIDE);
    div()
        .relative()
        .flex()
        .flex_col()
        .size_full()
        .rounded(RADIUS)
        .bg(t.base())
        .border_1()
        .border_color(border)
        .child(content)
        .child(edge.border_t_1().border_color(t.edge()))
}

/// From one color to another, `part` of the way, for what goes from one to the other with a spring.
pub fn mix(from: Hsla, to: Hsla, part: f32) -> Hsla {
    let (from, to) = (Rgba::from(from), Rgba::from(to));
    let a = from.a + (to.a - from.a) * part;
    // Weighed by how much each covers: a faint color does not tint a solid one.
    let channel = |one: f32, other: f32| (one * from.a * (1. - part) + other * to.a * part) / a.max(f32::EPSILON);
    Rgba { r: channel(from.r, to.r), g: channel(from.g, to.g), b: channel(from.b, to.b), a }.into()
}

/// What is drawn in a gap that resizes two plates: nothing until the mouse is there, and then a small pill. The kit's own,
/// without the line it rests on.
pub fn handle() -> ResizeHandleRenderer {
    Rc::new(|handle, window, cx| {
        let state = handle.state();
        let shown = spring::toward("pill", state != ResizeHandleState::Idle, window, cx);
        let solid = if state.is_active() { 0.9 } else { 0.45 };
        let pill = div().flex_none().rounded_full().bg(cx.t().ink_muted()).opacity(shown * solid);
        let line = div().flex_none().flex();
        Some(match handle.axis() {
            Axis::Horizontal => {
                let line = line.w(px(1.)).h_full().items_center();
                line.children((shown > 0.).then(|| pill.w(px(3.)).h(px(32.)).ml(px(-1.)))).into_any_element()
            }
            Axis::Vertical => {
                let line = line.h(px(1.)).w_full().items_start().justify_center();
                line.children((shown > 0.).then(|| pill.h(px(3.)).w(px(32.)).mt(px(-1.)))).into_any_element()
            }
        })
    })
}

/// Ribbed glass with a soft light behind it, fading to nothing within that width and height. Still.
pub fn glass(width: f32, height: f32) -> impl IntoElement {
    let paint = |zone: Bounds<Pixels>, _, window: &mut Window, cx: &mut App| {
        let t = cx.t();
        if let Some(image) = texture(Texture::Glass([t.accent, t.brass, t.line_strong, t.ink]), cx) {
            window.paint_image(zone, past_its_sides(zone, GLASS_SIDE), Corners::default(), image, 0, false).ok();
        }
    };
    canvas(|_, _, _| {}, paint).w(px(width)).h(px(height)).flex_none()
}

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
            let reach = size(zone.size.width * REACH.0, zone.size.height * REACH.1);
            let held = Bounds::new(zone.origin, reach);
            window.paint_image(held.intersect(&zone), past_its_sides(held, LIGHT_SIDE), Corners::default(), light, 0, false).ok();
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

/// The engine blends the outermost pixels of an image with whatever it keeps beside it, which shows as a line where the
/// image is stretched: it is laid a pixel of its own past each side of where it goes, and cut back to that.
fn past_its_sides(held: Bounds<Pixels>, side: u32) -> Bounds<Pixels> {
    let past = point(held.size.width / (side - 2) as f32, held.size.height / (side - 2) as f32);
    Bounds::new(held.origin - past, size(held.size.width + past.x * 2., held.size.height + past.y * 2.))
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
enum Texture {
    Grain,
    /// The light, of that color.
    Light(u32),
    /// The glass: the warm light behind it, the second one, the cool one, and what shines on its ribs.
    Glass([u32; 4]),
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
        Texture::Glass(_) => GLASS_SIDE,
    };
    let frame = image::Frame::new(image::RgbaImage::from_raw(side, side, pixels(which, side))?);
    let painted = Arc::new(RenderImage::new(vec![frame]));
    cx.default_global::<Textures>().0.insert(which, painted.clone());
    Some(painted)
}

/// One pixel of the glass, blue first, and how much it covers. Each rib is a small lens: what is behind it is seen
/// shifted and gathers to one side, and its edge catches the light.
fn glass_at(x: u32, y: u32, side: u32, [warm, second, cool, shine]: [u32; 4]) -> ([u8; 3], f32) {
    let middle = |n: f32| n / (side - 1) as f32 * 2. - 1.;
    let (u, v) = (middle(x as f32), middle(y as f32));
    let across = (x as f32 % RIB) / (RIB - 1.);
    let bent = u + (across - 0.5) * RIB * 3.2 / side as f32;
    // Each light: its color, where it is, how far it reaches and how much it covers in its middle.
    let lights = [
        (cool, (0.05, -0.12), 0.95, 0.75),
        (warm, (-0.22, 0.24), 0.62, 0.55),
        (second, (0.36, -0.02), 0.44, 0.30),
    ];
    let (mut color, mut covered) = ([0.; 3], 0.);
    for (light, (cx, cy), reach, most) in lights {
        let here = (1. - suave((bent - cx).hypot(v - cy) / reach)) * most;
        for (channel, byte) in color.iter_mut().zip(light.to_le_bytes()) {
            *channel = *channel * (1. - here) + f32::from(byte) * here;
        }
        covered = covered * (1. - here) + here;
    }
    let mut color = color.map(|channel: f32| channel / covered.max(f32::EPSILON));
    // Bright toward one side of the rib and dim toward the other, with a fine line of shine between two.
    let mut alpha = covered * (0.45 + 0.75 * across * across);
    if x % RIB as u32 == 0 {
        for (channel, byte) in color.iter_mut().zip(shine.to_le_bytes()) {
            *channel += (f32::from(byte) - *channel) * 0.6;
        }
        alpha = alpha * 0.5 + 0.09;
    }
    // Round, and nothing at all by the edge. A speck of noise keeps so faint a fade from showing its steps.
    let fade = 1. - suave((u.hypot(v) - 0.3) / 0.68);
    let dither = (hash(x, y, 13) - 0.5) / 255.;
    let alpha = if fade > 0. { (alpha.min(1.) * fade + dither).max(0.) } else { 0. };
    (color.map(|channel| channel.round() as u8), alpha)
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
                Texture::Glass(colors) => glass_at(x, y, side, colors),
            };
            out.extend([blue, green, red, (alpha * 255.).round() as u8]);
        }
    }
    out
}
