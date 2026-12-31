//! A 2px bar that measures something: how full a chat is, how much of a quota is used, how many tasks are done.

use gpui_kit::*;

use super::{corre_hasta, smoke};

const THICK: f32 = 2.;

/// What the measured part is painted with.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Fill {
    /// The smoke, laid over the whole bar: what is measured uncovers it.
    Smoke,
    /// One color: past a warning, or where the measure is not of a quota or of the context.
    Solid(Hsla),
}

impl From<Hsla> for Fill {
    fn from(color: Hsla) -> Self {
        Self::Solid(color)
    }
}

/// `parte` goes from 0 to 1. `marca` is a still tick, to point at a place, and `alto` the room the bar takes. In a list
/// of several, each goes inside something with its own name.
pub fn tendida(
    parte: f32,
    marca: Option<(f32, Hsla)>,
    alto: f32,
    fill: impl Into<Fill>,
    floja: Hsla,
) -> impl IntoElement {
    let fill = fill.into();
    let row = move || div().absolute().top(px((alto - THICK) / 2.)).left_0().h(px(THICK));
    let measured = div().absolute().inset_0().with_spring("measured", corre_hasta(parte), move |hueco, parte| {
        match fill {
            Fill::Solid(color) => hueco.child(row().w(relative(parte.clamp(0., 1.))).bg(color)),
            Fill::Smoke => hueco.child(row().w_full().child(smoke::strip(parte, px(THICK)))),
        }
    });
    let tick = move |(en, color): (f32, Hsla)| {
        let high = alto * 0.6;
        let tick = div().absolute().left(relative(en)).ml(px(-THICK / 2.)).top(px((alto - high) / 2.));
        tick.w(px(THICK)).h(px(high)).bg(color)
    };
    div().relative().w_full().h(px(alto)).child(row().w_full().bg(floja)).child(measured).children(marca.map(tick))
}
