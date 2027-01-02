//! Mandar los comentarios: a qué chat van y qué se le dice, que se ve y se puede cambiar antes.

use gpui_kit::component::button::{Button, ButtonVariants as _};
use gpui_kit::component::input::{InputEvent, Textarea, TextareaState};
use gpui_kit::component::{Disableable as _, Selectable as _, Sizable as _, StyledExt as _};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;
use rust_i18n::t;

use super::comentarios::{Comentario, Revision, para_la_ia};
use super::tocar::Dicho;
use super::{AvisoCambios, Cambios, Hoja, Mira, Turnos};
use crate::piezas::nota;
use crate::tema::ConTintes as _;

/// Lo que se va a mandar.
pub struct Manda {
    numeros: Vec<u64>,
    /// `None`: a un chat nuevo.
    hilo: Option<u64>,
    /// La persona ya ha dicho a cuál.
    elegido: bool,
    cuadro: Entity<TextareaState>,
    /// The message as it was written from the comments, before the person touched it.
    written: String,
    /// Cuántos ya no están sobre las mismas líneas.
    cambiados: usize,
    /// Para no mandarlo dos veces con dos clics seguidos.
    ya: bool,
    _oye: Subscription,
}

impl Manda {
    pub(super) fn foco(&self, cx: &App) -> FocusHandle {
        self.cuadro.focus_handle(cx)
    }
}

/// Lleno, si es el elegido.
fn redondel(elegido: bool, cx: &App) -> Div {
    let t = cx.t();
    let borde = if elegido { t.ink() } else { t.line_strong() };
    let redondel = div().flex_none().size(px(14.)).rounded_full().border_1().border_color(borde);
    let punto = div().size(px(6.)).rounded_full().bg(t.ink());
    redondel.flex().items_center().justify_center().when(elegido, |redondel| redondel.child(punto))
}

impl Cambios {
    pub(super) fn sin_mandar(&self) -> Vec<&Comentario> {
        self.comentarios.iter().filter(|uno| uno.mandado.is_none()).collect()
    }

    /// Opens the send sheet. With `with_checks`, the failed CI checks of the branch come in the same message.
    pub(super) fn prepara_el_envio_con(&mut self, with_checks: bool, window: &mut Window, cx: &mut Context<Self>) {
        self.deja_de_escribir(cx);
        // Los números de las líneas, como están ahora en el disco: es lo que va a abrir la IA.
        let al_dia: Vec<(Comentario, bool)> = self
            .sin_mandar()
            .into_iter()
            .map(|uno| uno.al_dia(&std::fs::read_to_string(uno.raiz.join(&uno.ruta)).unwrap_or_default()))
            .collect();
        let cambiadas: Vec<u64> = al_dia.iter().filter(|(_, igual)| !igual).map(|(uno, _)| uno.numero).collect();
        let comentarios: Vec<Comentario> = al_dia.into_iter().map(|(uno, _)| uno).collect();
        let checks = match with_checks {
            true => self.subida.comprobaciones.clone().unwrap_or_default(),
            false => Vec::new(),
        };
        let failed = checks.iter().any(|check| check.como == super::comprobaciones::Como::Falla);
        if comentarios.is_empty() && !failed {
            return;
        }
        let recado = bundle_checks_and_comments(&checks, &comentarios, &self.proyecto, &cambiadas);
        let dentro = as_it_was_left(&recado, self.left.as_ref());
        let cuadro = cx.new(|cx| TextareaState::new(window, cx).auto_grow(4, 14).default_value(dentro));
        let _oye = cx.subscribe_in(&cuadro, window, |este, _, suceso: &InputEvent, window, cx| match suceso {
            InputEvent::PressEnter { secondary: true, .. } => este.manda(window, cx),
            _ => cx.notify(),
        });
        let numeros = comentarios.iter().map(|uno| uno.numero).collect();
        let cambiados = cambiadas.len();
        let manda = Manda { numeros, hilo: None, elegido: false, cuadro, written: recado, cambiados, ya: false, _oye };
        self.abre_la_hoja(Hoja::Manda(manda), window, cx);
        self.elige_a_quien(cx);
    }

    /// Si no lo ha dicho la persona, va al chat que hizo los cambios: el que se mira o el último que trabajó aquí.
    pub(super) fn elige_a_quien(&mut self, cx: &App) {
        let mirado = match self.mira {
            Mira::LoUltimo(hilo) => hilo,
            Mira::Todo => None,
        };
        let con_turno = Turnos::de(&self.foto.raiz, cx).into_iter().map(|turno| turno.hilo);
        let candidatos: Vec<u64> = mirado.into_iter().chain(con_turno).chain(self.chats.iter().map(|chat| chat.hilo)).collect();
        let suyo = candidatos.into_iter().find(|hilo| self.chat(*hilo).is_some());
        let esta = |hilo: u64| self.chats.iter().any(|chat| chat.hilo == hilo);
        if let Some(Hoja::Manda(manda)) = &mut self.hoja
            && (!manda.elegido || manda.hilo.is_some_and(|hilo| !esta(hilo)))
        {
            manda.hilo = suyo;
        }
    }

    fn manda(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(Hoja::Manda(manda)) = &mut self.hoja else { return };
        let recado = manda.cuadro.read(cx).value().trim().to_string();
        if recado.is_empty() || std::mem::replace(&mut manda.ya, true) {
            return;
        }
        cx.emit(AvisoCambios::Manda { hilo: manda.hilo, recado, numeros: manda.numeros.clone() });
        self.cierra_la_hoja(window, cx);
    }

    /// Esc or a click outside closes the sheet: what the person has changed in the message is there the next time.
    pub(super) fn keep_the_message(&mut self, sheet: &Manda, cx: &App) {
        let now = sheet.cuadro.read(cx).value().to_string();
        self.left = (!sheet.ya && now != sheet.written).then(|| (sheet.written.clone(), now));
    }

    /// Ya le han llegado a la IA. Se quedan aquí, apuntados como mandados.
    pub fn se_han_mandado(&mut self, numeros: &[u64], cx: &mut Context<Self>) {
        self.dicho = Some(match Revision::se_han_mandado(numeros, cx) {
            Ok(()) => Dicho::bien(match numeros.len() {
                1 => t!("comments.sent_one").into_owned(),
                varios => t!("comments.sent_many", count = varios).into_owned(),
            }),
            Err(error) => Dicho::mal(error),
        });
        self.rehaz(cx);
    }

    /// Guardado un archivo en git, los comentarios que ya se mandaron sobre él no pintan nada en los próximos cambios.
    pub(super) fn ya_han_servido(&mut self, rutas: &[String], cx: &mut Context<Self>) {
        let suyos = self.comentarios.iter().filter(|uno| uno.mandado.is_some() && rutas.contains(&uno.ruta));
        let suyos: Vec<u64> = suyos.map(|uno| uno.numero).collect();
        if !suyos.is_empty()
            && let Err(error) = Revision::quita(&suyos, cx)
        {
            self.dicho = Some(Dicho::mal(error));
        }
    }

    /// No han salido, y siguen aquí sin mandar.
    pub fn no_se_han_mandado(&mut self, porque: &str, cx: &mut Context<Self>) {
        self.dicho = Some(Dicho::mal(porque));
        cx.notify();
    }

    pub(super) fn la_hoja_de_mandar(
        &self,
        manda: &Manda,
        _: &mut Window,
        cx: &mut Context<Self>,
    ) -> (String, AnyElement, Option<AnyElement>) {
        let t = cx.t();
        let titulo = match manda.numeros.len() {
            1 => t!("comments.send_one"),
            varios => t!("comments.send_many", count = varios),
        }
        .into_owned();
        let uno = |id: usize, hilo: Option<u64>, nombre: String, detalle: String| {
            let aqui = manda.hilo == hilo;
            Button::new(("a-quien", id))
                .ghost()
                .small()
                .w_full()
                .selected(aqui)
                .accessibility_label(t!("comments.send_to", name = nombre, detail = detalle))
                .child(
                    div()
                        .h_flex()
                        .w_full()
                        .gap_2()
                        .child(redondel(aqui, cx))
                        .child(div().min_w_0().truncate().child(nombre))
                        .child(div().flex_none().text_xs().text_color(t.ink_muted()).child(detalle)),
                )
                .on_click(cx.listener(move |este, _, _, cx| {
                    if let Some(Hoja::Manda(manda)) = &mut este.hoja {
                        (manda.hilo, manda.elegido) = (hilo, true);
                        cx.notify();
                    }
                }))
        };
        let chats = self.chats.iter().enumerate().map(|(ix, chat)| {
            let detalle = match chat.trabaja {
                true => t!("comments.working", ai = chat.ia.nombre()).into_owned(),
                false => chat.ia.nombre().to_string(),
            };
            uno(ix + 1, Some(chat.hilo), chat.titulo.clone(), detalle)
        });
        let chats: Vec<_> = chats.collect();
        let cambiados = match manda.cambiados {
            0 => None,
            1 => Some(t!("comments.one_moved")),
            _ => Some(t!("comments.many_moved")),
        };
        let dentro = div()
            .v_flex()
            .gap_3()
            .child(
                div()
                    .id("los-chats")
                    .v_flex()
                    .gap_0p5()
                    .max_h(px(190.))
                    .overflow_y_scroll()
                    .children(chats)
                    .child(uno(0, None, t!("comments.new_chat").into_owned(), self.nuevo_dicho.clone())),
            )
            .child(
                div()
                    .v_flex()
                    .gap_1()
                    .child(nota(t!("comments.will_read"), cx))
                    .child(
                        div()
                            .rounded(px(9.))
                            .border_1()
                            .border_color(t.line())
                            .bg(t.well())
                            .px_1()
                            .py_1()
                            .child(Textarea::new(&manda.cuadro).appearance(false)),
                    ),
            )
            .children(cambiados.map(|dicho| div().text_color(t.ink_soft()).child(dicho)));
        let vacio = manda.cuadro.read(cx).value().trim().is_empty();
        let botones = div()
            .h_flex()
            .justify_end()
            .gap_2()
            .child(
                Button::new("no-los-mandes")
                    .ghost()
                    .small()
                    .label(t!("comments.keep_commenting"))
                    .on_click(cx.listener(|este, _, window, cx| este.cierra_la_hoja(window, cx))),
            )
            .child(
                Button::new("mandalos")
                    .primary()
                    .small()
                    .label(t!("comments.send"))
                    .tooltip(t!("comments.send_key"))
                    .disabled(vacio || manda.ya)
                    .on_click(cx.listener(|este, _, window, cx| este.manda(window, cx))),
            );
        (titulo, dentro.into_any_element(), Some(botones.into_any_element()))
    }
}

/// The message for the box: what the person left there, if the comments still say the same.
fn as_it_was_left(written: &str, left: Option<&(String, String)>) -> String {
    match left {
        Some((before, now)) if before == written && !now.trim().is_empty() => now.clone(),
        _ => written.to_string(),
    }
}

/// Bundles all failed CI checks and selected review comments into ONE message for the active chat.
pub fn bundle_checks_and_comments(
    checks: &[super::comprobaciones::Una],
    comments: &[Comentario],
    carpeta: &std::path::Path,
    cambiadas: &[u64],
) -> String {
    let failed: Vec<&super::comprobaciones::Una> =
        checks.iter().filter(|check| check.como == super::comprobaciones::Como::Falla).collect();
    let mut parts = Vec::new();
    if !failed.is_empty() {
        let mut block = String::from("Failed CI checks:\n");
        for check in failed {
            if check.pagina.is_empty() {
                block.push_str(&format!("- {}\n", check.nombre));
            } else {
                block.push_str(&format!("- {} ({})\n", check.nombre, check.pagina));
            }
        }
        parts.push(block.trim_end().to_string());
    }
    if !comments.is_empty() {
        parts.push(para_la_ia(comments, carpeta, cambiadas).trim_end().to_string());
    }
    parts.join("\n\n")
}

#[cfg(test)]
mod tests {
    use super::{as_it_was_left, bundle_checks_and_comments};
    use crate::cambios::comentarios::Comentario;
    use crate::cambios::comprobaciones::{Como, Una};
    use std::path::Path;

    #[test]
    fn what_was_changed_in_the_message_comes_back_while_the_comments_are_the_same() {
        let left = ("one".to_string(), "one, and careful".to_string());
        assert_eq!(as_it_was_left("one", Some(&left)), "one, and careful");
        assert_eq!(as_it_was_left("two", Some(&left)), "two");
        assert_eq!(as_it_was_left("one", Some(&("one".into(), " ".into()))), "one");
        assert_eq!(as_it_was_left("one", None), "one");
    }

    #[test]
    fn bundles_failed_checks_and_review_comments_into_one_message() {
        let checks = vec![
            Una { nombre: "tests".into(), como: Como::Falla, pagina: "https://github.com/a/b/1".into() },
            Una { nombre: "lint".into(), como: Como::Bien, pagina: String::new() },
        ];
        let comment = Comentario {
            numero: 1,
            raiz: Path::new(r"C:\pan").into(),
            ruta: "src/main.rs".into(),
            desde: 12,
            hasta: 12,
            quitadas: false,
            trozo: vec!["+let x = 1;".into()],
            texto: "Rename x".into(),
            mandado: None,
        };
        let bundled = bundle_checks_and_comments(&checks, &[comment], Path::new(r"C:\pan"), &[]);
        assert!(bundled.contains("Failed CI checks:\n- tests (https://github.com/a/b/1)"));
        assert!(!bundled.contains("lint"));
        assert!(bundled.contains("src/main.rs, line 12:") && bundled.contains("Rename x"));
    }

    #[test]
    fn header_button_bundle_keeps_only_failed_checks_without_comments() {
        let checks = vec![
            Una { nombre: "tests".into(), como: Como::Falla, pagina: String::new() },
            Una { nombre: "docs".into(), como: Como::EnMarcha, pagina: String::new() },
        ];
        let bundled = bundle_checks_and_comments(&checks, &[], Path::new(r"C:\pan"), &[]);
        assert_eq!(bundled, "Failed CI checks:\n- tests");
        let empty = bundle_checks_and_comments(&[Una { nombre: "docs".into(), como: Como::Bien, pagina: String::new() }], &[], Path::new(r"C:\pan"), &[]);
        assert!(empty.is_empty());
    }
}
