//! Lo que se abre encima de la vista: una hoja con su título, lo de dentro y sus botones.

use gpui_kit::assets::IconName;
use gpui_kit::component::StyledExt as _;
use gpui_kit::component::button::{Button, ButtonVariants as _};
use gpui_kit::component::input::Escape;
use gpui_kit::component::Sizable as _;
use gpui_kit::*;
use rust_i18n::t;

use super::{Cambios, Hoja, Mira};
use crate::piezas::{boton, nombre_de};
use crate::repo::{Estado, Tocado};
use crate::tema::ConTintes as _;

impl Cambios {
    pub(super) fn abre_la_hoja(&mut self, hoja: Hoja, window: &mut Window, cx: &mut Context<Self>) {
        // Si lleva algo que escribir, ahí va el teclado.
        let foco = match &hoja {
            Hoja::Manda(manda) => manda.foco(cx),
            _ => self.foco_hoja.clone(),
        };
        self.hoja = Some(hoja);
        foco.focus(window, cx);
        cx.notify();
    }

    pub(super) fn cierra_la_hoja(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(hoja) = self.hoja.take() {
            if let Hoja::Manda(manda) = &hoja {
                self.keep_the_message(manda, cx);
            }
            self.foco.focus(window, cx);
            cx.notify();
        }
    }

    pub(super) fn pinta_la_hoja(&self, window: &mut Window, cx: &mut Context<Self>) -> Option<impl IntoElement + use<>> {
        let t = cx.t();
        let (titulo, dentro, pie) = match self.hoja.as_ref()? {
            Hoja::Manda(manda) => self.la_hoja_de_mandar(manda, window, cx),
            Hoja::Rama => self.la_hoja_de_la_rama(cx),
            Hoja::Quita(tocado) => self.la_hoja_de_quitar(tocado, cx),
        };
        let cabecera = div()
            .h_flex()
            .flex_none()
            .gap_2()
            .pl_4()
            .pr_2()
            .pt_3()
            .pb_2()
            .child(div().flex_1().min_w_0().truncate().font_weight(FontWeight::SEMIBOLD).child(titulo))
            .child(
                boton("cierra-la-hoja", IconName::X, t!("changes.close"))
                    .on_click(cx.listener(|este, _, window, cx| este.cierra_la_hoja(window, cx))),
            );
        let hoja = div()
            .id("la-hoja")
            .v_flex()
            .w(px(520.))
            .max_w(relative(0.94))
            .max_h(relative(0.92))
            .rounded(px(14.))
            .border_1()
            .border_color(t.hebra_fuerte())
            .bg(t.realce())
            .shadow_lg()
            .text_sm()
            .track_focus(&self.foco_hoja)
            .key_context("Input")
            .capture_action(cx.listener(|este, _: &Escape, window, cx| {
                cx.stop_propagation();
                este.cierra_la_hoja(window, cx);
            }))
            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
            .child(cabecera)
            .child(div().id("dentro-de-la-hoja").flex_1().min_h_0().overflow_y_scroll().px_4().pt_1().pb_4().child(dentro))
            .children(pie.map(|pie| div().flex_none().px_4().py_3().border_t_1().border_color(t.hebra()).child(pie)));
        Some(
            div()
                .id("velo-de-los-cambios")
                .absolute()
                .inset_0()
                .occlude()
                .flex()
                .justify_center()
                .items_center()
                .bg(black().opacity(if t.oscuro { 0.35 } else { 0.18 }))
                .on_mouse_down(
                    MouseButton::Left,
                    cx.listener(|este, _, window, cx| {
                        // Al pulsar fuera, el teclado se iría a lo de debajo.
                        window.prevent_default();
                        este.cierra_la_hoja(window, cx);
                    }),
                )
                .child(hoja),
        )
    }

    // -----------------------------------------------------------------------------------------
    // Quitar un archivo entero, que se pregunta antes

    fn la_hoja_de_quitar(&self, tocado: &Tocado, cx: &mut Context<Self>) -> (String, AnyElement, Option<AnyElement>) {
        let t = cx.t();
        let nombre = nombre_de(std::path::Path::new(&tocado.ruta));
        let last_commit = self.mira == Mira::Todo;
        let cuenta = self.cuentas.get(&tocado.ruta).copied();
        let cuenta = cuenta.or_else(|| self.parches.get(&tocado.ruta).map(|parche| parche.cuenta())).unwrap_or_default();
        let (titulo, que, boton) = match tocado.estado {
            Estado::Nuevo => (
                t!("changes.bin_title", name = nombre),
                t!("changes.bin_detail"),
                t!("changes.bin_button"),
            ),
            Estado::Borrado => (
                t!("changes.back_title", name = nombre),
                if last_commit { t!("changes.back_detail_commit") } else { t!("changes.back_detail_message") },
                t!("changes.back_button"),
            ),
            _ => (
                t!("changes.remove_title", name = nombre),
                {
                    let how = if last_commit { t!("changes.remove_detail_commit") } else { t!("changes.remove_detail_message") };
                    format!("{how}{}", lo_que_se_va(cuenta)).into()
                },
                t!("changes.remove_button"),
            ),
        };
        let dentro = div()
            .v_flex()
            .gap_2()
            .child(que)
            .child(div().text_color(t.lana_tenue()).child(t!("changes.can_undo", path = tocado.ruta)));
        let botones = div()
            .h_flex()
            .justify_end()
            .gap_2()
            .child(
                Button::new("no-lo-quites")
                    .ghost()
                    .small()
                    .label(t!("changes.leave"))
                    .on_click(cx.listener(|este, _, window, cx| este.cierra_la_hoja(window, cx))),
            )
            .child(Button::new("quita-el-archivo").primary().small().label(boton).on_click(cx.listener({
                let tocado = tocado.clone();
                move |este, _, window, cx| {
                    este.cierra_la_hoja(window, cx);
                    este.quita_el_archivo(tocado.clone(), window, cx);
                }
            })));
        (titulo.into_owned(), dentro.into_any_element(), Some(botones.into_any_element()))
    }
}

/// Las líneas que se van y las que vuelven, al quitar lo que cambia un archivo.
fn lo_que_se_va((pone, quita): (usize, usize)) -> String {
    let van = match pone {
        0 => None,
        1 => Some(t!("changes.goes_one").into_owned()),
        varias => Some(t!("changes.goes", count = varias).into_owned()),
    };
    let vuelven = match quita {
        0 => None,
        1 => Some(t!("changes.returns_one").into_owned()),
        varias => Some(t!("changes.returns", count = varias).into_owned()),
    };
    let frase = crate::i18n::and(&van.into_iter().chain(vuelven).collect::<Vec<_>>(), &crate::i18n::current());
    let mut letras = frase.chars();
    letras.next().map_or(String::new(), |primera| format!(" {}{}.", primera.to_uppercase(), letras.as_str()))
}

#[cfg(test)]
mod pruebas {
    use super::lo_que_se_va;

    #[test]
    fn se_dice_cuantas_lineas_se_van_y_cuantas_vuelven() {
        assert_eq!(lo_que_se_va((0, 0)), "");
        assert_eq!(lo_que_se_va((1, 0)), " 1 new line is removed.");
        assert_eq!(lo_que_se_va((0, 3)), " 3 lines from before come back.");
        assert_eq!(lo_que_se_va((1, 1)), " 1 new line is removed and 1 line from before comes back.");
        assert_eq!(lo_que_se_va((4, 6)), " 4 new lines are removed and 6 lines from before come back.");
    }
}
