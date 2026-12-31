//! Cuánto lleva lleno el chat: el arco que hay al lado del modelo, y empezar de nuevo o resumir cuando se llena.

use std::time::Instant;

use gpui_kit::component::Sizable as _;
use gpui_kit::component::button::{Button, ButtonVariants as _};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;
use rust_i18n::t;

use super::globo::{AvisoGlobo, Datos, Globo, Momento};
use super::{AvisoHilo, Conversacion, Recado};
use crate::charla::Pieza;
use crate::claves::CAP;
use crate::efectos::arco;
use crate::handoff::when::{Mode, Setting};
use crate::hilo::Estado;
use crate::ias::{Ia, Instaladas};
use crate::lleno::{Enterada, Lleno, Nivel, Tope};
use crate::motor::{Orden, Suceso};
use crate::selector::colgador;
use crate::tema::ConTintes as _;

/// Lo que se recuerda del medidor mientras el chat está abierto. Lo que mide va con el hilo.
pub(super) struct Medidor {
    enterada: Enterada,
    /// Si en este turno ya ha dicho cuánto lleva. Hasta entonces se enseña lo de antes.
    al_dia: bool,
    globo: Option<(Entity<Globo>, Subscription)>,
}

impl Medidor {
    /// Al volver a abrir un chat que ya iba lleno no se dice otra vez: queda en azul.
    pub fn de(lleno: Option<Lleno>, cx: &App) -> Self {
        let mut enterada = Enterada::default();
        enterada.de(nivel(lleno, cx));
        Self { enterada, al_dia: true, globo: None }
    }

    pub fn abierto(&self) -> bool {
        self.globo.is_some()
    }
}

impl Conversacion {
    /// Whether what the meter shows is what the AI carries now.
    pub(super) fn medidor_al_dia(&mut self, al_dia: bool) {
        self.medidor.al_dia = al_dia;
    }
}

fn nivel(lleno: Option<Lleno>, cx: &App) -> Nivel {
    lleno.map_or(Nivel::Bien, |lleno| level(lleno, Setting::get(cx), Tope::puesto(cx)))
}

/// While the refresh is on, it is not said that it is time to start over below the point where that is done.
pub(super) fn level(lleno: Lleno, setting: Setting, tope: Tope) -> Nivel {
    let nivel = lleno.nivel(tope);
    let refreshed = setting.mode != Mode::Never && lleno.tanto() < setting.limit;
    if nivel == Nivel::Toca && refreshed { Nivel::Bien } else { nivel }
}

/// El arco siempre; detrás, el tanto por ciento y el aviso si caben: lo que no, salta al renglón de abajo, que no
/// se ve.
fn lo_que_quepa(arco: impl IntoElement, dicho: impl IntoIterator<Item = SharedString>) -> Div {
    const RENGLON: Rems = rems(0.875 * 1.25);
    div()
        .flex()
        .flex_wrap()
        .content_start()
        .gap_x(px(6.))
        .min_w_0()
        .h(RENGLON)
        .overflow_hidden()
        .child(div().flex().flex_none().items_center().h(RENGLON).child(arco))
        .children(dicho.into_iter().map(|dicho| div().flex_none().whitespace_nowrap().child(dicho)))
}

impl Conversacion {
    pub(super) fn se_llena(&mut self, lleno: Lleno, cx: &mut Context<Self>) {
        self.medidor.al_dia = true;
        self.medidor.enterada.ha_cambiado(nivel(Some(lleno), cx));
        self.pon_lleno(Some(lleno), cx);
        self.first_reading(lleno.tanto(), cx);
        // Some only say how full they are once the turn is over.
        if !self.trabaja() {
            self.maybe_refresh(cx);
        }
    }

    /// Ha acabado sin decir cuánto lleva ahora: lo de antes ya no vale. A Claude se le pregunta justo después.
    pub(super) fn si_no_lo_ha_dicho(&mut self, cx: &mut Context<Self>) {
        if !self.medidor.al_dia && self.hilo.ia != Ia::Claude {
            self.pon_lleno(None, cx);
        }
    }

    fn pon_lleno(&mut self, lleno: Option<Lleno>, cx: &mut Context<Self>) {
        if self.hilo.lleno == lleno {
            return;
        }
        self.hilo.lleno = lleno;
        // A medio turno cambia a cada paso: se apunta cuando acaba.
        if !self.trabaja() {
            cx.emit(AvisoHilo::Cambia);
        }
        cx.notify();
    }

    /// Lo que llevaba según su propio archivo: puede haber seguido en otro programa.
    pub(super) fn llevaba(&mut self, lleva: Option<u64>, cx: &mut Context<Self>) {
        // Si ya está abierta, sabe más ella.
        if let (Some(lleno), Some(lleva), None) = (self.hilo.lleno, lleva, &self.motor) {
            self.se_llena(lleno.con(lleva), cx);
            self.se_ha_enterado(cx);
        }
    }

    /// Va a empezar de nuevo. Al volver a abrir el chat, lo de antes se lee de su archivo; lo de las demás IA lo guarda
    /// Lup entero.
    pub(super) fn apunta_de_donde_viene(&mut self) {
        if self.hilo.ia == Ia::Claude && self.charla.se_ha_hablado() {
            self.hilo.empieza_otra();
        }
    }

    pub(super) fn se_ha_vaciado(&mut self, cx: &mut Context<Self>) {
        if let Some(lleno) = self.hilo.lleno {
            self.se_llena(lleno.con(0), cx);
        }
    }

    /// Sigue hablando o abre el globo: las palabras ya no hacen falta.
    pub(super) fn se_ha_enterado(&mut self, cx: &App) {
        self.medidor.enterada.de(nivel(self.hilo.lleno, cx));
    }

    /// «38 %», con su arco. Nada, si la IA no dice cuánto lleva.
    pub(super) fn cuanto_lleva(&self, cx: &mut Context<Self>) -> Option<impl IntoElement + use<>> {
        let (lleno, t) = (self.hilo.lleno?, cx.t());
        let nivel = nivel(Some(lleno), cx);
        let word = self.refresh_word(cx);
        // With the word there, "time to start fresh" is already said.
        let aviso = lleno.aviso(nivel).filter(|_| word.is_none() || nivel != Nivel::Toca);
        let (luz, letra) =
            if nivel == Nivel::Bien { (t.lana_tenue(), t.lana_tenue()) } else { (t.azul(), t.azul_letra()) };
        let tanto = t!("usage.percent", value = lleno.tanto()).into_owned();
        let explica: Vec<String> = aviso.as_ref().map(|aviso| aviso.to_string()).into_iter().chain([lleno.en_fichas()]).collect();
        let explica = explica.join(". ");
        let a_la_vista = aviso.filter(|_| self.medidor.enterada.falta_decirle(nivel));
        let percha = self.medidor.globo.as_ref().map(|(globo, _)| globo.read(cx).percha());
        let boton = Button::new("medidor")
            .ghost()
            .small()
            .flex_initial()
            .min_w_0()
            .accessibility_label(t!("meter.chat_at", percent = tanto, why = explica))
            .child(
                lo_que_quepa(
                    arco(lleno.parte(), luz, t.hebra_fuerte()),
                    [tanto.into()].into_iter().chain(a_la_vista.map(SharedString::from)),
                )
                .text_color(letra),
            )
            .aria_expanded(percha.is_some())
            .when(percha.is_none(), |boton| boton.tooltip(explica))
            .on_click(cx.listener(|este, _, window, cx| este.abre_o_cierra_el_globo(window, cx)));
        // Es lo primero que cede: antes se queda en el arco que se recorta el nombre del modelo.
        const ARCO: Pixels = px(32.);
        let mut hueco = colgador(percha, boton).flex().min_w(ARCO);
        hueco.style().flex_shrink = Some(1000.);
        let Some(word) = word else { return Some(hueco.into_any_element()) };
        Some(div().flex().items_center().min_w_0().child(hueco).child(word).into_any_element())
    }

    /// Está en algo, espera un permiso o se están llevando sus cambios a otra carpeta.
    pub(super) fn no_se_toca(&self, cx: &App) -> bool {
        self.trabaja() || !self.permisos.is_empty() || self.de_mudanza || self.waits_for_files(cx)
    }

    fn para_el_globo(&self, cx: &App) -> Option<Datos> {
        let momento = if self.no_se_toca(cx) || self.refresh.works_by_itself() {
            Momento::Ocupada
        } else if self.charla.se_ha_hablado() {
            Momento::Quieta
        } else {
            Momento::SinHablar
        };
        let ordenes = &self.sabe(cx).ordenes;
        let resume = self.hilo.ia == Ia::Codex || ordenes.iter().any(|orden| orden.nombre == "compact");
        let (lleno, de_fondo) = (self.hilo.lleno?, self.has_behind());
        // One that has less room than that is not cut, and one that has more is because it was asked for.
        let claude = self.hilo.modelo.as_deref().is_some_and(|model| model.contains("claude"));
        let cut = self.hilo.ia == Ia::OpenCode && claude && lleno.room() >= CAP;
        Some(Datos { lleno, momento, resume, de_fondo, refreshes: self.refreshes(), cut })
    }

    fn abre_o_cierra_el_globo(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.medidor.abierto() {
            return self.cierra_el_globo(window, cx);
        }
        let Some(datos) = self.para_el_globo(cx) else { return };
        self.se_ha_enterado(cx);
        let globo = cx.new(|cx| Globo::nuevo(datos, window, cx));
        let oye = cx.subscribe_in(&globo, window, |este, _, aviso, window, cx| {
            este.cierra_el_globo(window, cx);
            match aviso {
                AvisoGlobo::Refresh => este.refresh_by_hand(cx),
                AvisoGlobo::DeNuevo => {
                    este.away_stopped_by_person(cx);
                    este.empieza_de_nuevo(cx);
                }
                AvisoGlobo::Resume => este.resume(cx),
                AvisoGlobo::Cierra => {}
            }
        });
        self.medidor.globo = Some((globo, oye));
        self.sugerencias.update(cx, |lista, cx| lista.cierra(cx));
        cx.notify();
    }

    fn cierra_el_globo(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some((globo, _)) = self.medidor.globo.take() else { return };
        // Puede haber subido, o haber cambiado desde cuándo avisa, con él delante.
        self.se_ha_enterado(cx);
        // Si el teclado ya se ha ido a otra parte, allí se queda.
        if globo.focus_handle(cx).is_focused(window) {
            self.entrada.update(cx, |entrada, cx| entrada.focus(window, cx));
        }
        cx.notify();
    }

    /// El globo abierto, por encima de su arco.
    pub(super) fn globo_abierto(&self, cx: &mut Context<Self>) -> Option<impl IntoElement + use<>> {
        let (globo, _) = self.medidor.globo.as_ref()?;
        Globo::flota(globo, self.para_el_globo(cx)?, cx)
    }

    /// Otra conversación en el mismo chat. La de antes no se borra: Claude la tiene en su lista, como todas.
    pub(super) fn empieza_de_nuevo(&mut self, cx: &mut Context<Self>) {
        if self.no_se_toca(cx) {
            return;
        }
        self.suelta_el_motor();
        self.de_fondo.clear();
        self.a_lo_hablado(cx);
        self.ya_no_se_deshace(cx);
        // There is nothing left of what was cut off to carry on with.
        self.puts_the_offer_away(cx);
        self.agentes.de_nuevo();
        self.enviado = Recado::default();
        self.pasa(Suceso::DeNuevo, cx);
        (self.hilo.sesion, self.hilo.corte) = (None, None);
        // With nothing said since a refresh, this is where the chat starts from nothing.
        if !self.charla.se_ha_hablado()
            && let Some(last) = self.hilo.antes.last_mut()
        {
            last.refreshed = None;
        }
        self.hilo.handoff = Default::default();
        (self.desde, self.tardo) = (None, None);
        self.guarda(cx);
        self.pasa_a(Estado::Quieta, cx);
        self.lista.update(cx, |lista, cx| lista.scroll_to_end(cx));
        cx.emit(AvisoHilo::Cambia);
        // Se queda lista para lo siguiente, y dice lo que ocupan sus instrucciones.
        if Instaladas::de(self.hilo.ia, cx).is_some() {
            self.arranca(cx);
        }
    }

    fn resume(&mut self, cx: &mut Context<Self>) {
        self.the_person_is_here(cx);
        // While `/away` keeps the files nothing goes to the AI, and this would at once.
        if self.away.is_taking() {
            return;
        }
        self.limit.person_writes();
        self.away_hears("", false);
        if self.no_se_toca(cx) || self.la_tiene_otro(cx) {
            return;
        }
        // Si falla no hay mensaje que volver a mandar.
        self.enviado = Recado::default();
        self.nueva_pieza(Pieza::Aviso(t!("meter.asked_summary").into_owned()), cx);
        self.lista.update(cx, |lista, cx| lista.scroll_to_end(cx));
        self.le_manda(Orden::Resume, cx);
    }

    /// Le manda algo que tiene que hacer: hasta que diga que ha acabado, está en ello.
    pub(super) fn le_manda(&mut self, orden: Orden, cx: &mut Context<Self>) -> bool {
        if self.waits_for_files(cx) || !self.arranca(cx) {
            self.pasa_a(self.como_se_queda(), cx);
            return false;
        }
        self.refresh.begins();
        self.rest.stirs();
        self.ya_no_se_deshace(cx);
        self.notes_a_turn(cx);
        if let Some(motor) = &self.motor {
            motor.dice(orden);
        }
        self.hebra.update(cx, |hebra, cx| hebra.manda(cx));
        self.medidor.al_dia = false;
        (self.desde, self.tardo) = (Some(Instant::now()), None);
        self.pasa_a(self.en_marcha(), cx);
        true
    }
}
