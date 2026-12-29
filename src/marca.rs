//! The wolf: it looks at you head on, with one half-shut eye under a heavy brow.
//!
//! On white it is the same drawing, in black. The shapes are in `recursos/marca/wolf.mjs`, and `dibuja.mjs` there
//! makes the files with them.

use std::sync::Arc;

use gpui_kit::*;

use crate::tema::ConTintes as _;

#[derive(Clone, Copy, PartialEq)]
pub enum Cara {
    /// Con el párpado a media asta.
    Tranquila,
    /// Con el ojo abierto: se ha enterado de algo.
    Atenta,
}

/// Below this goes the simple drawing: whole ears, plainer cheeks, a thicker brow and a bigger eye.
const PEQUENO: f32 = 36.;

/// The same one as in the icon.
pub fn lobo(lado: f32, cara: Cara, cx: &App) -> Img {
    pinta(lado, dibujo(lado, cara, cx))
}

/// The head of the one that looks over the box, without brow or eye: they move, and are painted apart (`lobo.rs`).
pub fn asomado(oscuro: bool, lado: f32) -> Arc<Image> {
    let dibujo = if oscuro {
        include_str!("../recursos/marca/noche-asomado.svg")
    } else {
        include_str!("../recursos/marca/dia-asomado.svg")
    };
    al_doble(lado, dibujo)
}

fn dibujo(lado: f32, cara: Cara, cx: &App) -> &'static str {
    match (cx.t().oscuro, lado < PEQUENO, cara) {
        (true, true, Cara::Tranquila) => include_str!("../recursos/marca/noche-pequeno.svg"),
        (true, true, Cara::Atenta) => include_str!("../recursos/marca/noche-pequeno-atento.svg"),
        (false, true, Cara::Tranquila) => include_str!("../recursos/marca/dia-pequeno.svg"),
        (false, true, Cara::Atenta) => include_str!("../recursos/marca/dia-pequeno-atento.svg"),
        (true, false, Cara::Tranquila) => include_str!("../recursos/marca/noche.svg"),
        (true, false, Cara::Atenta) => include_str!("../recursos/marca/noche-atento.svg"),
        (false, false, Cara::Tranquila) => include_str!("../recursos/marca/dia.svg"),
        (false, false, Cara::Atenta) => include_str!("../recursos/marca/dia-atento.svg"),
    }
}

fn pinta(lado: f32, dibujo: &str) -> Img {
    img(al_doble(lado, dibujo)).size(px(lado)).flex_none()
}

/// Al doble de grande, para encogerlo al pintar: así los bordes salen finos.
fn al_doble(lado: f32, dibujo: &str) -> Arc<Image> {
    let doble = lado * 2.;
    let dibujo = dibujo.replacen("<svg ", &format!("<svg width=\"{doble}\" height=\"{doble}\" "), 1);
    Arc::new(Image::from_bytes(ImageFormat::Svg, dibujo.into_bytes()))
}

#[cfg(test)]
mod pruebas {
    use super::asomado;

    #[test]
    fn the_peeking_one_is_the_head_alone() {
        for oscuro in [true, false] {
            let imagen = asomado(oscuro, 60.);
            let dibujo = std::str::from_utf8(imagen.bytes()).unwrap();
            // The two sides and the chin: no eye, and nothing behind.
            assert!(!dibujo.contains("#2B66FF") && !dibujo.contains("stroke"));
            assert_eq!(dibujo.matches("<path").count(), 3);
        }
    }
}
