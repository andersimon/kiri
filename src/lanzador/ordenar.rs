//! Ordenar lo escrito antes de empezar un hilo. Con una sola IA elegida, también se propone con qué modelo.

use std::sync::Arc;

use gpui_kit::*;

use super::Lanzador;
use crate::ayuda::{AvisoPreparador, Borrador, Preparador};
use crate::conversacion::replace_box;
use crate::guardado::Gusto;
use crate::ias::Ia;

impl Lanzador {
    pub(super) fn boton_de_ordenar(&self, cx: &mut Context<Self>) -> Option<impl IntoElement + use<>> {
        let letters = self.entrada.read(cx).value().trim().chars().count();
        let button = Preparador::boton(&self.preparador, letters, cx)?;
        Some(button.on_click(cx.listener(|este, _, window, cx| {
            este.entrada.update(cx, |entrada, cx| entrada.focus(window, cx));
            este.que_lo_ordene(cx);
        })))
    }

    pub(super) fn tarjeta_de_ordenar(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        Preparador::tarjeta(&self.preparador, cx)
    }

    /// La única con la que se va a empezar. Con varias, cada una sigue con el suyo.
    fn con_una_sola(&self, cx: &App) -> Option<Ia> {
        <[Ia; 1]>::try_from(self.quienes(cx)).ok().map(|[ia]| ia)
    }

    pub(super) fn que_lo_ordene(&mut self, cx: &mut Context<Self>) {
        let una = self.con_una_sola(cx);
        let sabe = una.map_or_else(Arc::default, |ia| self.sabe(ia, cx));
        let borrador = Borrador {
            escrito: self.entrada.read(cx).value().to_string(),
            antes: vec![],
            ya_va_con: una.and_then(|ia| self.uso(ia).va(&sabe)),
            sabe,
        };
        self.preparador.update(cx, |preparador, cx| preparador.pide(borrador, cx));
    }

    /// Changes to the model kiri proposes, for one thread. Returns what there was.
    fn take_model(&mut self, (model, thinking): &(String, Option<String>), cx: &mut Context<Self>) -> Option<Gusto> {
        let ia = self.con_una_sola(cx)?;
        let before = Gusto::de(ia, &self.gustos);
        let new = self.uso(ia).con_los_dos(model, thinking.as_deref(), &self.sabe(ia, cx));
        self.pon_gusto(&new, cx);
        self.antes_de_la_ayuda.get_or_insert_with(|| before.clone());
        Some(before)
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
                let gusto = proposal.modelo.as_ref().filter(|_| *with_model).and_then(|model| self.take_model(model, cx));
                replace_box(&proposal.texto, &self.entrada, window, cx);
                let proposal = (**proposal).clone();
                self.preparador.update(cx, |preparador, cx| preparador.replaced(&now, proposal, gusto, cx));
            }
            AvisoPreparador::Model(model) => {
                if let Some(before) = self.take_model(model, cx) {
                    self.preparador.update(cx, |preparador, cx| preparador.model_taken(before, cx));
                }
            }
            AvisoPreparador::Vuelve { texto, gusto } => {
                if let Some(gusto) = gusto {
                    // As from the list: a key that costs money lasts one thread.
                    self.paga_con(gusto, cx);
                    self.elige_gusto(gusto, cx);
                }
                replace_box(texto, &self.entrada, window, cx);
            }
        }
    }

    /// El hilo ya ha empezado con el modelo de kiri: el siguiente, con el que tenía la persona.
    pub(super) fn vuelve_de_la_ayuda(&mut self, cx: &mut Context<Self>) {
        if let Some(gusto) = self.antes_de_la_ayuda.take() {
            self.pon_gusto(&gusto, cx);
        }
    }
}
