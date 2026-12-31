//! kiri's mascot: a small sign of how all the chats are doing together, in the rail at the bottom. A placeholder drawn
//! here, one outline for each state so that it is not told apart by color alone, until the drawings in `assets/mascot/`
//! are there when kiri is compiled (`build.rs`). It does not move; turning into another one fades in.

use std::sync::{Arc, OnceLock};

use gpui_kit::*;

use crate::motion::spring;
use crate::tema::{ConTintes as _, Tintes};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MascotState {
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

/// The files of `assets/mascot/` that were there when compiling, in the order of the states.
const FILES: [Option<&[u8]>; 4] = include!(concat!(env!("OUT_DIR"), "/mascot.rs"));

/// The drawing of that state, if it came with one.
fn file(state: MascotState) -> Option<Arc<Image>> {
    static IMAGES: [OnceLock<Arc<Image>>; 4] = [const { OnceLock::new() }; 4];
    let bytes = FILES[state as usize]?;
    Some(IMAGES[state as usize].get_or_init(|| Arc::new(Image::from_bytes(ImageFormat::Png, bytes.to_vec()))).clone())
}

/// The mascot as it stands for a state, in a square of that side.
#[derive(IntoElement)]
pub struct MascotStatus {
    id: ElementId,
    state: MascotState,
    side: Pixels,
}

impl MascotStatus {
    pub fn new(id: impl Into<ElementId>, state: MascotState, side: Pixels) -> Self {
        Self { id: id.into(), state, side }
    }
}

impl RenderOnce for MascotStatus {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let (state, t) = (self.state, cx.t());
        let shown = spring::changed(self.id, state, window, cx);
        let drawing = match file(state) {
            Some(image) => img(image).size_full().into_any_element(),
            None => canvas(|_, _, _| {}, move |zone, _, window, _| paint(state, t, zone, window)).size_full().into_any_element(),
        };
        div().flex_none().size(self.side).opacity(shown).child(drawing)
    }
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
    use super::MascotState::{self, Alert, Hibernating, Idle, Working};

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
