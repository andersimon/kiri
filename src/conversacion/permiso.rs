//! Cuando la IA para y te toca a ti: un permiso, unas preguntas o su plan.

use std::collections::BTreeSet;
use std::time::{Duration, Instant};

use gpui_kit::assets::IconName;
use gpui_kit::component::button::{Button, ButtonVariants as _};
use gpui_kit::component::scroll::{Scrollbar, ScrollbarMode};
use gpui_kit::component::text::{TextView, TextViewState};
use gpui_kit::component::{Disableable as _, Icon, Sizable as _, StyledExt as _};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;
use rust_i18n::t;

use super::copiar::TARJETA;
use super::{Conversacion, SIN_PREGUNTAR};
use super::piezas::{ANCHO, fijo};
use super::twice::Target;
use super::vista::{Archivo, Cuerpo, Fila, Lineas, Vista};
use crate::hilo::Estado;
use crate::ias::Ia;
use crate::marcar::{Texto, Trozo, Zona};
use crate::motion::{self, Hold};
use crate::motor::herramienta::{self, Clase, a_la_vista, recorta};
use crate::motor::{ClaseOpcion, ClasePermiso, OpcionPermiso, Orden, Permiso, Pregunta, Respuesta};
use crate::piezas::{Pulsable as _, cuantas, de_azul, linea_de_cambio};
use crate::tema::{ConTintes as _, FIJA};

actions!(conversacion, [Permitir, Dejar]);

/// Un clic o una tecla que llegan antes de esto iban para la tarjeta de antes.
const RECIEN: Duration = Duration::from_millis(400);

/// Una tecla que se queda apretada la repite Windows: eso no es volver a contestar.
#[derive(Default)]
pub struct Tecla(Option<Instant>);

impl Tecla {
    /// Entre una repetición y la siguiente nunca pasa tanto. Por si no llega el aviso de que se ha soltado.
    const DESCANSO: Duration = Duration::from_millis(1_200);

    pub fn nueva(&mut self, ahora: Instant) -> bool {
        let repite = self.0.is_some_and(|antes| ahora.duration_since(antes) < Self::DESCANSO);
        self.0 = Some(ahora);
        !repite
    }

    pub fn suelta(&mut self) {
        self.0 = None;
    }
}

/// Lo que se lleva hecho con la tarjeta que se está viendo.
#[derive(Default)]
pub struct Borrador {
    /// De qué permiso es.
    id: String,
    desde: Option<Instant>,
    /// Since when the card has been seen: its edge fades in when it is really in front of you.
    seen: Option<Instant>,
    /// Lo que pide, preparado. Falta mientras se compara con lo que hay en el disco.
    pub(super) vista: Option<Vista>,
    elegidas: Vec<BTreeSet<usize>>,
    /// What was already written when the questions came out.
    before: String,
    plan: Option<Entity<TextViewState>>,
    rueda: ScrollHandle,
    rueda_avisos: ScrollHandle,
    rueda_lineas: UniformListScrollHandle,
}

impl Borrador {
    fn para(permiso: &Permiso) -> Self {
        let cuantas = match &permiso.clase {
            ClasePermiso::Preguntas(preguntas) => preguntas.len(),
            _ => 0,
        };
        Self {
            id: permiso.id.clone(),
            desde: Some(Instant::now()),
            elegidas: vec![BTreeSet::new(); cuantas],
            ..Self::default()
        }
    }

    /// Si ya ha dado tiempo a verla.
    pub(super) fn se_ha_visto(&self) -> bool {
        self.desde.is_some_and(|desde| desde.elapsed() >= RECIEN)
    }

    /// Whether Enter would answer with words written before the questions came: they were not written for them.
    fn answers_with_old_words(&self, written: &str) -> bool {
        let used = self.elegidas.iter().any(BTreeSet::is_empty);
        used && !self.before.is_empty() && written.contains(&self.before)
    }

    fn elige(&mut self, pregunta: usize, opcion: usize, varias: bool) {
        let Some(elegidas) = self.elegidas.get_mut(pregunta) else { return };
        let estaba = elegidas.remove(&opcion);
        if !varias {
            elegidas.clear();
        }
        if !estaba {
            elegidas.insert(opcion);
        }
    }

    /// Las respuestas en palabras. Lo escrito a mano vale para la primera que se deje sin elegir.
    fn respuestas(&self, preguntas: &[Pregunta], a_mano: &str) -> Option<Vec<String>> {
        let mut a_mano = Some(a_mano.trim()).filter(|t| !t.is_empty());
        preguntas
            .iter()
            .zip(&self.elegidas)
            .map(|(pregunta, elegidas)| {
                if elegidas.is_empty() {
                    return a_mano.take().map(String::from);
                }
                let nombres = elegidas.iter().filter_map(|ix| pregunta.opciones.get(*ix));
                Some(nombres.map(|o| o.valor.as_str()).collect::<Vec<_>>().join(", "))
            })
            .collect()
    }
}

/// Routes shell-command permission requests from every AI engine (Claude, Codex, ACP/OpenCode, Kiri Agent)
/// through the shared `asks_first::evaluate_command` evaluator (`deny > ask > allow` + `guard::is_risky_command`).
pub fn check_shell_permission(
    permiso: &Permiso,
    deny: &[&str],
    ask: &[&str],
    allow: &[&str],
) -> Option<crate::motor::asks_first::Decision> {
    if !matches!(permiso.herramienta.as_str(), "Bash" | "PowerShell" | "Monitor") {
        return None;
    }
    let command = permiso.entrada["command"]
        .as_str()
        .or_else(|| permiso.entrada["cmd"].as_str())
        .map(str::trim)
        .filter(|s| !s.is_empty())?;
    Some(crate::motor::asks_first::evaluate_command(command, deny, ask, allow))
}

/// Lo que se contesta sin molestar a la persona, si ha dicho que no se le pregunte nada. Claude Code sigue pidiendo
/// permiso para algunas cosas aunque se le diga que no, y las que hablan el protocolo común, para todas.
fn sin_molestar(modo: &str, permiso: &Permiso) -> Option<Respuesta> {
    let elige_la_persona = matches!(permiso.clase, ClasePermiso::Preguntas(_));
    // Las que ni así da por buenas: borrar el disco, o la carpeta de la persona entera.
    let orden_delicada = permiso.delicado && matches!(permiso.herramienta.as_str(), "Bash" | "PowerShell");
    if modo == crate::motor::ONLY_IF_RISKY {
        if let Some(decision) = check_shell_permission(permiso, &[], &crate::motor::asks_first::ASKS_FIRST, &[]) {
            if decision != crate::motor::asks_first::Decision::Allow {
                return None;
            }
        }
    }
    if modo != SIN_PREGUNTAR || elige_la_persona || orden_delicada || permiso.held {
        return None;
    }
    let si = permiso.opciones.iter().find(|opcion| opcion.clase == ClaseOpcion::Permitir)?;
    Some(Respuesta::Opcion(si.id.clone()))
}

impl Conversacion {
    pub(super) fn pide_permiso(&mut self, mut permiso: Permiso, cx: &mut Context<Self>) {
        if let Some(de) = &permiso.de {
            permiso.avisos.insert(0, self.agentes.quien_lo_pide(de));
        }
        let Some(permiso) = self.crew_guards(permiso, cx) else { return };
        let by_itself = sin_molestar(&self.hilo.modo, &permiso).filter(|_| self.motor.is_some() && !self.crew_reads_only());
        match by_itself {
            Some(respuesta) => self.responde(permiso, respuesta, cx),
            None => {
                self.permisos.push_back(permiso);
                self.prepara(cx);
                self.pasa_a(Estado::Espera, cx);
            }
        }
    }

    /// Le contesta. Antes se mira cómo están los archivos que quiere tocar: en cuanto le llegue el sí, los cambia.
    pub(super) fn responde(&mut self, permiso: Permiso, respuesta: Respuesta, cx: &App) {
        self.apunta_lo_que_se_le_deja(&permiso, &respuesta, cx);
        self.notes_what_is_allowed(&permiso, &respuesta);
        self.clock.answered(&permiso.id, Instant::now());
        if let Some(motor) = &self.motor {
            motor.dice(Orden::Responder { permiso, respuesta });
        }
    }

    /// Al decir que no pregunte más, lo que ya estaba preguntando también se contesta.
    pub(super) fn contesta_lo_pendiente(&mut self, cx: &mut Context<Self>) {
        for permiso in std::mem::take(&mut self.permisos) {
            match sin_molestar(&self.hilo.modo, &permiso).filter(|_| self.motor.is_some() && !self.crew_reads_only()) {
                Some(respuesta) => self.responde(permiso, respuesta, cx),
                None => self.permisos.push_back(permiso),
            }
        }
        self.siguiente_permiso(cx);
    }

    /// Deja lista la tarjeta del primer permiso. Si es la que ya se está viendo no la toca, para no
    /// perder lo que se lleve elegido.
    pub(super) fn prepara(&mut self, cx: &mut Context<Self>) {
        let Some(permiso) = self.permisos.front() else {
            self.borrador = Borrador::default();
            return;
        };
        if self.borrador.desde.is_some() && self.borrador.id == permiso.id {
            return;
        }
        self.borrador = Borrador::para(permiso);
        if matches!(permiso.clase, ClasePermiso::Preguntas(_)) {
            self.borrador.before = self.entrada.read(cx).value().trim().to_string();
        }
        if permiso.clase != ClasePermiso::Accion {
            return;
        }
        let (ia, permiso, proyecto) = (self.hilo.ia.nombre(), permiso.clone(), self.hilo.proyecto.clone());
        if herramienta::describe(&permiso.herramienta, &permiso.entrada).clase != Clase::Edicion {
            self.borrador.vista = Some(Vista::de(ia, &permiso, &[], &proyecto));
            return;
        }
        // Para saber qué se perdería hay que leer el archivo, y eso no puede parar la ventana.
        let id = permiso.id.clone();
        let mira = cx.background_spawn(async move {
            let cambios = herramienta::cambios_de_verdad(&permiso.herramienta, &permiso.entrada, &proyecto);
            Vista::de(ia, &permiso, &cambios, &proyecto)
        });
        cx.spawn(async move |este, cx| {
            let vista = mira.await;
            este.update(cx, |este, cx| {
                if este.borrador.id == id {
                    este.borrador.vista = Some(vista);
                    este.borrador.desde = Some(Instant::now());
                    cx.notify();
                }
            })
            .ok();
        })
        .detach();
    }

    /// Contesta a la tarjeta que se estaba viendo. Si entretanto ha cambiado, o acaba de salir, no
    /// hace nada: la respuesta iba para otra.
    fn contesta(&mut self, id: &str, respuesta: Respuesta, window: &mut Window, cx: &mut Context<Self>) -> bool {
        if self.permisos.front().is_none_or(|permiso| permiso.id != id) || !self.borrador.se_ha_visto() {
            return false;
        }
        if let Some(permiso) = self.permisos.pop_front() {
            self.responde(permiso, respuesta, cx);
        }
        self.siguiente_permiso(cx);
        // El botón se va con su tarjeta. Si el teclado estaba en él, vuelve al cuadro para poder seguir escribiendo.
        if !self.marcado.tiene_el_foco(window) {
            self.entrada.update(cx, |entrada, cx| entrada.focus(window, cx));
        }
        true
    }

    pub(super) fn siguiente_permiso(&mut self, cx: &mut Context<Self>) {
        self.prepara(cx);
        let estado = match (self.permisos.is_empty(), self.trabaja()) {
            (false, _) => Estado::Espera,
            (true, true) => Estado::Trabaja,
            (true, false) => Estado::Quieta,
        };
        self.pasa_a(estado, cx);
        cx.notify();
    }

    /// Ctrl+Intro. Lo que es delicado no se concede con un atajo.
    pub(super) fn permitir(&mut self, _: &Permitir, window: &mut Window, cx: &mut Context<Self>) {
        if !self.tecla.nueva(Instant::now()) {
            return;
        }
        if self.permisos.is_empty() { self.hurry_by_key(cx) } else { self.da_permiso(window, cx) }
    }

    pub(super) fn da_permiso(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(permiso) = self.permisos.front() else { return };
        if let ClasePermiso::Preguntas(_) = permiso.clase {
            if !self.asks_to_press_again(cx) {
                self.contesta_preguntas(window, cx);
            }
            return;
        }
        let sin_mirar = permiso.clase == ClasePermiso::Accion && self.borrador.vista.is_none();
        if sin_mirar || permiso.delicado {
            return;
        }
        let si = permiso.opciones.iter().find(|o| o.clase == ClaseOpcion::Permitir).map(|o| o.id.clone());
        if let Some(opcion) = si {
            let id = permiso.id.clone();
            self.contesta(&id, Respuesta::Opcion(opcion), window, cx);
        }
    }

    pub(super) fn niega(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(id) = self.permisos.front().map(|permiso| permiso.id.clone()) else { return };
        // Lo que haya escrito es el porqué: Claude lo lee y cambia de camino. Las demás no lo recogen,
        // así que con ellas se queda en el cuadro para mandarlo después.
        let escucha = self.hilo.ia == Ia::Claude;
        let porque = if escucha { self.entrada.read(cx).value().trim().to_string() } else { String::new() };
        if self.contesta(&id, Respuesta::No(porque.clone()), window, cx) && !porque.is_empty() {
            self.vacia_el_cuadro(window, cx);
        }
    }

    /// Enter on the questions with words that were there before them: the first press only says to press again.
    fn asks_to_press_again(&mut self, cx: &mut Context<Self>) -> bool {
        let Some(permiso) = self.permisos.front() else { return false };
        let ClasePermiso::Preguntas(preguntas) = &permiso.clase else { return false };
        let written = self.entrada.read(cx).value();
        let answers = self.borrador.respuestas(preguntas, &written).is_some();
        // One that has only just come out is not answered nor armed.
        if !answers || !self.borrador.se_ha_visto() || !self.borrador.answers_with_old_words(&written) {
            return false;
        }
        let target = Target::Answer(permiso.id.clone());
        if self.armed.press(target, Instant::now()) {
            return false;
        }
        self.hint_goes_by_itself(cx);
        true
    }

    /// Whether what waits for the person is a permission, and not a question or a plan.
    pub fn waits_for_permission(&self) -> bool {
        self.permisos.front().is_some_and(|permiso| permiso.clase == ClasePermiso::Accion)
    }

    fn contesta_preguntas(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(permiso) = self.permisos.front() else { return };
        let ClasePermiso::Preguntas(preguntas) = &permiso.clase else { return };
        let (id, escrito) = (permiso.id.clone(), self.entrada.read(cx).value());
        // Con todo elegido, lo que haya escrito no es para esto: se queda donde está.
        let hace_falta = self.borrador.elegidas.iter().any(BTreeSet::is_empty);
        let Some(respuestas) = self.borrador.respuestas(preguntas, &escrito) else { return };
        if self.contesta(&id, Respuesta::Respuestas(respuestas), window, cx) && hace_falta {
            self.vacia_el_cuadro(window, cx);
        }
    }

    pub(super) fn tarjeta(&mut self, window: &mut Window, cx: &mut Context<Self>) -> Option<AnyElement> {
        let permiso = self.permisos.front()?.clone();
        let quedan = self.permisos.len() - 1;
        let t = cx.t();
        let nombre = self.hilo.ia.nombre();
        self.marcado.pieza(TARJETA);
        let (titulo, cuerpo) = match &permiso.clase {
            ClasePermiso::Accion => match &self.borrador.vista {
                Some(vista) => (self.marcado.llano(vista.titulo.clone(), cx), self.accion(vista, cx)),
                None => (
                    self.marcado.llano(t!("card.wants_change_one", ai = nombre).into_owned(), cx),
                    div().px_4().text_sm().text_color(t.ink_muted()).child(t!("card.looking")).into_any_element(),
                ),
            },
            ClasePermiso::Preguntas(preguntas) => {
                let titulo = if preguntas.len() == 1 { t!("card.one_question") } else { t!("card.questions") };
                (self.marcado.llano(titulo, cx), self.preguntas(preguntas, cx))
            }
            ClasePermiso::Plan(plan) => (self.marcado.llano(t!("card.plan", ai = nombre).into_owned(), cx), self.plan(plan, cx)),
        };
        // En las pruebas la ventana está fuera de la pantalla y nunca es la activa.
        if window.is_window_active() || cfg!(feature = "manejo") {
            self.borrador.seen.get_or_insert_with(Instant::now);
        }
        // To be copied it is drawn all at once.
        let shown = if self.marcado.leyendo() { 1. } else { motion::fade_in(self.borrador.seen, window, cx) };
        let tarjeta = div()
            .v_flex()
            .w_full()
            .rounded(px(11.))
            .border_1()
            .border_color(t.line_strong().blend(t.waits().opacity(shown)))
            .bg(t.card())
            .overflow_hidden()
            .child(
                div()
                    .h_flex()
                    .gap_2()
                    .px_4()
                    .pt_3()
                    .child(div().min_w_0().font_weight(FontWeight::SEMIBOLD).child(titulo))
                    .when(quedan > 0, |fila| {
                        fila.child(
                            div()
                                .flex_none()
                                .text_sm()
                                .text_color(t.ink_muted())
                                .child(t!("card.more", count = quedan)),
                        )
                    }),
            )
            .child(cuerpo)
            .child(self.botones(&permiso, cx));
        let zona = self.marcado.zona(Zona::Fija).w_full().max_w(ANCHO).mx_auto().mb_2().child(tarjeta);
        Some(self.se_copia(zona, cx).into_any_element())
    }

    fn accion(&self, vista: &Vista, cx: &App) -> AnyElement {
        let t = cx.t();
        let texto = |dicho: &str| self.marcado.llano(dicho.to_string(), cx);
        // Por orden, de arriba abajo: así se marcan y se copian.
        let explica: Vec<Div> = vista.explica.iter().map(|dicho| div().child(texto(dicho))).collect();
        let avisos = div().v_flex().gap_1().children(vista.avisos.iter().map(|aviso| {
            div()
                .flex()
                .items_start()
                .gap_2()
                .text_sm()
                .child(div().pt(px(3.)).child(Icon::new(IconName::TriangleAlert).xsmall().text_color(t.ink())))
                .child(div().min_w_0().child(texto(aviso)))
        }));
        let archivo = vista.archivo.as_ref().map(|archivo| cabecera(archivo, texto(&archivo.ruta), cx));
        let cuerpo = match &vista.cuerpo {
            Cuerpo::Nada => None,
            Cuerpo::Texto(dicho) => Some(con_barras(
                div()
                    .id("detalle-permiso")
                    .max_h(px(300.))
                    .overflow_y_scroll()
                    .track_scroll(&self.borrador.rueda)
                    .child(fijo(texto(dicho), t.ink()).px_4()),
                Scrollbar::vertical(&self.borrador.rueda).id("barra-detalle"),
            )),
            Cuerpo::Lineas(lineas) => Some(con_barras(
                lista_de_lineas(lineas, self.marcado.trozo(lineas.texto.clone()), &self.borrador.rueda_lineas),
                Scrollbar::new(&self.borrador.rueda_lineas).id("barra-lineas"),
            )),
        };
        div()
            .v_flex()
            .children(explica.into_iter().map(|dicho| dicho.px_4().text_sm().text_color(t.ink_soft())))
            .when(!vista.avisos.is_empty(), |caja| {
                caja.child(con_barras(
                    div()
                        .id("avisos-permiso")
                        .max_h(px(140.))
                        .overflow_y_scroll()
                        .track_scroll(&self.borrador.rueda_avisos)
                        .px_4()
                        .pt_1p5()
                        .child(avisos),
                    Scrollbar::vertical(&self.borrador.rueda_avisos).id("barra-avisos"),
                ))
            })
            .children(archivo.map(|archivo| archivo.px_4().pt_1p5()))
            .children(cuerpo.map(|cuerpo| cuerpo.mt_2().bg(t.well())))
            .into_any_element()
    }

    fn preguntas(&self, preguntas: &[Pregunta], cx: &mut Context<Self>) -> AnyElement {
        let t = cx.t();
        let lista = div().v_flex().gap_4().children(preguntas.iter().enumerate().map(|(p, pregunta)| {
            let varias = pregunta.varias;
            div()
                .v_flex()
                .gap_2()
                .child(div().text_color(t.ink_soft()).child(self.marcado.llano(pregunta.texto.clone(), cx)))
                .children(pregunta.opciones.iter().enumerate().map(|(o, opcion)| {
                    let elegida = self.borrador.elegidas.get(p).is_some_and(|e| e.contains(&o));
                    let texto = |dicho: &str| self.marcado.llano(dicho.to_string(), cx).con_mano(true);
                    let (nombre, detalle) = (texto(&opcion.nombre), texto(&opcion.detalle));
                    let icono = match (varias, elegida) {
                        (true, true) => IconName::SquareCheck,
                        (true, false) => IconName::Square,
                        (false, true) => IconName::CircleDot,
                        (false, false) => IconName::Circle,
                    };
                    div()
                        .id(("opcion", p * 100 + o))
                        .pulsable(if elegida { t!("card.chosen", option = opcion.nombre).into_owned() } else { opcion.nombre.clone() })
                        .flex()
                        .items_start()
                        .gap_2p5()
                        .px_3()
                        .py_2()
                        .rounded(px(7.))
                        .border_1()
                        .border_color(if elegida { t.ink_muted() } else { t.line() })
                        .bg(if elegida { t.selected() } else { t.base() })
                        .cursor_pointer()
                        .hover(|s| s.border_color(t.line_strong()))
                        .child(div().pt(px(2.)).child(Icon::new(icono).small().text_color(t.ink_soft())))
                        .child(
                            div()
                                .v_flex()
                                .min_w_0()
                                .child(div().font_weight(FontWeight::MEDIUM).child(nombre))
                                .when(!opcion.detalle.is_empty(), |caja| {
                                    caja.child(div().text_sm().text_color(t.ink_soft()).child(detalle))
                                }),
                        )
                        .on_click(cx.listener(move |este, _, _, cx| {
                            if !este.marcado.ha_arrastrado() {
                                este.borrador.elige(p, o, varias);
                                cx.notify();
                            }
                        }))
                }))
        }));
        con_barras(
            div()
                .id("preguntas")
                .max_h(px(420.))
                .overflow_y_scroll()
                .track_scroll(&self.borrador.rueda)
                .px_4()
                .pt_1()
                .child(lista),
            Scrollbar::vertical(&self.borrador.rueda).id("barra-preguntas"),
        )
        .into_any_element()
    }

    fn plan(&mut self, plan: &str, cx: &mut Context<Self>) -> AnyElement {
        let estado =
            self.borrador.plan.get_or_insert_with(|| cx.new(|cx| TextViewState::markdown(plan, cx))).clone();
        let vista = self.marcado.con_formato(&estado, plan, TextView::new(&estado).image_source(super::piezas::no_image), cx);
        con_barras(
            div()
                .id("plan")
                .max_h(px(420.))
                .overflow_y_scroll()
                .track_scroll(&self.borrador.rueda)
                .px_4()
                .pt_1()
                .line_height(relative(1.55))
                .child(vista),
            Scrollbar::vertical(&self.borrador.rueda).id("barra-plan"),
        )
        .into_any_element()
    }

    fn waits_to_answer(&self, permiso: &Permiso) -> bool {
        self.armed.waits_for(&Target::Answer(permiso.id.clone()), Instant::now())
    }

    fn botones(&self, permiso: &Permiso, cx: &mut Context<Self>) -> AnyElement {
        let t = cx.t();
        let fila = div().h_flex().flex_wrap().gap_2().px_4().pt_3().pb_3();
        // Where the keys are told, the hint to press Esc or Enter again.
        let again = match self.waiting_for_esc() {
            Some(Target::Deny(_)) => Some(t!("card.esc_again")),
            _ if self.waits_to_answer(permiso) => Some(t!("card.enter_again")),
            _ => None,
        };
        let pista = |texto: std::borrow::Cow<'static, str>| {
            let (texto, color) = again.clone().map_or((texto, t.ink_muted()), |again| (again, t.ink()));
            div().ml_auto().text_xs().text_color(color).child(texto)
        };
        if let ClasePermiso::Preguntas(preguntas) = &permiso.clase {
            let escrito = self.entrada.read(cx).value();
            let listas = self.borrador.respuestas(preguntas, &escrito).is_some();
            return fila
                .child(de_azul(Button::new("contesta")).small().label(t!("card.answer")).disabled(!listas).on_click(
                    cx.listener(|este, clic: &ClickEvent, window, cx| {
                        if clic.click_count() < 2 {
                            este.contesta_preguntas(window, cx);
                        }
                    }),
                ))
                .child(Button::new("no-contesta").ghost().small().label(t!("card.not_now")).on_click(cx.listener(
                    |este, clic: &ClickEvent, window, cx| {
                        if clic.click_count() < 2 {
                            este.niega(window, cx);
                        }
                    },
                )))
                .child(pista(t!("card.own_words")))
                .into_any_element();
        }
        let es_plan = matches!(permiso.clase, ClasePermiso::Plan(_));
        let mirando = permiso.clase == ClasePermiso::Accion && self.borrador.vista.is_none();
        fila.children(permiso.opciones.iter().enumerate().map(|(ix, opcion)| {
            let (id, elegida) = (permiso.id.clone(), opcion.id.clone());
            // Cada tarjeta tiene los suyos: apretar en una y soltar en la siguiente no es un clic.
            let suyo = (SharedString::from(format!("permiso-{id}")), ix);
            if permiso.delicado && opcion.clase == ClaseOpcion::Permitir && !mirando {
                let este = cx.entity().downgrade();
                return Hold::new(suyo, t!("card.hold"), move |window, cx| {
                    let si = Respuesta::Opcion(elegida.clone());
                    este.update(cx, |este, cx| este.contesta(&id, si, window, cx)).ok();
                })
                .into_any_element();
            }
            let (nombre, detalle) = en_el_boton(opcion, es_plan, self.hilo.ia.nombre());
            let boton = Button::new(suyo).small().h_auto().min_h_6().max_w_full().accessibility_label(nombre.clone());
            // Lo que concede tiene que leerse entero, aunque la columna sea estrecha.
            let boton = boton.child(div().min_w_0().py_0p5().whitespace_normal().child(nombre));
            let boton = if detalle.is_empty() { boton } else { boton.tooltip(detalle) };
            let boton = match opcion.clase {
                ClaseOpcion::Permitir => de_azul(boton).disabled(mirando),
                ClaseOpcion::PermitirSiempre => boton.outline().disabled(mirando),
                ClaseOpcion::Negar | ClaseOpcion::NegarSiempre => boton.ghost(),
            };
            let clase = opcion.clase;
            boton
                .on_click(cx.listener(move |este, clic: &ClickEvent, window, cx| {
                    // El segundo toque de un doble clic no contesta a lo que venga después.
                    if clic.click_count() > 1 {
                        return;
                    }
                    if clase == ClaseOpcion::Negar && este.permisos.front().is_some_and(|p| p.id == id) {
                        este.niega(window, cx);
                    } else {
                        este.contesta(&id, Respuesta::Opcion(elegida.clone()), window, cx);
                    }
                }))
                .into_any_element()
        }))
        .child(pista(if permiso.delicado { t!("card.esc") } else { t!("card.keys") }))
        .into_any_element()
    }
}

/// Lo que se mueve dentro de la tarjeta, con su barra siempre a la vista: que se note si hay más.
fn con_barras(dentro: impl IntoElement, barra: Scrollbar) -> Div {
    div()
        .relative()
        .child(dentro)
        .child(div().absolute().inset_0().child(barra.mode(ScrollbarMode::Always).viewport_from_layout()))
}

fn cabecera(archivo: &Archivo, ruta: Texto, cx: &App) -> Div {
    let t = cx.t();
    div()
        .flex()
        .items_center()
        .gap_2()
        .text_sm()
        .text_color(t.ink_soft())
        .child(div().min_w_0().text_color(t.ink()).child(ruta))
        .children(archivo.dicho.clone().map(|dicho| div().flex_none().child(dicho)))
        .child(cuantas(archivo.cuenta, cx))
}

fn lista_de_lineas(
    lineas: &std::sync::Arc<Lineas>,
    entero: Trozo,
    rueda: &UniformListScrollHandle,
) -> impl IntoElement + use<> {
    let lineas = lineas.clone();
    let (cuantas, mas_larga) = (lineas.filas.len(), lineas.mas_larga);
    uniform_list("lineas-permiso", cuantas, move |cuales, _, cx| {
        let t = cx.t();
        cuales
            .map(|ix| match &lineas.filas[ix] {
                Fila::Linea(signo, linea) => {
                    linea_de_cambio(*signo, entero.pinta(lineas.desde[ix], linea.clone(), cx), &t).px_4()
                }
                Fila::Archivo(archivo) => {
                    let ruta = entero.pinta(lineas.desde[ix], archivo.ruta.clone(), cx);
                    cabecera(archivo, ruta, cx)
                        .h(rems(1.25))
                        .px_4()
                        .font_family(crate::tema::LETRA)
                        .whitespace_nowrap()
                        .bg(t.selected())
                }
            })
            .collect()
    })
    .with_width_from_item(Some(mas_larga))
    .with_sizing_behavior(ListSizingBehavior::Infer)
    .with_horizontal_sizing_behavior(ListHorizontalSizingBehavior::Unconstrained)
    .track_scroll(rueda)
    .max_h(px(300.))
    // Abajo va la barra de lado: sin este aire, tapa la última línea.
    .py(px(8.))
    .font_family(FIJA)
    .text_size(rems(0.8))
    .line_height(rems(1.25))
}

/// Lo que pone en el botón y lo que explica al pasar por encima.
pub(super) fn en_el_boton(opcion: &OpcionPermiso, es_plan: bool, ia: &str) -> (String, String) {
    match (opcion.clase, es_plan) {
        (ClaseOpcion::Permitir, true) => return (t!("card.go_ahead").into_owned(), String::new()),
        (ClaseOpcion::Negar, true) => return (t!("card.keep_thinking").into_owned(), String::new()),
        _ => {}
    }
    let de_siempre = en_castellano(&opcion.nombre);
    // It says "always" and nothing about how far that goes.
    let sin_fin = matches!(de_siempre, Some((_, true)));
    let nombre = de_siempre.map_or_else(|| a_la_vista(&opcion.nombre), |(dicho, _)| dicho.into_owned());
    let corto = recorta(&nombre, 160);
    let detalle = if !opcion.detalle.is_empty() {
        opcion.detalle.clone()
    } else if corto != nombre {
        nombre
    } else if sin_fin {
        t!("card.always_unknown", ai = ia).into_owned()
    } else {
        String::new()
    };
    (corto, detalle)
}

/// Lo que mandan otras marcas en inglés, si es de lo de siempre, dicho en el idioma de la persona. Lo que diga algo más
/// concreto se queda como viene: traducirlo a medias sería callarse lo que concede. The flag is whether it grants
/// "always" without saying how far.
fn en_castellano(nombre: &str) -> Option<(std::borrow::Cow<'static, str>, bool)> {
    Some(match nombre.trim().trim_end_matches(['.', '!']).to_lowercase().as_str() {
        "allow" | "allow once" | "yes" | "yes, allow once" | "accept" | "accept once" | "approve" | "approve once"
        | "proceed" | "proceed once" | "run" | "run once" => (t!("permission.allow"), false),
        "always allow" | "allow always" | "yes, always" | "yes, allow always" | "yes, always allow" | "always approve"
        | "approve always" | "always" | "proceed always" => (t!("permission.always"), true),
        "allow for session" | "allow for this session" | "allow this session" | "yes, allow for this session"
        | "approve for session" | "approve for this session" => (t!("permission.this_thread"), false),
        "no" | "reject" | "reject once" | "deny" | "deny once" | "decline" | "cancel" | "no, reject" | "no, thanks" => {
            (t!("permission.deny"), false)
        }
        "never" | "never allow" | "always reject" | "reject always" | "always deny" | "deny always" => {
            (t!("permission.never"), false)
        }
        _ => return None,
    })
}

#[cfg(test)]
mod pruebas {
    use std::collections::BTreeSet;
    use std::time::{Duration, Instant};

    use serde_json::{Value, json};

    use super::{Borrador, RECIEN, Tecla, en_castellano, en_el_boton, sin_molestar};
    use crate::motor::{ClaseOpcion, ClasePermiso, Opcion, OpcionPermiso, Permiso, Pregunta, Respuesta};

    fn permiso(herramienta: &str, clase: ClasePermiso, delicado: bool) -> Permiso {
        let opciones = vec![
            OpcionPermiso::nueva("todo", "Permitir siempre", ClaseOpcion::PermitirSiempre),
            OpcionPermiso::nueva("si", "Permitir", ClaseOpcion::Permitir),
            OpcionPermiso::nueva("no", "No", ClaseOpcion::Negar),
        ];
        Permiso {
            paso: None,
            id: "p1".into(),
            herramienta: herramienta.into(),
            entrada: json!({}),
            opciones,
            clase,
            de: None,
            avisos: vec![],
            delicado,
            held: false,
            para_contestar: Value::Null,
        }
    }

    /// Con qué se contesta sola. Vacío si hay que preguntar.
    fn sola(modo: &str, permiso: &Permiso) -> Option<String> {
        sin_molestar(modo, permiso).map(|respuesta| match respuesta {
            Respuesta::Opcion(cual) => cual,
            otra => panic!("{otra:?}"),
        })
    }

    #[test]
    fn con_no_pregunta_nada_se_dice_que_si_solo_a_eso_y_una_vez() {
        const NADA: &str = "bypassPermissions";
        let accion = |herramienta, delicado| permiso(herramienta, ClasePermiso::Accion, delicado);
        for (herramienta, delicado) in [("Bash", false), ("Write", false), ("Write", true), ("Edit", true)] {
            assert_eq!(sola(NADA, &accion(herramienta, delicado)).as_deref(), Some("si"), "{herramienta}");
        }
        assert_eq!(sola(NADA, &permiso("ExitPlanMode", ClasePermiso::Plan("1. Pan".into()), false)).as_deref(), Some("si"));
        for modo in ["default", "acceptEdits", "auto", "plan", ""] {
            assert_eq!(sola(modo, &accion("Bash", false)), None, "{modo}");
        }
    }

    #[test]
    fn what_a_folder_lock_asks_reaches_the_person_also_in_never_ask() {
        for herramienta in ["Bash", "PowerShell", "Monitor"] {
            let mut asked = permiso(herramienta, ClasePermiso::Accion, false);
            asked.held = true;
            assert_eq!(sola("bypassPermissions", &asked), None, "{herramienta}");
        }
    }

    #[test]
    fn hay_dos_cosas_que_se_preguntan_siempre() {
        // Que la persona elija no es pedirle permiso.
        let elige = permiso("AskUserQuestion", ClasePermiso::Preguntas(vec![pregunta(false)]), false);
        assert_eq!(sola("bypassPermissions", &elige), None);
        // Una orden de la que avisa hasta con todo permitido es de las que borran un disco o la carpeta de la persona.
        for herramienta in ["Bash", "PowerShell"] {
            assert_eq!(sola("bypassPermissions", &permiso(herramienta, ClasePermiso::Accion, true)), None);
        }
        // Y si no hay un «sí» para esta vez, no se da uno para siempre.
        let mut sin_una_vez = permiso("Bash", ClasePermiso::Accion, false);
        sin_una_vez.opciones.retain(|opcion| opcion.clase != ClaseOpcion::Permitir);
        assert_eq!(sola("bypassPermissions", &sin_una_vez), None);
    }

    fn pregunta(varias: bool) -> Pregunta {
        let opcion = |n: &str| Opcion { valor: n.into(), nombre: n.into(), detalle: String::new() };
        Pregunta { texto: "¿?".into(), opciones: vec![opcion("Rojo"), opcion("Azul")], varias }
    }

    fn vacio(cuantas: usize) -> Borrador {
        Borrador { elegidas: vec![BTreeSet::new(); cuantas], ..Borrador::default() }
    }

    #[test]
    fn de_una_sola_respuesta_se_queda_la_ultima() {
        let mut b = vacio(1);
        b.elige(0, 0, false);
        b.elige(0, 1, false);
        assert_eq!(b.respuestas(&[pregunta(false)], ""), Some(vec!["Azul".into()]));
        b.elige(0, 1, false);
        assert_eq!(b.respuestas(&[pregunta(false)], ""), None);
    }

    #[test]
    fn words_written_before_the_questions_do_not_answer_them_at_once() {
        let mut draft = Borrador { elegidas: vec![Default::default(), Default::default()], ..Borrador::default() };
        // Nothing was written: whatever is there now was written for them.
        assert!(!draft.answers_with_old_words("at two"));
        draft.before = "fix the menu".into();
        assert!(draft.answers_with_old_words("fix the menu") && draft.answers_with_old_words("fix the menu at two"));
        // Written afresh, it answers at once.
        assert!(!draft.answers_with_old_words("at two"));
        // With everything chosen, what is written is not used.
        draft.elige(0, 0, false);
        assert!(draft.answers_with_old_words("fix the menu"));
        draft.elige(1, 1, false);
        assert!(!draft.answers_with_old_words("fix the menu"));
    }

    #[test]
    fn se_puede_contestar_con_palabras_propias() {
        let mut b = vacio(2);
        b.elige(1, 0, true);
        b.elige(1, 1, true);
        let preguntas = [pregunta(false), pregunta(true)];
        assert_eq!(b.respuestas(&preguntas, " Verde "), Some(vec!["Verde".into(), "Rojo, Azul".into()]));
        assert_eq!(b.respuestas(&preguntas, ""), None);
    }

    #[test]
    fn solo_se_traduce_lo_que_no_dice_nada_mas() {
        let dice = |nombre| en_castellano(nombre).map(|(dicho, _)| dicho.into_owned());
        assert_eq!(dice("Allow once").as_deref(), Some("Allow"));
        assert_eq!(dice("No, thanks").as_deref(), Some("No"));
        assert_eq!(dice("Reject always").as_deref(), Some("No, never"));
        for concreto in ["Allow all edits", "Always allow npm in all projects", "Yes, and switch to auto mode"] {
            assert_eq!(en_castellano(concreto), None);
        }
        let opcion = |nombre: &str| OpcionPermiso::nueva("x", nombre, ClaseOpcion::PermitirSiempre);
        assert_eq!(en_el_boton(&opcion("Allow all edits"), false, "Gemini").0, "Allow all edits");
        let (nombre, detalle) = en_el_boton(&opcion("Always allow"), false, "Gemini");
        assert_eq!((nombre.as_str(), detalle.as_str()), ("Always allow", "Gemini doesn't say how far that \"always\" goes."));
    }

    #[test]
    fn una_tecla_que_se_queda_apretada_cuenta_una_vez() {
        let ahora = Instant::now();
        let a_los = |ms| ahora + Duration::from_millis(ms);
        let mut tecla = Tecla::default();
        assert!(tecla.nueva(ahora));
        // Windows tarda hasta un segundo en empezar a repetir, y luego va muy seguido.
        assert!(!tecla.nueva(a_los(1_000)));
        assert!(!tecla.nueva(a_los(1_033)));
        tecla.suelta();
        assert!(tecla.nueva(a_los(1_066)));
        // Si no llega el aviso de que se ha soltado, al rato vuelve a valer.
        assert!(tecla.nueva(a_los(2_300)));
    }

    #[test]
    fn lo_que_acaba_de_salir_no_se_contesta() {
        let mut b = vacio(0);
        assert!(!b.se_ha_visto());
        b.desde = Some(Instant::now());
        assert!(!b.se_ha_visto());
        b.desde = Instant::now().checked_sub(RECIEN);
        assert!(b.se_ha_visto());
    }

    #[test]
    fn unified_shell_permission_enforces_same_rules_across_engines() {
        use crate::motor::asks_first::Decision;
        for tool in ["Bash", "PowerShell", "Monitor"] {
            let mut p = permiso(tool, ClasePermiso::Accion, false);
            p.entrada = json!({"command": "git -C repo push"});
            assert_eq!(super::check_shell_permission(&p, &[], &[], &["*"]), Some(Decision::Ask), "{tool}");
            p.entrada = json!({"command": "git status"});
            assert_eq!(super::check_shell_permission(&p, &["git status"], &["git *"], &["git status"]), Some(Decision::Deny), "{tool}");
            assert_eq!(super::check_shell_permission(&p, &[], &["git status"], &["git status"]), Some(Decision::Ask), "{tool}");
            assert_eq!(super::check_shell_permission(&p, &[], &[], &["git status"]), Some(Decision::Allow), "{tool}");
        }
        let non_shell = permiso("Read", ClasePermiso::Accion, false);
        assert_eq!(super::check_shell_permission(&non_shell, &[], &[], &[]), None);
    }
}
