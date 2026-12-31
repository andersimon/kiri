//! A small ring that measures something: it fills clockwise from the top, with a dot where it has got to.

use std::f32::consts::TAU;

use gpui_kit::*;

/// How wide it is, and how thick the ring, its filled part and the dot are.
const LADO: f32 = 15.;
const HEBRA: f32 = 1.5;
const LUZ: f32 = 2.;
const NUDO: f32 = 4.4;

/// `parte` goes from 0 to 1. When it changes, the fill travels to the new place without jumps.
pub fn arco(parte: f32, luz: Hsla, hebra: Hsla) -> impl IntoElement {
    // One point lower: that way it is centred with the figures, which do not reach the top of their line.
    let hueco = div().relative().top(px(1.)).flex_none().size(px(LADO));
    hueco.with_spring("arco", corre_hasta(parte), move |hueco, parte| {
        let pinta = move |zona: Bounds<Pixels>, _, window: &mut Window, _: &mut App| {
            traza(zona, 1., HEBRA, hebra, window);
            traza(zona, parte, LUZ, luz, window);
            let nudo = Bounds::centered_at(en(zona, parte), size(px(NUDO), px(NUDO)));
            window.paint_quad(fill(nudo, luz).corner_radii(px(NUDO / 2.)));
        };
        hueco.child(canvas(|_, _, _| {}, pinta).size_full())
    })
}

/// How the fill of something that measures travels: it arrives and stays, without bouncing.
pub fn corre_hasta(parte: f32) -> SpringAnimation<f32> {
    SpringAnimation::new(SpringConfig::new(90., 19., 1.)).to(parte)
}

/// A place on the ring, which starts at the top and goes to the right.
fn en(zona: Bounds<Pixels>, parte: f32) -> Point<Pixels> {
    let radio = (LADO - NUDO) / 2.;
    let (seno, coseno) = (parte * TAU).sin_cos();
    zona.center() + point(px(radio * seno), px(-radio * coseno))
}

fn traza(zona: Bounds<Pixels>, hasta: f32, grosor: f32, color: Hsla, window: &mut Window) {
    const PASOS: f32 = 48.;
    let mut camino = PathBuilder::stroke(px(grosor));
    camino.move_to(en(zona, 0.));
    for paso in 1..=(PASOS * hasta).ceil() as u32 {
        camino.line_to(en(zona, (paso as f32 / PASOS).min(hasta)));
    }
    if let Ok(camino) = camino.build() {
        window.paint_path(camino, color);
    }
}
