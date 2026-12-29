//! Ordenar lo escrito antes de mandarlo, desde el cuadro de un chat.

use gpui_kit::*;

use super::elegir::lo_elegido;
use super::piezas::ANCHO;
use super::{Conversacion, replace_box};
use crate::ayuda::{self, AvisoPreparador, Borrador, Preparador};
use crate::guardado::Gusto;

impl Conversacion {
    pub(super) fn boton_de_ordenar(&self, cx: &mut Context<Self>) -> Option<impl IntoElement + use<>> {
        let letters = self.entrada.read(cx).value().trim().chars().count();
        let button = Preparador::boton(&self.preparador, letters, cx)?;
        Some(button.on_click(cx.listener(|este, _, window, cx| {
            este.entrada.update(cx, |entrada, cx| entrada.focus(window, cx));
            este.que_lo_ordene(cx);
        })))
    }

    pub(super) fn tarjeta_de_ordenar(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        let tarjeta = Preparador::tarjeta(&self.preparador, cx)?;
        Some(div().w_full().max_w(ANCHO).mx_auto().pt_1().pb_2().child(tarjeta).into_any_element())
    }

    pub(super) fn que_lo_ordene(&mut self, cx: &mut Context<Self>) {
        let sabe = self.sabe(cx);
        let borrador = Borrador {
            escrito: self.entrada.read(cx).value().to_string(),
            antes: ayuda::lo_dicho(&self.charla.piezas),
            ya_va_con: self.uso().va(&sabe),
            sabe,
        };
        self.preparador.update(cx, |preparador, cx| preparador.pide(borrador, cx));
    }

    /// Changes to the model the wolf proposes. Returns what there was.
    fn take_model(&mut self, (model, thinking): &(String, Option<String>), cx: &mut Context<Self>) -> Gusto {
        let before = lo_elegido(&self.hilo);
        let new = self.uso().con_los_dos(model, thinking.as_deref(), &self.sabe(cx));
        self.pon_modelo(&new, cx);
        before
    }

    pub(super) fn oye_al_preparador(
        &mut self,
        _: &Entity<Preparador>,
        aviso: &AvisoPreparador,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let now = self.entrada.read(cx).value().to_string();
        // What they press leaves the keyboard in the box. An answer that arrives does not move it: they may be elsewhere.
        if !matches!(aviso, AvisoPreparador::Arrived(_)) {
            self.entrada.update(cx, |entrada, cx| entrada.focus(window, cx));
        }
        match aviso {
            AvisoPreparador::Arrived(proposal) => {
                let proposal = (**proposal).clone();
                let tidy = self.preparador.update(cx, |preparador, cx| preparador.arrived(proposal, &now, cx));
                if let Some(text) = tidy {
                    replace_box(&text, &self.entrada, window, cx);
                }
            }
            AvisoPreparador::Use { proposal, with_model } => {
                let gusto = proposal.modelo.as_ref().filter(|_| *with_model).map(|model| self.take_model(model, cx));
                replace_box(&proposal.texto, &self.entrada, window, cx);
                let proposal = (**proposal).clone();
                self.preparador.update(cx, |preparador, cx| preparador.replaced(&now, proposal, gusto, cx));
            }
            AvisoPreparador::Model(model) => {
                let before = self.take_model(model, cx);
                self.preparador.update(cx, |preparador, cx| preparador.model_taken(before, cx));
            }
            AvisoPreparador::Vuelve { texto, gusto } => {
                if let Some(gusto) = gusto {
                    self.pon_modelo(gusto, cx);
                }
                replace_box(texto, &self.entrada, window, cx);
            }
        }
    }

    /// Lo que enseñe el lobo, sea lo que ha contado o lo que propone. Devuelve si había algo que quitar.
    pub(super) fn quita_lo_del_lobo(&mut self, cx: &mut Context<Self>) -> bool {
        self.preparador.update(cx, |preparador, cx| preparador.dismiss(cx)) || self.olvida_lo_contado(cx)
    }
}
