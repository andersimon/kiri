//! The hairline over the chat box, 2px high: nothing while the chat is idle, a strip of smoke that slides slowly while
//! the AI works, solid accent while it waits for the person, and the color of errors if it failed. And the pill that
//! says it is working in the header of a chat, with a still strip along its lower edge.

use std::time::Duration;

use gpui_kit::*;

use super::{SeMueve, WORKING, clock, smoke};
use crate::hilo::Estado;
use crate::tema::ConTintes as _;

/// How long the strip takes to go across once, in seconds.
const PASS: f32 = 2.4;
const HEIGHT: Pixels = px(2.);

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Shows {
    Nothing,
    Working,
    Waiting,
    Failed,
}

/// What the line says of a chat in that state. Having failed and waiting for the person matter more than anything.
pub fn shows(state: Estado) -> Shows {
    match state {
        Estado::Trabaja => Shows::Working,
        Estado::Espera => Shows::Waiting,
        Estado::Fallo => Shows::Failed,
        Estado::Duerme | Estado::Quieta | Estado::Lista => Shows::Nothing,
    }
}

/// How far across the strip is. One for all: the lines of all the chats slide together.
#[derive(Default)]
struct Slide(f32);

impl SeMueve for Slide {
    fn pasa(&mut self, segundos: f32) -> Duration {
        self.0 = (self.0 + segundos / PASS).fract();
        WORKING
    }
}

#[derive(Default)]
struct TheSlide(Option<Entity<Slide>>);

impl Global for TheSlide {}

fn the_slide(cx: &mut App) -> Entity<Slide> {
    if let Some(slide) = &cx.default_global::<TheSlide>().0 {
        return slide.clone();
    }
    let slide = cx.new(|_| Slide::default());
    cx.set_global(TheSlide(Some(slide.clone())));
    slide
}

/// The line of a chat in that state, as wide as it is let be. It always takes its place, so that nothing jumps.
pub fn line(state: Estado) -> impl IntoElement + Styled {
    let shows = shows(state);
    let moving = move |zone, window: &mut Window, cx: &mut App| {
        if shows == Shows::Working && !cx.reduce_motion() {
            let slide = the_slide(cx);
            let paint = move |slide: &mut Slide, window: &mut Window, cx: &mut Context<Slide>| {
                smoke::paint_strip(zone, 1., slide.0, window, cx);
            };
            clock::pon(&slide, paint, window, cx);
        }
    };
    let still = move |zone, _, window: &mut Window, cx: &mut App| {
        let t = cx.t();
        match shows {
            Shows::Working if cx.reduce_motion() => smoke::paint_strip(zone, 1., 0., window, cx),
            Shows::Waiting => window.paint_quad(fill(zone, t.accent())),
            Shows::Failed => window.paint_quad(fill(zone, t.error())),
            _ => {}
        }
    };
    canvas(moving, still).w_full().h(HEIGHT)
}

/// The words that say a chat is working, in a small pill with smoke along its lower edge.
pub fn pill(words: impl IntoElement, cx: &App) -> Div {
    let edge = div().absolute().left(px(6.)).right(px(6.)).bottom_0().child(smoke::strip(1., HEIGHT));
    let pill = div().relative().flex_none().h(px(24.)).flex().items_center().px_2().rounded(px(7.));
    pill.border_1().border_color(cx.t().line()).text_sm().child(words).child(edge)
}

#[cfg(test)]
mod tests {
    use super::{Shows, shows};
    use crate::hilo::Estado;

    #[test]
    fn it_says_something_only_while_working_waiting_or_failed() {
        assert_eq!(shows(Estado::Trabaja), Shows::Working);
        assert_eq!(shows(Estado::Espera), Shows::Waiting);
        assert_eq!(shows(Estado::Fallo), Shows::Failed);
        for idle in [Estado::Duerme, Estado::Quieta, Estado::Lista] {
            assert_eq!(shows(idle), Shows::Nothing);
        }
    }
}
