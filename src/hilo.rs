//! The sign of each thread: a small drawing that says how it is going. It goes along its track while it works, a full
//! square waits for the person, its outline has finished and nobody has seen it, and a cut track has failed.
//!
//! Its word always goes beside it: the shape alone is not enough for someone who does not know it.

use std::borrow::Cow;
use std::time::Duration;

use gpui_kit::*;
use rust_i18n::t;

use crate::motion::{self, SeMueve};
use crate::tema::Tintes;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Estado {
    /// De otro día: no hay nada en marcha.
    #[default]
    Duerme,
    /// Abierta y sin nada pendiente.
    Quieta,
    Trabaja,
    /// Te toca a ti: ha preguntado algo o pide permiso.
    Espera,
    /// Ha acabado y todavía no lo has visto.
    Lista,
    Fallo,
}

impl Estado {
    pub fn palabra(self) -> Cow<'static, str> {
        match self {
            Estado::Duerme | Estado::Quieta => "".into(),
            Estado::Trabaja => t!("status.working"),
            Estado::Espera => t!("status.waiting"),
            Estado::Lista => t!("status.done"),
            Estado::Fallo => t!("status.failed"),
        }
    }

    /// Las que hay que mirar, para el aviso de arriba.
    pub fn te_llama(self) -> bool {
        matches!(self, Estado::Espera | Estado::Lista | Estado::Fallo)
    }

    pub fn color(self, t: &Tintes) -> Hsla {
        match self {
            Estado::Espera => t.accent_ink(),
            Estado::Fallo => t.error(),
            Estado::Trabaja | Estado::Lista => t.ink(),
            Estado::Quieta => t.ink_muted(),
            Estado::Duerme => t.ink_muted().opacity(0.6),
        }
    }
}

/// How far the segment of the ones that work is along its track, from 0 to 1. One for all: they go together.
#[derive(Default)]
struct Slide(f32);

/// How long it takes to go along once, in seconds.
const PASS: f32 = 1.4;

impl SeMueve for Slide {
    fn pasa(&mut self, seconds: f32) -> Duration {
        self.0 = (self.0 + seconds / PASS).fract();
        Duration::from_millis(90)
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

const SIZE: (f32, f32) = (22., 14.);

/// The sign of a thread. If it works it moves, and is painted over what is still.
pub fn glifo(estado: Estado, color: Hsla, cx: &App) -> impl IntoElement + use<> {
    let moves = estado == Estado::Trabaja && !cx.reduce_motion();
    let moving = move |zone, window: &mut Window, cx: &mut App| {
        if moves {
            let slide = the_slide(cx);
            motion::pon(&slide, move |slide, window, _| paint(estado, color, slide.0, zone, window), window, cx);
        }
    };
    let still = move |zone, _, window: &mut Window, _: &mut App| {
        if !moves {
            paint(estado, color, 0.5, zone, window);
        }
    };
    canvas(moving, still).w(px(SIZE.0)).h(px(SIZE.1)).flex_none()
}

/// The same without moving, for what is painted in front of everything.
pub fn glifo_quieto(estado: Estado, color: Hsla) -> impl IntoElement {
    canvas(|_, _, _| {}, move |zone, _, window, _| paint(estado, color, 0.5, zone, window))
        .w(px(SIZE.0))
        .h(px(SIZE.1))
        .flex_none()
}

/// A rectangle of the drawing: left, top, width and height, on a grid of 22 by 14.
type Piece = [f32; 4];

/// The track of the ones that work, and how long the segment that goes along it is.
const TRACK: Piece = [2., 6., 18., 2.];
const SEGMENT: f32 = 7.;

/// Where the segment is. It comes in from one end and leaves by the other, and is never seen off its track.
fn segment(part: f32) -> Piece {
    let [left, top, wide, high] = TRACK;
    let from = left - SEGMENT + part.clamp(0., 1.) * (wide + SEGMENT);
    let (start, end) = (from.max(left), (from + SEGMENT).min(left + wide));
    [start, top, (end - start).max(0.), high]
}

fn paint(estado: Estado, color: Hsla, part: f32, zone: Bounds<Pixels>, window: &mut Window) {
    let (across, down) = (f32::from(zone.size.width) / SIZE.0, f32::from(zone.size.height) / SIZE.1);
    let mut solid = |[left, top, wide, high]: Piece, color: Hsla| {
        let corner = zone.origin + point(px(left * across), px(top * down));
        window.paint_quad(fill(Bounds::new(corner, size(px(wide * across), px(high * down))), color));
    };
    match estado {
        Estado::Trabaja => {
            solid(TRACK, color.opacity(0.28));
            solid(segment(part), color);
        }
        // A full square: the one that points.
        Estado::Espera => solid([7., 3., 8., 8.], color),
        // Its outline: there is something to look at in it.
        Estado::Lista => {
            for side in [[7., 3., 8., 1.5], [7., 9.5, 8., 1.5], [7., 4.5, 1.5, 5.], [13.5, 4.5, 1.5, 5.]] {
                solid(side, color);
            }
        }
        // The track, cut in the middle.
        Estado::Fallo => {
            solid([2., 6., 6., 2.], color);
            solid([14., 6., 6., 2.], color);
            solid([10., 2.5, 2., 9.], color);
        }
        Estado::Quieta | Estado::Duerme => solid([7., 6., 8., 2.], color),
    }
}

#[cfg(test)]
mod tests {
    use super::{TRACK, segment};

    #[test]
    fn the_segment_goes_from_end_to_end_and_never_off_its_track() {
        let [left, _, wide, _] = TRACK;
        for part in (0..=24).map(|n| n as f32 / 24.) {
            let [from, _, long, _] = segment(part);
            assert!(from >= left && from + long <= left + wide + 0.001, "{part}: {from} {long}");
        }
        assert_eq!((segment(0.)[2], segment(1.)[2]), (0., 0.));
        assert!(segment(0.5)[2] > 6.9);
    }
}
