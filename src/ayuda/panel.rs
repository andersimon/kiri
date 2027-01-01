//! «kiri te ayuda»: qué puede hacer solo, con qué modelo, lo que gasta y lo que se le dice. Todo viene apagado,
//! menos el siguiente mensaje sugerido, que va con el plan de la persona.

use std::borrow::Cow;
use std::sync::Arc;

use gpui_kit::assets::IconName;
use gpui_kit::component::button::{Button, ButtonVariants as _};
use gpui_kit::component::input::{Enter, Escape, InputEvent, MoveDown, MoveUp, Textarea, TextareaState};
use gpui_kit::component::switch::Switch;
use gpui_kit::component::{Icon, Sizable as _, StyledExt as _};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;
use rust_i18n::t;

use super::elige::Eligiendo;
use super::quien::dinero;
use super::{Ayuda, Cosa, Titulos};
use crate::claves::{Claves, shown_name};
use crate::cuentas::{Cuentas, Situacion};
use crate::ias::Ia;
use crate::brand;
use crate::motor::Capacidades;
use crate::piezas::{Pulsable as _, boton, con_puntos};
use crate::tema::ConTintes as _;

/// Lo que suele gastar cada cosa, para decirlo antes de encenderla.
const DE_UNO: u64 = 2_000;
const DE_AL_DIA: u64 = 3_000;
const DE_UNA_PETICION: u64 = 2_500;

/// "2,000 tokens" and, if it is pay per use and known, what that is in money.
fn lo_que_gasta(ayuda: &Ayuda, fichas: u64) -> String {
    let en_dinero = ayuda.costaria(fichas).map(|dinero| format!(" ({dinero})")).unwrap_or_default();
    format!("{}{en_dinero}", t!("writing_help.tokens", count = con_puntos(fichas)))
}

pub enum AvisoAyuda {
    /// Ponérselo también a los chats que ya hay.
    PonATodos,
    Para,
    ConectaClaude,
    /// Abrir «Claves y proveedores».
    Claves,
    Cierra,
}

pub struct PanelAyuda {
    pub(super) foco: FocusHandle,
    /// Los modelos de Claude que tiene la persona.
    pub(super) sabe: Arc<Capacidades>,
    /// La lista de modelos, si está abierta.
    pub(super) eligiendo: Option<Eligiendo>,
    /// De qué IA es cada chat que sigue sin título.
    sin_titulo: Vec<Ia>,
    /// Lo que se le dice al modelo, mientras se cambia.
    encargo: Option<(Cosa, Entity<TextareaState>, Subscription)>,
    _miran: [Subscription; 3],
}

impl EventEmitter<AvisoAyuda> for PanelAyuda {}

impl Focusable for PanelAyuda {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.foco.clone()
    }
}

impl PanelAyuda {
    pub fn nuevo(sabe: Arc<Capacidades>, sin_titulo: Vec<Ia>, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let foco = cx.focus_handle();
        foco.focus(window, cx);
        Cuentas::pregunta_quien_esta(cx);
        let _miran = [
            cx.observe_global::<Ayuda>(|_, cx| cx.notify()),
            cx.observe_global::<Cuentas>(|_, cx| cx.notify()),
            cx.observe_global::<Claves>(|_, cx| cx.notify()),
        ];
        Self { foco, sabe, eligiendo: None, sin_titulo, encargo: None, _miran }
    }

    pub fn quedan(&mut self, sin_titulo: Vec<Ia>, cx: &mut Context<Self>) {
        self.sin_titulo = sin_titulo;
        cx.notify();
    }

    /// Enseña lo que se le pide para eso, o lo guarda si ya se veía.
    fn abre_el_encargo(&mut self, cosa: Cosa, window: &mut Window, cx: &mut Context<Self>) {
        if self.encargo.take().is_none_or(|(abierto, ..)| abierto != cosa) {
            let dice = Ayuda::puesta(cx).encargo(cosa).to_string();
            let cuadro = cx.new(|cx| TextareaState::new(window, cx).auto_grow(3, 9).default_value(dice));
            let oye = cx.subscribe(&cuadro, move |_, cuadro, suceso: &InputEvent, cx| {
                if matches!(suceso, InputEvent::Change) {
                    let dice = cuadro.read(cx).value().to_string();
                    Ayuda::cambia(cx, |ayuda| ayuda.pon_encargo(cosa, &dice));
                }
            });
            self.encargo = Some((cosa, cuadro, oye));
        }
        cx.notify();
    }

    fn el_de_siempre(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if let Some((cosa, cuadro, _)) = &self.encargo {
            Ayuda::cambia(cx, |ayuda| ayuda.pon_encargo(*cosa, ""));
            cuadro.update(cx, |cuadro, cx| cuadro.set_value(cosa.el_de_siempre(), window, cx));
        }
    }

    // -----------------------------------------------------------------------------------------
    // Cada cosa que sabe hacer

    /// Un nombre, lo que se elige a su derecha y, debajo, lo que hace y lo que cuesta.
    pub(super) fn una(&self, nombre: Cow<'static, str>, elige: impl IntoElement, explica: String, cx: &App) -> Div {
        div()
            .v_flex()
            .gap(px(4.))
            .child(
                div()
                    .h_flex()
                    .flex_wrap()
                    .justify_between()
                    .gap(px(10.))
                    .child(div().font_weight(FontWeight::SEMIBOLD).child(nombre))
                    .child(elige),
            )
            .child(div().max_w(px(470.)).text_sm().line_height(rems(1.35)).text_color(cx.t().ink_muted()).child(explica))
    }

    fn los_titulos(&self, ayuda: &Ayuda, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let t = cx.t();
        let elige = div().h_flex().p(px(2.)).rounded(px(9.)).border_1().border_color(t.line()).text_sm().children(
            Titulos::TODOS.into_iter().enumerate().map(|(n, uno)| {
                let aqui = uno == ayuda.titulos;
                div()
                    .id(("titulos", n))
                    .pulsable(uno.nombre())
                    .px(px(9.))
                    .py(px(3.))
                    .rounded(px(7.))
                    .cursor_pointer()
                    .whitespace_nowrap()
                    .text_color(if aqui { t.ink() } else { t.ink_muted() })
                    .map(|uno| if aqui { uno.bg(t.selected()) } else { uno.hover(|uno| uno.text_color(t.ink())) })
                    .child(uno.nombre())
                    .on_click(move |_, _, cx| Ayuda::cambia(cx, |ayuda| ayuda.titulos = uno))
            }),
        );
        let explica = t!("writing_help.titles_explain", spend = lo_que_gasta(ayuda, DE_UNO)).into_owned();
        // Quien lee esos chats no es la IA con la que se hablaron.
        let pasan = match (&ayuda.con, &ayuda.opencode, ayuda.titulos) {
            (_, _, Titulos::No) | (None, None, Titulos::DeClaude) => None,
            (None, None, Titulos::Todos) => Some(t!("writing_help.others_through_claude").into_owned()),
            (Some(otro), _, _) => Some(t!("writing_help.through", provider = shown_name(&otro.proveedor.nombre)).into_owned()),
            (None, Some(_), _) => Some(t!("writing_help.through", provider = Ia::OpenCode.nombre()).into_owned()),
        };
        self.una(t!("writing_help.titles"), elige, explica, cx)
            .children(pasan.map(|dicho| div().text_sm().text_color(t.ink_soft()).child(dicho)))
            .children(self.los_que_ya_hay(ayuda, cx))
            .when(ayuda.titulos != Titulos::No, |fila| fila.child(self.lo_que_se_le_dice(Cosa::Titulo, ayuda, cx)))
    }

    /// Ponérselo a los que ya había gasta de golpe: se dice cuánto y solo se hace si se pide.
    fn los_que_ya_hay(&self, ayuda: &Ayuda, cx: &mut Context<Self>) -> Option<Div> {
        let t = cx.t();
        let fila = div().h_flex().flex_wrap().gap(px(10.)).pt(px(4.)).text_sm();
        if let Some((van, todos)) = ayuda.tanda {
            let para = Button::new("deja-de-titular").small().ghost().label(t!("writing_help.stop"));
            return Some(
                fila.child(div().text_color(t.ink()).child(t!("writing_help.progress", done = van, total = todos)))
                    .child(para.on_click(cx.listener(|_, _, _, cx| cx.emit(AvisoAyuda::Para)))),
            );
        }
        let cuantos = self.sin_titulo.iter().filter(|ia| ayuda.titula_a(**ia)).count();
        if cuantos == 0 {
            return None;
        }
        let nombre = if cuantos == 1 { t!("writing_help.title_one") } else { t!("writing_help.title_many", count = cuantos) };
        let gasta = t!("writing_help.about_total", spend = lo_que_gasta(ayuda, DE_UNO * cuantos as u64));
        Some(
            fila.child(
                Button::new("titula-los-que-hay")
                    .small()
                    .outline()
                    .label(nombre)
                    .on_click(cx.listener(|_, _, _, cx| cx.emit(AvisoAyuda::PonATodos))),
            )
            .child(div().text_color(t.ink_muted()).child(gasta)),
        )
    }

    fn lo_que_se_le_dice(&self, cosa: Cosa, ayuda: &Ayuda, cx: &mut Context<Self>) -> Div {
        let t = cx.t();
        let suyo = self.encargo.as_ref().filter(|(abierto, ..)| *abierto == cosa);
        let (abierto, cambiado) = (suyo.is_some(), ayuda.cambiado(cosa).is_some());
        let abre = div()
            .id(("lo-que-se-le-dice", cosa as usize))
            .pulsable(t!("writing_help.what_it_is_told_hint"))
            .h_flex()
            .gap(px(4.))
            .py(px(4.))
            .text_sm()
            .cursor_pointer()
            .text_color(t.ink_muted())
            .hover(|fila| fila.text_color(t.ink()))
            .child(t!("writing_help.what_it_is_told"))
            .when(cambiado, |fila| fila.child(t!("writing_help.changed_by_you")))
            .child(Icon::new(if abierto { IconName::ChevronDown } else { IconName::ChevronRight }).xsmall())
            .on_click(cx.listener(move |este, _, window, cx| este.abre_el_encargo(cosa, window, cx)));
        div().v_flex().child(div().h_flex().child(abre)).children(suyo.map(|(_, cuadro, _)| {
            div()
                .v_flex()
                .gap(px(6.))
                .child(Textarea::new(cuadro).text_sm())
                .when(cambiado, |caja| {
                    let vuelve = Button::new("el-de-siempre").small().ghost().label(t!("writing_help.back_to_default"));
                    caja.child(div().h_flex().child(
                        vuelve.on_click(cx.listener(|este, _, window, cx| este.el_de_siempre(window, cx))),
                    ))
                })
        }))
    }

    /// Algo que solo pasa al pulsar su botón: encenderlo es que el botón salga.
    fn con_su_boton(&self, cosa: Cosa, ayuda: &Ayuda, cx: &mut Context<Self>) -> Option<Div> {
        let (id, nombre, puesto, explica) = match cosa {
            Cosa::Titulo => return None,
            Cosa::AlDia => (
                "con-al-dia",
                t!("writing_help.catch_up"),
                ayuda.al_dia,
                t!("writing_help.catch_up_explain", spend = lo_que_gasta(ayuda, DE_AL_DIA)).into_owned(),
            ),
            Cosa::Peticion => (
                "con-peticion",
                t!("writing_help.tidy"),
                // Its button is there unless they have said no.
                ayuda.peticion || !ayuda.peticion_ofrecida,
                t!("writing_help.tidy_explain", spend = lo_que_gasta(ayuda, DE_UNA_PETICION)).into_owned(),
            ),
        };
        let elige = Switch::new(id).small().checked(puesto).on_click(move |si: &bool, _, cx| {
            Ayuda::cambia(cx, |ayuda| match cosa {
                Cosa::AlDia => ayuda.al_dia = *si,
                _ => (ayuda.peticion, ayuda.peticion_ofrecida) = (*si, true),
            });
        });
        let fila = self.una(nombre, elige, explica, cx);
        Some(fila.when(puesto, |fila| fila.child(self.lo_que_se_le_dice(cosa, ayuda, cx))))
    }

    fn next_message(&self, ayuda: &Ayuda, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        // Without having chosen, what a chat of Claude's does as it is set up now.
        let on = ayuda.suggest_next.unwrap_or(self.sabe.cobra != Some(true));
        let choose = Switch::new("suggest-next")
            .small()
            .checked(on)
            .on_click(|yes: &bool, _, cx| Ayuda::cambia(cx, |ayuda| ayuda.suggest_next = Some(*yes)));
        self.una(t!("writing_help.suggest_next"), choose, t!("writing_help.suggest_next_explain").into_owned(), cx)
    }

    fn typing_ahead(&self, ayuda: &Ayuda, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let choose = Switch::new("type-ahead")
            .small()
            .checked(ayuda.type_ahead)
            .on_click(|yes: &bool, _, cx| Ayuda::cambia(cx, |ayuda| ayuda.type_ahead = *yes));
        self.una(t!("writing_help.type_ahead"), choose, t!("writing_help.type_ahead_explain").into_owned(), cx)
    }

    fn los_pasos(&self, ayuda: &Ayuda, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let elige = Switch::new("con-pasos")
            .small()
            .checked(ayuda.pasos)
            .on_click(|si: &bool, _, cx| Ayuda::cambia(cx, |ayuda| ayuda.pasos = *si));
        let tokens = t!("writing_help.tokens", count = con_puntos(1_700));
        let explica = t!("writing_help.steps_explain", tokens = tokens).into_owned();
        self.una(t!("writing_help.steps"), elige, explica, cx)
    }

    fn lo_gastado(&self, ayuda: &Ayuda, cx: &App) -> Option<Div> {
        let t = cx.t();
        let fallo = ayuda.fallo.as_ref().map(|porque| div().text_color(t.error()).child(t!("writing_help.last_failed", why = porque)));
        let por_uso = (ayuda.dolares > 0.).then(|| t!("writing_help.with_your_keys", money = dinero(ayuda.dolares))).unwrap_or_default();
        let tokens = t!("writing_help.tokens", count = con_puntos(ayuda.fichas));
        let lleva = match ayuda.veces {
            1 => t!("writing_help.helped_once", tokens = tokens, paid = por_uso),
            veces => t!("writing_help.helped_many", count = con_puntos(veces), tokens = tokens, paid = por_uso),
        };
        let lleva = (ayuda.veces > 0).then(|| div().child(lleva));
        (fallo.is_some() || lleva.is_some()).then(|| {
            div()
                .v_flex()
                .flex_none()
                .gap(px(4.))
                .px(px(20.))
                .py(px(12.))
                .border_t_1()
                .border_color(t.line())
                .text_sm()
                .text_color(t.ink_muted())
                .children(fallo)
                .children(lleva)
        })
    }

    /// Sin Claude no hay con qué hacerlo, y mejor saberlo antes de encender nada.
    fn falta_claude(&self, cx: &mut Context<Self>) -> Option<Div> {
        let con_otro = Ayuda::puesta(cx).con.is_some() || Ayuda::se_puede(cx);
        if con_otro || !matches!(Cuentas::como_esta(Ia::Claude, cx), Situacion::NoEsta | Situacion::FaltaEntrar) {
            return None;
        }
        let conecta = Button::new("conecta-claude").small().primary().label(t!("writing_help.connect_claude"));
        Some(
            div()
                .h_flex()
                .flex_wrap()
                .justify_between()
                .gap(px(10.))
                .text_sm()
                .child(div().child(t!("writing_help.needs_claude")))
                .child(conecta.on_click(cx.listener(|_, _, _, cx| cx.emit(AvisoAyuda::ConectaClaude)))),
        )
    }

    fn cabecera(&self, cx: &mut Context<Self>) -> Div {
        let t = cx.t();
        div()
            .flex()
            .flex_none()
            .items_start()
            .gap(px(12.))
            .pl(px(20.))
            .pr(px(12.))
            .pt(px(16.))
            .pb(px(14.))
            .child(brand::mark(40., cx))
            .child(
                div()
                    .v_flex()
                    .flex_1()
                    .min_w_0()
                    .gap(px(2.))
                    .child(
                        div().text_size(rems(1.25)).line_height(rems(1.6)).font_weight(FontWeight::SEMIBOLD).child(t!("writing_help.title")),
                    )
                    .child(
                        div()
                            .text_sm()
                            .line_height(rems(1.3))
                            .text_color(t.ink_muted())
                            .child(t!("writing_help.all_off")),
                    ),
            )
            .child(boton("cierra-ayuda", IconName::X, t!("writing_help.close")).on_click(cx.listener(|_, _, _, cx| cx.emit(AvisoAyuda::Cierra))))
    }
}

impl Render for PanelAyuda {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let (t, ayuda) = (cx.t(), Ayuda::puesta(cx));
        let raya = || div().flex_none().h(px(1.)).bg(t.line());
        let dentro = div()
            .id("lo-que-hace-kiri")
            .v_flex()
            .min_h_0()
            .overflow_y_scroll()
            .gap(px(16.))
            .px(px(20.))
            .pt(px(2.))
            .pb(px(20.))
            .children(self.falta_claude(cx))
            .child(self.next_message(&ayuda, cx))
            .child(self.typing_ahead(&ayuda, cx))
            .child(raya())
            .child(self.el_modelo(&ayuda, cx))
            .child(raya())
            .child(self.los_titulos(&ayuda, cx))
            .children([Cosa::AlDia, Cosa::Peticion].into_iter().filter_map(|cosa| {
                let suya = self.con_su_boton(cosa, &ayuda, cx)?;
                Some(div().v_flex().gap(px(16.)).child(raya()).child(suya))
            }))
            .child(raya())
            .child(self.los_pasos(&ayuda, cx));
        div()
            .id("velo-ayuda")
            .absolute()
            .inset_0()
            .occlude()
            .bg(black().opacity(if t.oscuro { 0.35 } else { 0.18 }))
            .on_mouse_down(MouseButton::Left, cx.listener(|_, _, _, cx| cx.emit(AvisoAyuda::Cierra)))
            .child(
                div()
                    .id("kiri-te-ayuda")
                    .v_flex()
                    .mx_auto()
                    .mt(px(64.))
                    .w(px(620.))
                    .max_w(relative(0.94))
                    .max_h(relative(0.86))
                    .rounded(px(14.))
                    .border_1()
                    .border_color(t.line_strong())
                    .bg(t.card())
                    .shadow_lg()
                    .track_focus(&self.foco)
                    .key_context("Input")
                    .capture_action(cx.listener(|este, _: &MoveUp, window, cx| este.mueve(true, window, cx)))
                    .capture_action(cx.listener(|este, _: &MoveDown, window, cx| este.mueve(false, window, cx)))
                    .capture_action(cx.listener(|este, _: &Enter, window, cx| este.intro(window, cx)))
                    .capture_action(cx.listener(|este, _: &Escape, window, cx| {
                        cx.stop_propagation();
                        if !este.cierra_los_modelos(window, cx) {
                            cx.emit(AvisoAyuda::Cierra);
                        }
                    }))
                    .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                    .child(self.cabecera(cx))
                    .child(dentro)
                    .children(self.lo_gastado(&ayuda, cx)),
            )
    }
}
