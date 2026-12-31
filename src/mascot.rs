//! kiri's mascot, a sign of how all the chats are doing together: small in the rail at the bottom and large over the name
//! on the start screen, both the same. Its drawings are those in `assets/mascot/` when kiri is compiled (`build.rs`); for
//! a state with none, a placeholder drawn here, one outline for each so that it is not told apart by color alone.
//!
//! Turning into another one fades the new one in over the old. While an AI works the light of its eyes breathes:
//! `idle.png` with, over it in the moving layer (`motion/breath.rs`), only the light `working.png` has and it does not.
//! Nothing else of it moves, and with less motion nothing does.

use gpui_kit::*;

use crate::motion::{breath, spring};
use crate::picture::{self, Picture};
use crate::tema::{ConTintes as _, Tintes};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum MascotState {
    #[default]
    Idle,
    Working,
    Hibernating,
    Alert,
}

impl MascotState {
    /// What matters most: a chat that waits for the person or has failed, then one at work, then that all rest (some
    /// hibernated and no AI or terminal open).
    pub fn of(alert: bool, working: bool, hibernated: usize, open: usize) -> Self {
        match () {
            _ if alert => Self::Alert,
            _ if working => Self::Working,
            _ if hibernated > 0 && open == 0 => Self::Hibernating,
            _ => Self::Idle,
        }
    }
}

/// The state of the moment, as the rail counted it while painting the window.
#[derive(Default)]
struct Told(MascotState);

impl Global for Told {}

/// Only whoever counts the chats says it (`taller/rail.rs`), so that one place decides.
pub fn tell(state: MascotState, cx: &mut App) {
    cx.default_global::<Told>().0 = state;
}

/// What it was last said to be. The views inside the window are painted after it is said.
pub fn told(cx: &App) -> MascotState {
    cx.try_global::<Told>().map_or_else(MascotState::default, |told| told.0)
}

/// The files of `assets/mascot/` that were there when compiling, in the order of the states.
const FILES: [Option<&[u8]>; 4] = include!(concat!(env!("OUT_DIR"), "/mascot.rs"));

/// The mascot as it stands for a state, in a square of that side.
#[derive(IntoElement)]
pub struct MascotStatus {
    id: ElementId,
    state: MascotState,
    side: Pixels,
    seen: f32,
}

impl MascotStatus {
    pub fn new(id: impl Into<ElementId>, state: MascotState, side: Pixels) -> Self {
        Self { id: id.into(), state, side, seen: 1. }
    }

    /// How much of it is seen while what holds it fades in: what is painted on top of everything does not learn it from
    /// the opacity of what is around.
    pub fn seen(mut self, part: f32) -> Self {
        self.seen = part;
        self
    }
}

impl RenderOnce for MascotStatus {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let (state, t, side) = (self.state, cx.t(), self.side);
        let was = before(self.id.clone(), state, window);
        let shown = spring::changed(self.id, state, window, cx);
        let layer = || div().absolute().inset_0();
        let fading = shown < 1. && was != state;
        // Two drawings share their outline: the old one stays solid under what of the new one covers fully, so that the body
        // is never seen through nor its soft rim covered twice. A placeholder has its own shape: there the old one goes out.
        let drawn = FILES[was as usize].is_some() && FILES[state as usize].is_some();
        let old = fading.then(|| layer().opacity(if drawn { 1. } else { 1. - shown }).child(leaving(was, t, side, cx)));
        let new = face(state, t, side, self.seen * shown, fading && drawn, cx);
        div().flex_none().relative().size(side).children(old).child(layer().opacity(shown).child(new))
    }
}

/// The state it was in before the one it is in, kept while it is drawn. What is seen for the first time was there already.
fn before(id: ElementId, state: MascotState, window: &mut Window) -> MascotState {
    window.with_global_id(id, |id, window| {
        window.with_element_state(id, |held: Option<(MascotState, MascotState)>, _| {
            let held = held.map_or((state, state), |(was, is)| if is == state { (was, is) } else { (is, state) });
            (held.0, held)
        })
    })
}

/// The two drawings the light of the eyes breathes with, when it does.
fn breathes(state: MascotState, cx: &App) -> Option<(&'static [u8], &'static [u8])> {
    let moves = state == MascotState::Working && !cx.reduce_motion();
    FILES[MascotState::Idle as usize].zip(FILES[MascotState::Working as usize]).filter(|_| moves)
}

/// A state as it is. `strength` is how much of the breathing light is seen; `inside`, that only what covers fully of its
/// drawing is painted, over another.
fn face(state: MascotState, t: Tintes, side: Pixels, strength: f32, inside: bool, cx: &App) -> AnyElement {
    let drawing = |png| if inside { Picture::Inside(png) } else { Picture::Whole(png) };
    if let Some((rest, lit)) = breathes(state, cx) {
        let above = move |zone, window: &mut Window, cx: &mut App| {
            let light = move |level, window: &mut Window, cx: &mut App| {
                picture::paint(Picture::Light { rest, lit }, zone, level * strength, window, cx)
            };
            breath::over(light, window, cx);
        };
        let body = drawing(rest);
        let under = move |zone, _, window: &mut Window, cx: &mut App| picture::paint(body, zone, 1., window, cx);
        return canvas(above, under).size(side).into_any_element();
    }
    match FILES[state as usize] {
        Some(png) => picture::picture(drawing(png), side).into_any_element(),
        None => canvas(|_, _, _| {}, move |zone, _, window, _| paint(state, t, zone, window)).size(side).into_any_element(),
    }
}

/// The one that gives way, still, with its light as it was.
fn leaving(state: MascotState, t: Tintes, side: Pixels, cx: &mut App) -> AnyElement {
    let Some((rest, lit)) = breathes(state, cx) else { return face(state, t, side, 0., false, cx) };
    let layer = || div().absolute().inset_0();
    let light = layer().opacity(breath::now(cx)).child(picture::picture(Picture::Light { rest, lit }, side));
    div().relative().size(side).child(layer().child(picture::picture(Picture::Whole(rest), side))).child(light).into_any_element()
}

/// The placeholder, on a grid of 16 by 16: a ring with two eyes while nothing goes on, a square with a face
/// set to it at work, a low dome with them shut while all rest, and a triangle with a mark when something asks for the person.
fn paint(state: MascotState, t: Tintes, zone: Bounds<Pixels>, window: &mut Window) {
    let unit = zone.size.width / 16.;
    let at = |x: f32, y: f32| zone.origin + point(unit * x, unit * y);
    let area = |x: f32, y: f32, wide: f32, high: f32| Bounds::new(at(x, y), size(unit * wide, unit * high));
    let mut solid = |area: Bounds<Pixels>, radius: f32, color: Hsla| {
        window.paint_quad(fill(area, color).corner_radii(unit * radius));
    };
    // What is cut into a filled body: dark in the dark themes, paper in the light one.
    let cut = t.on_accent();
    match state {
        MascotState::Idle => {
            let ring = quad(area(1., 1., 14., 14.), unit * 7., transparent_black(), unit * 1.5, t.ink_muted(), BorderStyle::Solid);
            solid(area(5., 6.5, 2., 2.), 1., t.ink_muted());
            solid(area(9., 6.5, 2., 2.), 1., t.ink_muted());
            window.paint_quad(ring);
        }
        MascotState::Working => {
            solid(area(1., 1., 14., 14.), 3.5, t.live());
            solid(area(4., 4.5, 3., 3.), 1.5, cut);
            solid(area(9., 4.5, 3., 3.), 1.5, cut);
            solid(area(4.5, 10., 7., 2.), 1., cut);
        }
        MascotState::Hibernating => {
            let dome = Corners { top_left: unit * 7., top_right: unit * 7., bottom_left: unit * 1.5, bottom_right: unit * 1.5 };
            window.paint_quad(fill(area(1., 6., 14., 8.), t.ink_muted()).corner_radii(dome));
            for x in [3.5, 9.5] {
                window.paint_quad(fill(area(x, 10., 3., 1.5), cut).corner_radii(unit * 0.75));
            }
        }
        MascotState::Alert => {
            let mut triangle = PathBuilder::fill();
            triangle.move_to(at(8., 1.));
            triangle.line_to(at(15.5, 14.5));
            triangle.line_to(at(0.5, 14.5));
            triangle.close();
            if let Ok(triangle) = triangle.build() {
                window.paint_path(triangle, t.waits());
            }
            window.paint_quad(fill(area(7., 5.5, 2., 5.), cut).corner_radii(unit));
            window.paint_quad(fill(area(7., 11.5, 2., 2.), cut).corner_radii(unit));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::FILES;
    use super::MascotState::{self, Alert, Hibernating, Idle, Working};

    /// Whoever changes the drawings: one turns into another laid over it, and the eyes breathe over `idle.png`.
    #[test]
    fn the_drawings_that_are_there_are_square_and_share_their_outline() {
        let read = |png: &&[u8]| image::load_from_memory_with_format(png, image::ImageFormat::Png).expect("a PNG").into_rgba8();
        let drawn: Vec<image::RgbaImage> = FILES.iter().flatten().map(read).collect();
        for one in &drawn {
            assert_eq!(one.width(), one.height());
            assert_eq!(one.dimensions(), drawn[0].dimensions());
            // A few pixels of the rim may cover a little more or less.
            let apart = one.pixels().zip(drawn[0].pixels()).filter(|(a, b)| a[3].abs_diff(b[3]) > 24).count();
            assert!(apart * 200 < one.len() / 4, "{apart} pixels of the outline differ");
        }
    }

    #[test]
    fn what_asks_for_the_person_comes_before_what_works_and_rests() {
        let of = MascotState::of;
        assert_eq!(of(true, true, 1, 0), Alert);
        assert_eq!(of(false, true, 1, 1), Working);
        assert_eq!(of(false, false, 2, 0), Hibernating);
        // One that is open and quiet is not at rest, and nothing hibernated is just nothing going on.
        assert_eq!(of(false, false, 2, 1), Idle);
        assert_eq!(of(false, false, 0, 0), Idle);
    }
}
