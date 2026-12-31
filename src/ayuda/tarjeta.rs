//! La tarjeta en la que kiri enseña lo suyo, encima del cuadro de escribir: igual en un chat que al empezar uno.

use gpui_kit::assets::IconName;
use gpui_kit::component::{Icon, Sizable as _, StyledExt as _};
use gpui_kit::*;
use rust_i18n::t;

use crate::piezas::boton;
use crate::tema::ConTintes as _;

type AlPulsar = Box<dyn Fn(&ClickEvent, &mut Window, &mut App)>;

fn caja(cx: &App) -> Div {
    let t = cx.t();
    div().v_flex().w_full().rounded(px(11.)).border_1().border_color(t.line()).bg(t.well()).text_sm()
}

/// The small sign of what kiri does by itself. No mascot here: it sits next to where one writes.
fn sign(cx: &App) -> Icon {
    Icon::new(IconName::PenLine).size(px(15.)).text_color(cx.t().ink_muted()).flex_none()
}

/// Una sola línea: lo que ofrece, lo que está haciendo o por qué no ha podido. A la derecha, sus botones.
pub fn linea(
    dicho: impl Into<SharedString>,
    botones: Vec<AnyElement>,
    cierra: (impl Into<SharedString>, AlPulsar),
    cx: &App,
) -> AnyElement {
    let (nombre, al_cerrar) = cierra;
    caja(cx)
        .child(
            div()
                .h_flex()
                .gap_2()
                .pl_3()
                .pr_1()
                .py(px(5.))
                .min_h(px(36.))
                .child(sign(cx))
                .child(div().flex_1().min_w_0().line_height(rems(1.25)).child(dicho.into()))
                .children(botones)
                .child(boton("close-the-help", IconName::X, nombre).xsmall().on_click(al_cerrar)),
        )
        .into_any_element()
}

/// A line with its buttons and no cross: it stays until the message goes.
pub fn fila(dicho: impl Into<SharedString>, botones: Vec<AnyElement>, cx: &App) -> AnyElement {
    caja(cx)
        .child(
            div()
                .h_flex()
                .flex_wrap()
                .gap_2()
                .pl_3()
                .pr_2()
                .py(px(5.))
                .min_h(px(36.))
                .child(sign(cx))
                .child(div().flex_1().min_w_0().line_height(rems(1.25)).child(dicho.into()))
                .children(botones),
        )
        .into_any_element()
}

/// Con más que decir: un título, lo que sea y sus botones debajo.
pub fn hoja(
    titulo: impl Into<SharedString>,
    dentro: impl IntoElement,
    botones: Option<Div>,
    al_cerrar: AlPulsar,
    cx: &App,
) -> AnyElement {
    caja(cx)
        .child(
            div()
                .h_flex()
                .gap_2()
                .pl_3()
                .pr_1()
                .pt(px(6.))
                .pb(px(2.))
                .child(sign(cx))
                .child(div().flex_1().min_w_0().truncate().font_weight(FontWeight::SEMIBOLD).child(titulo.into()))
                .child(boton("close-the-help", IconName::X, t!("tidy.close")).xsmall().on_click(al_cerrar)),
        )
        .child(
            div().id("the-help").max_h(px(260.)).overflow_y_scroll().pt(px(2.)).pl(px(40.)).pr_4().pb_3().line_height(rems(1.4)).child(dentro),
        )
        .children(botones.map(|botones| botones.pl(px(36.)).pr_3().pb_3()))
        .into_any_element()
}
