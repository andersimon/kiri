//! Cómo se ve cada cosa que pasa en una conversación.

use std::path::PathBuf;

use gpui_kit::component::button::{Button, ButtonVariants as _};
use gpui_kit::component::text::{TextView, TextViewState};
use gpui_kit::assets::IconName;
use gpui_kit::component::{Icon, Sizable as _, StyledExt as _};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;
use rust_i18n::t;

use super::antes::{con_su_tono, raya};
use super::enlaces::{abre_enlace, enlaza, images_as_links};
use super::volver::grupo_de;
use super::{AvisoHilo, Conversacion};
use crate::charla::{Hecho, Pieza};
use crate::cuentas::Paso as Gestion;
use crate::marcar::Texto;
use crate::sugerencias::named;
use crate::tema::{ConTintes as _, FIJA};


/// El ancho a partir del cual una línea se hace larga de leer.
pub const ANCHO: Pixels = px(800.);

/// Mensajes de la persona más largos que esto se enseñan plegados.
const LINEAS_PERSONA: usize = 14;

/// Una respuesta, lista para dibujarse.
pub(super) struct Escrito {
    pub estado: Entity<TextViewState>,
    /// Ya acabada: si nombra algún sitio del código, como queda con ellos enlazados.
    enlazado: Option<Option<String>>,
    /// Once finished, the images of the disk it names.
    pub named: Option<Vec<PathBuf>>,
}

impl Escrito {
    pub fn cambia(&mut self, texto: &str, cx: &mut App) {
        (self.enlazado, self.named) = (None, None);
        self.estado.update(cx, |estado, cx| estado.set_text(&images_as_links(texto), cx));
    }
}

/// Cuánto aire lleva encima cada pieza, según lo que hay antes: los pasos van más juntos y lo que
/// dice la persona abre un trozo nuevo.
fn aire(antes: Option<&Pieza>, esta: &Pieza) -> Pixels {
    use Pieza::*;
    match (antes, esta) {
        (None, _) => px(12.),
        (_, Persona { .. } | DeNuevo | Resumido(_) | Refreshed(_)) => px(28.),
        (Some(Persona { .. }), _) => px(14.),
        (Some(Paso(_) | Pensado { .. }), Paso(_) | Pensado { .. }) => px(6.),
        _ => px(12.),
    }
}

impl Conversacion {
    pub(super) fn fila(&mut self, ix: usize, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let Some(pieza) = self.la_charla().piezas.get(ix).cloned() else {
            return Empty.into_any_element();
        };
        if !pieza.se_ve() {
            return Empty.into_any_element();
        }
        self.marcado.pieza(ix);
        let es_ultima = ix + 1 == self.la_charla().piezas.len();
        // The focus view answers first: in a turn that has not been opened, nothing is grouped.
        let turn = self.in_turn(ix, cx);
        // Lo que se ha juntado con otros pasos solo ocupa si es él quien lleva la línea o si se ha abierto.
        let (tanda, se_ve) = match &turn {
            Some(turn) if turn.folded => (None, !turn.hidden),
            _ => self.en_su_tanda(ix),
        };
        let has_turn_line = turn.as_ref().is_some_and(|turn| turn.line.is_some());
        if tanda.is_none() && !se_ve && !has_turn_line {
            return if es_ultima { div().pb_5().into_any_element() } else { Empty.into_any_element() };
        }
        let encima = match &turn {
            None => aire(self.la_charla().piezas[..ix].iter().rfind(|antes| antes.se_ve()), &pieza),
            Some(_) => match self.shown_before(ix) {
                (_, true) => px(10.),
                (before, false) => aire(before, &pieza),
            },
        };
        let turn_line = turn.and_then(|turn| turn.line).map(|turn| self.turn_line(turn, cx));
        // What goes right under its turn's line is apart from it.
        let under = turn_line.is_some().then(|| match pieza {
            Pieza::Paso(_) | Pieza::Pensado { .. } => px(6.),
            _ => px(10.),
        });
        let linea = tanda.map(|tanda| self.linea_de_la_tanda(tanda, cx));
        let dibujada = match pieza {
            _ if !se_ve => Empty.into_any_element(),
            Pieza::Persona { texto, imagenes, kept, .. } => self.persona(ix, texto, imagenes, &kept, cx),
            Pieza::Respuesta { texto, acabada } => self.respuesta(ix, texto, acabada, cx),
            Pieza::Pensado { texto, acabado } => self.pensado(ix, texto, acabado, cx),
            Pieza::Paso(paso) => self.paso(ix, &paso, cx),
            Pieza::Lista(cosas) => self.lista_de_cosas(&cosas, cx),
            Pieza::Aviso(aviso) => self.aviso(aviso, cx),
            Pieza::Error(error) => self.error(ix, error, es_ultima, cx),
            Pieza::DeNuevo => raya(t!("chat.fresh_from_here"), cx).into_any_element(),
            Pieza::Refreshed(line) => self.refreshed_row(ix, &line, cx),
            Pieza::Resumido(resumen) => self.resumido(ix, resumen, cx),
        };
        let dentro = con_su_tono(div().relative().w_full().max_w(ANCHO).mx_auto(), self.ya_no_lo_recuerda(ix));
        div()
            .w_full()
            .pt(encima)
            .when(es_ultima, |fila| fila.pb_5())
            .group(grupo_de(ix))
            .children(self.mas_arriba(ix, cx))
            .child(
                dentro
                    .children(turn_line)
                    .children(under.filter(|_| se_ve || linea.is_some()).map(|gap| div().h(gap)))
                    .children(linea)
                    .child(dibujada)
                    .children(self.luz_de(ix, window, cx))
                    .children(self.que_hacer_con(ix, window, cx).filter(|_| se_ve)),
            )
            .into_any_element()
    }

    pub(super) fn cambia_abierta(&mut self, ix: usize, cx: &mut Context<Self>) {
        if !self.las_abiertas_mut().remove(&ix) {
            self.las_abiertas_mut().insert(ix);
        }
        self.la_lista().clone().update(cx, |lista, cx| {
            lista.remeasure_items(ix..ix + 1, cx);
        });
        cx.notify();
    }

    fn persona(&mut self, ix: usize, texto: String, imagenes: usize, kept: &[String], cx: &mut Context<Self>) -> AnyElement {
        let frames = self.sent_frames(ix, kept, cx);
        // Those of before, and any that has gone to make room, are only counted.
        let unseen = imagenes.saturating_sub(frames.1);
        let t = cx.t();
        let largo = texto.lines().count();
        let plegado = largo > LINEAS_PERSONA && !self.las_abiertas().contains(&ix);
        // Aunque esté plegado, se marca y se copia entero.
        let trozo = self.marcado.trozo(texto.clone());
        let visible = if plegado {
            texto.lines().take(LINEAS_PERSONA - 4).collect::<Vec<_>>().join("\n")
        } else {
            texto
        };
        div()
            .v_flex()
            .gap_2()
            .px_4()
            .py_3()
            .rounded(px(11.))
            .bg(t.card())
            .when(!visible.is_empty(), |caja| {
                caja.child(div().font_weight(FontWeight::MEDIUM).child(trozo.pinta_en_crudo(0, visible.clone(), &named::standing_out(&visible, &t), cx)))
            })
            .when(largo > LINEAS_PERSONA, |caja| {
                let texto = if plegado { t!("chat.see_lines", count = largo) } else { t!("chat.show_less") };
                caja.child(
                    div()
                        .id(("plegar", ix))
                        .text_sm()
                        .text_color(t.ink_muted())
                        .cursor_pointer()
                        .hover(|s| s.text_color(t.ink()))
                        .child(texto)
                        .on_click(cx.listener(move |este, _, _, cx| este.cambia_abierta(ix, cx))),
                )
            })
            .children((!frames.0.is_empty()).then(|| div().h_flex().flex_wrap().items_end().gap_2().children(frames.0)))
            .when(unseen > 0, |caja| {
                let texto = if unseen == 1 { t!("chat.one_image") } else { t!("chat.images", count = unseen) };
                caja.child(
                    div()
                        .h_flex()
                        .gap_1p5()
                        .text_sm()
                        .text_color(t.ink_muted())
                        .child(Icon::new(Self::icono_de_adjunto()).small())
                        .child(texto),
                )
            })
            .into_any_element()
    }

    fn texto_con_formato(&mut self, ix: usize, texto: &str, acabada: bool, cx: &mut Context<Self>) -> Div {
        let proyecto = self.hilo.proyecto.clone();
        let escrito = self.los_textos().entry(ix).or_insert_with(|| Escrito {
            estado: cx.new(|cx| TextViewState::markdown(&images_as_links(texto), cx)),
            enlazado: None,
            named: None,
        });
        // Mientras escribe no se busca: se haría con cada palabra, y cambiaría bajo los ojos.
        if acabada && escrito.enlazado.is_none() {
            let enlazado = enlaza(texto, |ruta| crate::local::file(&proyecto, ruta).is_some());
            if let Some(enlazado) = &enlazado {
                escrito.estado.update(cx, |estado, cx| estado.set_text(&images_as_links(enlazado), cx));
            }
            escrito.enlazado = Some(enlazado);
        }
        let texto = escrito.enlazado.as_ref().and_then(Option::as_deref).unwrap_or(texto);
        let (estado, texto) = (escrito.estado.clone(), texto.to_string());
        let este = cx.entity().downgrade();
        let de_aqui = este.clone();
        let vista = TextView::new(&estado)
            .image_source(no_image)
            .stream_fade(!acabada && !cx.reduce_motion())
            .code_block_actions(move |bloque, _, cx| {
                let id = format!("copia-codigo-{ix}-{}", bloque.span.map_or(0, |s| s.start));
                let boton = de_aqui.read_with(cx, |este, _| este.marcado.boton(id, t!("chat.copy.selection"), bloque.code()));
                div().children(boton.ok())
            })
            .on_link_click(move |enlace, _, _, cx| match abre_enlace(enlace, &proyecto) {
                _ if este.read_with(cx, |este, _| este.marcado.ha_arrastrado()).unwrap_or(true) => {}
                Some((ruta, punto)) => {
                    este.update(cx, |_, cx| cx.emit(AvisoHilo::Archivo(ruta, punto))).ok();
                }
                // Solo páginas: una respuesta no puede lanzar otros programas con un enlace.
                None if enlace.starts_with("https://") || enlace.starts_with("http://") => cx.open_url(enlace),
                None => {}
            });
        self.marcado.con_formato(&estado, &texto, vista, cx)
    }

    fn respuesta(&mut self, ix: usize, texto: String, acabada: bool, cx: &mut Context<Self>) -> AnyElement {
        let cierra_el_turno = acabada
            && self.la_charla().piezas.get(ix + 1).is_none_or(|next| {
                matches!(next, Pieza::Persona { .. }) || next.es_raya() || next.is_new_session()
            })
            && !(self.sigue_lo_que_se_ve() && ix + 1 == self.la_charla().piezas.len());
        div()
            .v_flex()
            .gap_1()
            .line_height(relative(1.6))
            .child(self.texto_con_formato(ix, &texto, acabada, cx))
            .children(acabada.then(|| self.named_frames(ix, &texto, cx)).flatten())
            .when(cierra_el_turno, |caja| {
                caja.child(
                    div()
                        .h_flex()
                        .items_center()
                        .gap_3()
                        .ml(px(-6.))
                        .child(
                            self.marcado
                                .boton(format!("copia-{ix}"), t!("chat.copy.answer"), texto)
                                .xsmall()
                                .text_color(cx.t().ink_muted()),
                        )
                        .children(self.turn_metrics_footer(ix, cx)),
                )
            })
            .into_any_element()
    }

    /// Una línea que se abre: icono, qué hace, con qué y cómo ha ido.
    pub(super) fn renglon(&self, ix: usize, dibujo: AnyElement, se_abre: bool, cx: &mut Context<Self>) -> Stateful<Div> {
        let t = cx.t();
        let abierto = self.las_abiertas().contains(&ix);
        div()
            .id(("renglon", ix))
            .h_flex()
            .gap_2()
            .h(px(28.))
            .mx(px(-8.))
            .px_2()
            .rounded(px(7.))
            .text_sm()
            .child(dibujo)
            .when(se_abre, |fila| {
                fila.cursor_pointer()
                    .hover(|s| s.bg(t.raised()))
                    .aria_expanded(abierto)
                    .on_click(cx.listener(move |este, _, _, cx| {
                        if este.marcado.ha_arrastrado() {
                            return;
                        }
                        let paso = match este.la_charla().piezas.get(ix) {
                            Some(Pieza::Paso(paso)) if este.lleva_a(&paso.id) => Some(paso.id.clone()),
                            _ => None,
                        };
                        match paso {
                            Some(id) => este.mira_a(&id, cx),
                            None => este.cambia_abierta(ix, cx),
                        }
                    }))
            })
    }

    fn pensado(&mut self, ix: usize, texto: String, acabado: bool, cx: &mut Context<Self>) -> AnyElement {
        let t = cx.t();
        let hay = !texto.trim().is_empty();
        let abierto = hay && self.las_abiertas().contains(&ix);
        let dicho = if acabado { t!("chat.thought") } else { t!("chat.thinking") };
        // En su sitio, como el dibujo de los demás pasos.
        let icono = div().h_flex().justify_center().w(px(22.)).flex_none().child(Icon::new(IconName::Brain).small());
        let renglon = self
            .renglon(ix, icono.into_any_element(), hay, cx)
            .text_color(t.ink_muted())
            .child(self.marcado.llano(dicho, cx).con_mano(hay));
        div()
            .v_flex()
            .child(renglon)
            .when(abierto, |caja| {
                caja.child(
                    div()
                        .ml_6()
                        .py_1()
                        .text_sm()
                        .text_color(t.ink_soft())
                        .child(self.marcado.llano(texto.trim().to_string(), cx)),
                )
            })
            .into_any_element()
    }

    fn lista_de_cosas(&self, cosas: &[(String, Hecho)], cx: &App) -> AnyElement {
        let t = cx.t();
        div()
            .v_flex()
            .gap_1p5()
            .px_4()
            .py_3()
            .rounded(px(11.))
            .border_1()
            .border_color(t.line())
            .text_sm()
            .children(cosas.iter().map(|(cosa, hecho)| {
                let (icono, color, letra) = match hecho {
                    Hecho::Hecho => (IconName::Check, t.ink_muted(), t.ink_muted()),
                    Hecho::EnMarcha => (IconName::ArrowRight, t.ink(), t.ink()),
                    Hecho::Pendiente => (IconName::Circle, t.ink_muted(), t.ink_soft()),
                };
                div()
                    .flex()
                    .items_start()
                    .gap_2()
                    .child(div().pt(px(3.)).child(Icon::new(icono).xsmall().text_color(color)))
                    .child(div().min_w_0().text_color(letra).child(self.marcado.llano(cosa.clone(), cx)))
            }))
            .into_any_element()
    }

    fn aviso(&self, aviso: String, cx: &App) -> AnyElement {
        let t = cx.t();
        div()
            .flex()
            .gap_2()
            .text_sm()
            .text_color(t.ink_muted())
            .child(div().pt(px(3.)).child(Icon::new(IconName::Info).small()))
            .child(div().min_w_0().child(self.marcado.llano(aviso, cx)))
            .into_any_element()
    }

    fn error(&self, ix: usize, error: String, es_ultimo: bool, cx: &mut Context<Self>) -> AnyElement {
        if es_ultimo && let Some(tarjeta) = self.para_conectar(ix, &error, cx) {
            return tarjeta;
        }
        let t = cx.t();
        let que = self.dicho_ya(error);
        let arregla = (es_ultimo && self.puede_ser_vieja()).then_some(self.hilo.ia);
        let se_repite = es_ultimo && !self.enviado.vacio();
        div()
            .v_flex()
            .gap_3()
            .px_4()
            .py_3()
            .rounded(px(11.))
            .border_1()
            .border_color(t.error().opacity(0.45))
            .child(
                div()
                    .flex()
                    .gap_2()
                    .child(div().pt(px(3.)).child(Icon::new(IconName::CircleAlert).small().text_color(t.error())))
                    .child(div().min_w_0().child(self.marcado.llano(que, cx))),
            )
            .when(arregla.is_some() || se_repite, |caja| {
                caja.child(
                    div()
                        .h_flex()
                        .gap_2()
                        .children(arregla.map(|ia| {
                            Button::new(("al-dia", ix)).primary().small().label(t!("chat.update_it")).on_click(
                                cx.listener(move |este, _, _, cx| este.pide_y_manda(ia, Gestion::PonAlDia, cx)),
                            )
                        }))
                        .when(se_repite, |fila| {
                            fila.child(
                                Button::new(("repite", ix))
                                    .small()
                                    .outline()
                                    .label(t!("chat.send_again"))
                                    .on_click(cx.listener(|este, _, _, cx| este.repite(cx))),
                            )
                        }),
                )
            })
            .into_any_element()
    }
}

/// What is written in an AI's answer is never fetched: not one image of it, whatever its address says.
pub(super) fn no_image(_: &SharedUri) -> ImageSource {
    ImageSource::from(|_: &mut Window, _: &mut App| None)
}

/// Texto de máquina: órdenes y lo que contestan.
pub(super) fn fijo(texto: Texto, color: Hsla) -> Div {
    div()
        .px_3()
        .py_2()
        .font_family(FIJA)
        .text_size(rems(0.8))
        .line_height(rems(1.25))
        .text_color(color)
        .child(texto)
}
