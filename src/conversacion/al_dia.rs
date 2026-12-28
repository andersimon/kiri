//! Volver a un chat que ha seguido sin nadie delante: si la persona lo ha encendido, sale un botón, y el lobo cuenta en
//! cuatro líneas lo que ha pasado. Hasta que no se pulsa no se lee nada.

use gpui_kit::component::button::Button;
use gpui_kit::component::{Sizable as _, StyledExt as _};
use gpui_kit::*;
use rust_i18n::t;

use super::Conversacion;
use super::piezas::ANCHO;
use crate::ayuda::al_dia::{self, Contada, Label};
use crate::ayuda::{self, Ayuda, tarjeta};
use crate::hilo::Estado;
use crate::piezas::{ahora, duracion, hace_en};
use crate::tema::ConTintes as _;

#[derive(Default)]
pub(super) enum AlDia {
    #[default]
    Nada,
    /// Hay algo que contar, y por qué: lo que se le dice a la persona.
    Ofrece(String),
    Leyendo,
    Contado(Vec<Contada>),
    NoPuede(String),
}

/// «Ha terminado en 12 min 30 s».
fn como_ha_acabado(estado: Estado, segundos: Option<u64>) -> String {
    match (estado, segundos) {
        (Estado::Fallo, _) => t!("chat.recap.stopped").into_owned(),
        (_, Some(segundos)) => t!("chat.recap.took", time = duracion(segundos)).into_owned(),
        _ => t!("chat.recap.finished").into_owned(),
    }
}

fn cuanto_hace(cuando: u64) -> String {
    match ahora().saturating_sub(cuando) {
        86_400..=172_799 => t!("chat.recap.left_yesterday").into_owned(),
        _ => t!("chat.recap.left", time = hace_en(cuando, &crate::i18n::current())).into_owned(),
    }
}

impl Conversacion {
    /// La persona vuelve a ponerse delante. Si mientras no estaba ha acabado algo largo, se le ofrece contárselo.
    pub fn vuelven(&mut self, cx: &mut Context<Self>) {
        if matches!(self.estado, Estado::Lista | Estado::Fallo) && al_dia::merece(&self.charla.piezas) {
            let ayuda = Ayuda::puesta(cx);
            if Ayuda::se_puede(cx) && (ayuda.al_dia || !ayuda.al_dia_ofrecido) {
                self.al_dia = AlDia::Ofrece(como_ha_acabado(self.estado, self.tardo));
                cx.notify();
            }
        }
        self.vista(cx);
    }

    /// Se ha abierto un chat de otro día. A quien no lo ha encendido no se le ofrece aquí: al abrir Lup saldría en todos.
    pub(super) fn es_de_otro_dia(&mut self, cx: &mut Context<Self>) {
        let lleva = ahora().saturating_sub(self.hilo.cuando);
        if Ayuda::puesta(cx).al_dia && !self.trabaja() && al_dia::merece_al_volver(&self.charla.piezas, lleva) {
            self.al_dia = AlDia::Ofrece(cuanto_hace(self.hilo.cuando));
            cx.notify();
        }
    }

    /// Deja de enseñarlo. Devuelve si había algo que quitar.
    pub(super) fn olvida_lo_contado(&mut self, cx: &mut Context<Self>) -> bool {
        let habia = !matches!(std::mem::take(&mut self.al_dia), AlDia::Nada);
        if habia {
            cx.notify();
        }
        habia
    }

    fn que_lo_cuente(&mut self, cx: &mut Context<Self>) {
        // La primera vez, decir que sí es encenderlo.
        Ayuda::cambia(cx, |ayuda| (ayuda.al_dia, ayuda.al_dia_ofrecido) = (true, true));
        cx.notify();
        let quien = match Ayuda::quien(cx) {
            Ok(quien) => quien,
            Err(porque) => return self.al_dia = AlDia::NoPuede(porque),
        };
        self.al_dia = AlDia::Leyendo;
        let (ayuda, piezas) = (Ayuda::puesta(cx), self.charla.piezas.clone());
        let pide = cx.background_spawn(async move { ayuda::pon_al_dia(&quien, &ayuda, &piezas) });
        cx.spawn(async move |este, cx| {
            let traido = pide.await;
            este.update(cx, |este, cx| {
                Ayuda::cambia(cx, |ayuda| ayuda.apunta(&traido));
                // Si se ha cerrado mientras tanto, ya no interesa.
                if matches!(este.al_dia, AlDia::Leyendo) {
                    este.al_dia = match traido {
                        Ok(traido) => traido.que.map_or_else(|| AlDia::NoPuede(t!("chat.recap.nothing").into_owned()), AlDia::Contado),
                        Err(porque) => AlDia::NoPuede(porque),
                    };
                    cx.notify();
                }
            })
            .ok();
        })
        .detach();
    }

    pub(super) fn tarjeta_al_dia(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        let cierra = |nombre| {
            let al_cerrar = cx.listener(|este, _: &ClickEvent, _, cx| {
                este.olvida_lo_contado(cx);
            });
            (nombre, Box::new(al_cerrar) as Box<dyn Fn(&ClickEvent, &mut Window, &mut App)>)
        };
        let tarjeta = match &self.al_dia {
            AlDia::Nada => return None,
            AlDia::Ofrece(dicho) => {
                let ayuda = Ayuda::puesta(cx);
                let pon = Button::new("ponme-al-dia")
                    .xsmall()
                    .outline()
                    .label(t!("chat.recap.catch_me_up"))
                    .on_click(cx.listener(|este, _, _, cx| este.que_lo_cuente(cx)))
                    .into_any_element();
                if ayuda.al_dia {
                    tarjeta::linea(dicho.clone(), vec![pon], cierra(t!("chat.recap.not_now")), cx)
                } else {
                    let who = ayuda.de_quien(&crate::i18n::current());
                    let dicho = t!("chat.recap.offer", said = dicho, who = who).into_owned();
                    let no = cx.listener(|este, _: &ClickEvent, _, cx| {
                        Ayuda::cambia(cx, |ayuda| ayuda.al_dia_ofrecido = true);
                        este.olvida_lo_contado(cx);
                    });
                    tarjeta::linea(dicho, vec![pon], (t!("tidy.no_thanks"), Box::new(no)), cx)
                }
            }
            AlDia::Leyendo => tarjeta::linea(t!("chat.recap.reading"), vec![], cierra(t!("tidy.stop")), cx),
            AlDia::NoPuede(porque) => tarjeta::linea(porque.clone(), vec![], cierra(t!("tidy.close")), cx),
            AlDia::Contado(lineas) => tarjeta::hoja(t!("chat.recap.how_it_ended"), contado(lineas, cx), None, cierra("".into()).1, cx),
        };
        Some(div().w_full().max_w(ANCHO).mx_auto().pt_1().pb_2().child(tarjeta).into_any_element())
    }
}

fn con_mayuscula(dicho: &str) -> String {
    let mut letras = dicho.chars();
    letras.next().map_or_else(String::new, |primera| primera.to_uppercase().chain(letras).collect())
}

fn contado(lineas: &[Contada], cx: &App) -> Div {
    let (t, locale) = (cx.t(), crate::i18n::current());
    div().v_flex().gap_1().children(lineas.iter().map(|(palabra, dicho)| {
        // Lo único que pide algo a la persona se lee antes que lo demás.
        let le_toca = *palabra == Some(Label::YourTurn);
        let peso = if le_toca { FontWeight::SEMIBOLD } else { FontWeight::NORMAL };
        div()
            .flex()
            .gap_2()
            .children(palabra.map(|palabra| div().w(px(62.)).flex_none().text_color(t.lana_tenue()).child(palabra.shown(&locale))))
            .child(div().flex_1().min_w_0().font_weight(peso).child(con_mayuscula(dicho)))
    }))
}

#[cfg(test)]
mod pruebas {
    use super::{Estado, como_ha_acabado, con_mayuscula, cuanto_hace};
    use crate::piezas::ahora;

    #[test]
    fn cada_linea_empieza_con_mayuscula() {
        assert_eq!(["ñu en carta.md", "Ya", ""].map(con_mayuscula), ["Ñu en carta.md", "Ya", ""]);
    }

    #[test]
    fn se_dice_cuanto_ha_pasado() {
        assert_eq!(como_ha_acabado(Estado::Lista, Some(750)), "It finished in 12 min 30 s.");
        assert_eq!(como_ha_acabado(Estado::Lista, None), "It has finished.");
        assert_eq!(como_ha_acabado(Estado::Fallo, None), "It stopped before finishing.");
        assert_eq!(cuanto_hace(ahora() - 90_000), "You left it yesterday.");
        assert_eq!(cuanto_hace(ahora() - 300_000), "You left it 3 days ago.");
    }
}
