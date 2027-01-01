//! kiri's emblem as a sign of how all the chats are doing together: the spirit from `assets/mascot/idle.png`, small in
//! the strip at the bottom and large over the name on the start screen. It never changes: no faces and nothing of it
//! moves. What tells the state is around it, traced from its own edge, so that any emblem put in its place has it too:
//!
//! - an AI at work: a hairline of light along its edge, that comes and goes slowly (`motion/breath.rs`);
//! - something asks for the person: the same hairline in the color of what waits, still;
//! - all rest: the whole of it dimmed.
//!
//! One state turns into another by fading. With less motion everything is there at once, and still.

use gpui_kit::*;

use crate::motion::{breath, spring};
use crate::picture::{self, Picture};
use crate::tema::{ConTintes as _, Tintes};

/// The spirit emblem shown on the start screen and in the rail.
const EMBLEM: &[u8] = include_bytes!("../assets/mascot/idle.png");

/// How much of it is seen while all the chats rest.
const DIMMED: f32 = 0.45;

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

    /// How much of the emblem is seen.
    fn strength(self) -> f32 {
        if self == Self::Hibernating { DIMMED } else { 1. }
    }

    /// The color of the hairline along its edge, when there is one.
    fn rim(self, t: Tintes) -> Option<Hsla> {
        match self {
            Self::Working => Some(t.live()),
            Self::Alert => Some(t.waits()),
            Self::Idle | Self::Hibernating => None,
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

/// The emblem as it stands for a state, in a square of that side.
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
        let strength = was.strength() + (state.strength() - was.strength()) * shown;
        let layer = || div().absolute().inset_0();
        let old = was.rim(t).filter(|_| shown < 1. && was != state).map(|color| {
            // It goes out from as strong as it was.
            let was_at = if was == MascotState::Working && !cx.reduce_motion() { breath::now(cx) } else { 1. };
            layer().opacity(was_at * (1. - shown)).children(still(color, side))
        });
        let new = state.rim(t).and_then(|color| match state {
            MascotState::Working if !cx.reduce_motion() => breathing(color, side, self.seen * shown),
            _ => Some(layer().opacity(shown).children(still(color, side)).into_any_element()),
        });
        let emblem = layer().opacity(strength).child(picture::picture(Picture::Whole(EMBLEM), side));
        div().flex_none().relative().size(side).child(emblem).children(old).children(new)
    }
}

/// The hairline along the edge of the emblem.
fn rim(color: Hsla) -> Option<Picture> {
    let Rgba { r, g, b, .. } = color.into();
    let color = [r, g, b].map(|part| (part * 255.).round() as u8);
    Some(Picture::Rim { png: EMBLEM, color })
}

fn still(color: Hsla, side: Pixels) -> Option<Canvas<()>> {
    rim(color).map(|rim| picture::picture(rim, side))
}

/// In the moving layer, so that nothing still is painted again. `seen` is how much of it there is at its strongest.
fn breathing(color: Hsla, side: Pixels, seen: f32) -> Option<AnyElement> {
    let rim = rim(color)?;
    let above = move |zone, window: &mut Window, cx: &mut App| {
        let paint = move |level, window: &mut Window, cx: &mut App| picture::paint(rim, zone, level * seen, window, cx);
        breath::over(paint, window, cx);
    };
    Some(canvas(above, |_, _, _, _| {}).absolute().inset_0().size(side).into_any_element())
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

#[cfg(test)]
mod tests {
    use super::{EMBLEM, MascotState::{self, Alert, Hibernating, Idle, Working}};

    #[test]
    fn the_spirit_emblem_is_a_clean_256_square_png() {
        let emblem = image::load_from_memory_with_format(EMBLEM, image::ImageFormat::Png).expect("a PNG").into_rgba8();
        assert_eq!(emblem.dimensions(), (256, 256));
        for corner in [emblem.get_pixel(0, 0), emblem.get_pixel(255, 0), emblem.get_pixel(0, 255), emblem.get_pixel(255, 255)] {
            assert_eq!(corner[3], 0, "transparent corner");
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
