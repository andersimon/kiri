//! El globo del medidor: cuánto lleva lleno el chat, qué se puede hacer con eso, desde cuándo avisa y cuándo se le da
//! un contexto limpio.

use gpui_kit::assets::IconName;
use gpui_kit::component::StyledExt as _;
use gpui_kit::component::input::{
    Enter, Escape, IndentInline, MoveDown, MoveLeft, MoveRight, MoveUp, OutdentInline,
};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;
use rust_i18n::t;

use crate::motion::{Fill, tendida};
use super::medidor::level;
use crate::flotante::{Junto, Renglon, hoja};
use crate::handoff::when::{LIMITS, Mode, Setting};
use crate::claves::CAP;
use crate::lleno::{Lleno, Nivel, Tope, en_miles};
use crate::piezas::{Pulsable as _, nota};
use crate::selector::Percha;
use crate::tema::ConTintes as _;

/// Lo que tiene que saber del chat.
#[derive(Debug, Clone, Copy)]
pub struct Datos {
    pub lleno: Lleno,
    pub momento: Momento,
    /// Si sabe resumir lo anterior cuando se le pide.
    pub resume: bool,
    /// Si sigue con algo de fondo.
    pub de_fondo: bool,
    /// Whether this AI can be given a fresh session behind the same chat.
    pub refreshes: bool,
    /// Whether it is a Claude in OpenCode, that leaves it less room than it has.
    pub cut: bool,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Momento {
    /// Desde que empezó no se le ha dicho nada.
    SinHablar,
    /// Está en ello, o te espera.
    Ocupada,
    Quieta,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum AvisoGlobo {
    Refresh,
    DeNuevo,
    Resume,
    Cierra,
}

/// Lo que se explica, en una frase o dos.
fn explica(datos: &Datos) -> std::borrow::Cow<'static, str> {
    match datos.momento {
        Momento::SinHablar if datos.lleno.lleva == 0 => t!("meter.empty"),
        Momento::SinHablar => t!("meter.unused"),
        Momento::Ocupada => t!("meter.busy"),
        Momento::Quieta => t!("meter.tokens_explained"),
    }
}

fn que_se_puede(datos: &Datos) -> Vec<(Renglon, AvisoGlobo)> {
    if datos.momento != Momento::Quieta {
        return vec![];
    }
    let olvida = if datos.de_fondo { t!("meter.forget_background") } else { t!("meter.forget") };
    let renglon = |icono, nombre: std::borrow::Cow<'static, str>, detalle: std::borrow::Cow<'static, str>| Renglon {
        icono,
        nombre: nombre.into(),
        letras: vec![],
        detalle: detalle.into(),
        valor: "".into(),
        marcado: None,
    };
    let resume = datos.resume.then(|| {
        let detalle = t!("meter.sum_up_detail");
        (renglon(IconName::FoldVertical, t!("meter.sum_up"), detalle), AvisoGlobo::Resume)
    });
    if !datos.refreshes {
        let fresh = (renglon(IconName::RotateCcw, t!("meter.start_over"), olvida), AvisoGlobo::DeNuevo);
        return [fresh].into_iter().chain(resume).collect();
    }
    // What keeps the task goes first, and what forgets it, last. It waits for what is still running, so then it is not
    // offered.
    let refresh = (renglon(IconName::RefreshCw, t!("handoff.button"), t!("handoff.detail")), AvisoGlobo::Refresh);
    let nothing = (renglon(IconName::RotateCcw, t!("meter.from_nothing"), olvida), AvisoGlobo::DeNuevo);
    Some(refresh).filter(|_| !datos.de_fondo).into_iter().chain(resume).chain([nothing]).collect()
}

/// The settings under the rows, which the arrows also reach.
#[derive(Debug, Clone, Copy, PartialEq)]
enum Choice {
    Refresh,
    From,
    Room,
    Warns,
}

fn choices(datos: &Datos) -> &'static [Choice] {
    match (datos.refreshes, datos.cut) {
        (true, true) => &[Choice::Refresh, Choice::From, Choice::Room, Choice::Warns],
        (true, false) => &[Choice::Refresh, Choice::From, Choice::Warns],
        (false, _) => &[Choice::Warns],
    }
}

pub struct Globo {
    datos: Datos,
    foco: FocusHandle,
    /// Por qué renglón se va.
    en: usize,
    percha: Percha,
    _al_irse: Subscription,
}

impl EventEmitter<AvisoGlobo> for Globo {}

impl Focusable for Globo {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.foco.clone()
    }
}

impl Globo {
    pub fn nuevo(datos: Datos, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let foco = cx.focus_handle();
        foco.focus(window, cx);
        // El teclado se ha ido a otra parte.
        let _al_irse = cx.on_blur(&foco, window, |_, _, cx| cx.emit(AvisoGlobo::Cierra));
        Self { datos, foco, en: 0, percha: Percha::default(), _al_irse }
    }

    pub fn percha(&self) -> Percha {
        self.percha.clone()
    }

    /// Con lo que lleve ahora mismo. En el primer fotograma no sale: aún no se sabe dónde está su botón.
    pub fn flota(este: &Entity<Self>, datos: Datos, cx: &mut App) -> Option<Deferred> {
        este.update(cx, |este, _| este.datos = datos);
        let boton = este.read(cx).percha.sitio()?;
        Some(deferred(Junto::a(boton).por_encima().con(este.clone())))
    }

    fn mueve(&mut self, atras: bool, cx: &mut Context<Self>) {
        cx.stop_propagation();
        // Down the rows of what can be done and on through the settings, when there are those.
        let settings = if self.datos.refreshes { choices(&self.datos).len() } else { 0 };
        let ultimo = (que_se_puede(&self.datos).len() + settings).saturating_sub(1);
        self.en = if atras { self.en.saturating_sub(1) } else { (self.en + 1).min(ultimo) };
        cx.notify();
    }

    /// Which setting the arrows are on. On a row of what can be done, left and right move the warning.
    fn on(&self) -> Option<Choice> {
        let below = self.en.checked_sub(que_se_puede(&self.datos).len())?;
        choices(&self.datos).get(below).copied()
    }

    fn turns(&mut self, back: bool, cx: &mut Context<Self>) {
        cx.stop_propagation();
        let setting = Setting::get(cx);
        match self.on() {
            Some(Choice::Refresh) => chooses(Setting { mode: beside(&Mode::ALL, setting.mode, back), ..setting }, cx),
            Some(Choice::From) => chooses(Setting { limit: beside(&LIMITS, setting.limit, back), ..setting }, cx),
            Some(Choice::Room) => chooses(Setting { whole_room: !back, ..setting }, cx),
            _ => mueve_el_tope(back, cx),
        }
        cx.notify();
    }

    fn elige(&mut self, cx: &mut Context<Self>) {
        cx.stop_propagation();
        if let Some((_, pide)) = que_se_puede(&self.datos).get(self.en) {
            cx.emit(*pide);
        }
    }

    fn pinta_renglon(&self, en: usize, renglon: &Renglon, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        renglon
            .pinta_explicado(en == self.en, cx)
            .id(("que-hacer", en))
            .pulsable(renglon.nombre.clone())
            .cursor_pointer()
            .on_mouse_move(cx.listener(move |este, _, _, cx| {
                if este.en != en {
                    este.en = en;
                    cx.notify();
                }
            }))
            .on_click(cx.listener(move |este, _, _, cx| {
                este.en = en;
                este.elige(cx);
            }))
    }
}

/// Vale para todos los chats: el taller lo apunta, y se nota en los que haya abiertos.
fn avisa_al(tope: Tope, cx: &mut App) {
    if tope != Tope::puesto(cx) {
        cx.set_global(tope);
        cx.refresh_windows();
    }
}

/// For all chats, like the warning.
fn chooses(setting: Setting, cx: &mut App) {
    if setting != Setting::get(cx) {
        cx.set_global(setting);
        cx.refresh_windows();
    }
}

/// The one next to it in its row. At the ends it stays where it is.
fn beside<T: Copy + PartialEq>(row: &[T], now: T, back: bool) -> T {
    let at = row.iter().position(|one| *one == now).unwrap_or(0);
    row[if back { at.saturating_sub(1) } else { (at + 1).min(row.len() - 1) }]
}

fn name_of(mode: Mode) -> std::borrow::Cow<'static, str> {
    match mode {
        Mode::ByItself => t!("handoff.by_itself"),
        Mode::AskMe => t!("handoff.ask_me"),
        Mode::Never => t!("handoff.never"),
    }
}

/// One of the choices of a setting: the one that is on, filled.
fn choice(id: (&'static str, usize), name: SharedString, on: bool, cx: &App) -> Stateful<Div> {
    let t = cx.t();
    div()
        .id(id)
        .pulsable(name.clone())
        .aria_selected(on)
        .px(px(8.))
        .py(px(2.))
        .rounded(px(7.))
        .cursor_pointer()
        .whitespace_nowrap()
        .text_color(if on { t.ink() } else { t.ink_muted() })
        .map(|one| if on { one.bg(t.selected()) } else { one.hover(|one| one.text_color(t.ink())) })
        .child(name)
}

fn mueve_el_tope(atras: bool, cx: &mut App) {
    cx.stop_propagation();
    avisa_al(Tope::puesto(cx).siguiente(atras), cx);
}

fn cierra(cx: &mut Context<Globo>) {
    cx.stop_propagation();
    cx.emit(AvisoGlobo::Cierra);
}

/// Lo que mete la hoja por cada lado: la raya de abajo llega hasta el borde.
const MARGEN: Pixels = px(6.);
/// De la hoja a lo que se lee: las letras caen donde el icono de cada renglón.
const SANGRIA: Pixels = px(10.);

/// How full it is, with a tick where it warns. Past the warning, in one color.
fn bar(lleno: Lleno, tope: Tope, fill: Fill, luz: Hsla, cx: &App) -> impl IntoElement + use<> {
    let floja = cx.t().line_strong();
    let avisa = tope.0.map(|tope| (f32::from(tope) / 100., if lleno.tanto() >= tope { luz } else { floja }));
    tendida(lleno.parte(), avisa, 10., fill, floja)
}

impl Render for Globo {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let (t, tope, lleno) = (cx.t(), Tope::puesto(cx), self.datos.lleno);
        let nivel = level(lleno, Setting::get(cx), tope);
        let bien = nivel == Nivel::Bien;
        let (luz, letra) = if bien { (t.ink_soft(), t.ink()) } else { (t.accent(), t.accent_ink()) };
        let hay = que_se_puede(&self.datos);
        let renglones: Vec<_> =
            hay.iter().enumerate().map(|(en, (renglon, _))| self.pinta_renglon(en, renglon, cx)).collect();
        let cifras = div()
            .h_flex()
            .justify_between()
            .gap(px(12.))
            .child(div().min_w_0().truncate().child(lleno.en_fichas()))
            .child(div().flex_none().text_color(letra).child(t!("usage.percent", value = lleno.tanto())));
        let cuenta = div()
            .v_flex()
            .flex_none()
            .gap(px(7.))
            .px(SANGRIA)
            .pt(px(6.))
            .pb(px(8.))
            .children(lleno.aviso(nivel).map(|dicho| div().text_color(letra).child(dicho)))
            .child(cifras)
            .child(bar(lleno, tope, if bien { Fill::Smoke } else { Fill::Solid(luz) }, luz, cx))
            .child(nota(explica(&self.datos), cx).text_sm().line_height(rems(1.3)));
        let warns = Tope::TODOS.iter().enumerate().map(|(en, uno)| {
            let uno = *uno;
            let one = choice(("avisa", en), uno.nombre().into(), uno == tope, cx);
            one.on_click(move |_, _, cx| avisa_al(uno, cx)).into_any_element()
        });
        let warns: Vec<AnyElement> = warns.collect();
        let setting = Setting::get(cx);
        let (modes, limits): (Vec<AnyElement>, Vec<AnyElement>) = if self.datos.refreshes {
            let modes = Mode::ALL.iter().enumerate().map(|(en, mode)| {
                let mode = *mode;
                let one = choice(("refresh", en), name_of(mode).into_owned().into(), mode == setting.mode, cx);
                one.on_click(move |_, _, cx| chooses(Setting { mode, ..Setting::get(cx) }, cx)).into_any_element()
            });
            let limits = LIMITS.iter().enumerate().map(|(en, limit)| {
                let limit = *limit;
                let name = t!("usage.percent", value = limit).into_owned().into();
                let one = choice(("refresh-from", en), name, limit == setting.limit, cx);
                one.on_click(move |_, _, cx| chooses(Setting { limit, ..Setting::get(cx) }, cx)).into_any_element()
            });
            (modes.collect(), limits.collect())
        } else {
            (vec![], vec![])
        };
        let on = self.on();
        let row = |which: Choice, name: std::borrow::Cow<'static, str>, choices: Vec<AnyElement>| {
            div()
                .h_flex()
                .flex_wrap()
                .justify_between()
                .gap_x(px(12.))
                .px(px(3.))
                .rounded(px(7.))
                .when(on == Some(which), |row| row.bg(t.raised()))
                .child(name.into_owned())
                .child(div().h_flex().flex_wrap().justify_end().children(choices))
        };
        let refresh = self.datos.refreshes.then(|| {
            let mode = row(Choice::Refresh, t!("handoff.setting"), modes);
            // "Ask me" has no one to ask while `/away` is on.
            let away = (setting.mode == Mode::AskMe).then(|| nota(t!("handoff.away_note"), cx).px(px(3.)).line_height(rems(1.3)));
            let from = row(Choice::From, t!("handoff.from", tokens = lleno.at(setting.limit)), limits);
            let room = self.datos.cut.then(|| {
                let names = [(false, en_miles(CAP)), (true, t!("handoff.whole_room").into_owned())];
                let rooms = names.into_iter().enumerate().map(|(en, (whole_room, name))| {
                    let one = choice(("room", en), name.into(), whole_room == setting.whole_room, cx);
                    one.on_click(move |_, _, cx| chooses(Setting { whole_room, ..Setting::get(cx) }, cx)).into_any_element()
                });
                let explained = nota(t!("handoff.room_explained"), cx).px(px(3.)).line_height(rems(1.3));
                div().v_flex().child(row(Choice::Room, t!("handoff.room"), rooms.collect())).child(explained)
            });
            div().v_flex().child(mode).children(away).child(from).children(room)
        });
        let pie = div()
            .v_flex()
            .flex_none()
            .gap(px(2.))
            .mx(-MARGEN)
            .mb(-MARGEN)
            .mt(px(3.))
            .pl(SANGRIA + MARGEN - px(3.))
            .pr(px(6.))
            .py(px(7.))
            .border_t_1()
            .border_color(t.line())
            .text_sm()
            .children(refresh)
            .child(row(Choice::Warns, t!("meter.when_warns"), warns));
        hoja(cx)
            .id("globo")
            .max_w(px(460.))
            // Las teclas las recibe la hoja, que se hace pasar por un cuadro de escribir: son las mismas.
            .track_focus(&self.foco)
            .key_context("Input")
            .capture_action(cx.listener(|este, _: &MoveUp, _, cx| este.mueve(true, cx)))
            .capture_action(cx.listener(|este, _: &MoveDown, _, cx| este.mueve(false, cx)))
            .capture_action(cx.listener(|este, _: &MoveLeft, _, cx| este.turns(true, cx)))
            .capture_action(cx.listener(|este, _: &MoveRight, _, cx| este.turns(false, cx)))
            .capture_action(cx.listener(|este, _: &Enter, _, cx| este.elige(cx)))
            .capture_action(cx.listener(|_, _: &Escape, _, cx| cierra(cx)))
            .capture_action(cx.listener(|_, _: &IndentInline, _, cx| cierra(cx)))
            .capture_action(cx.listener(|_, _: &OutdentInline, _, cx| cierra(cx)))
            .on_mouse_down_out(cx.listener(|este, raton: &MouseDownEvent, _, cx| {
                // Su botón lo cierra él: si no, el mismo toque lo cerraría y lo volvería a abrir.
                if !este.percha.sitio().is_some_and(|sitio| sitio.contains(&raton.position)) {
                    cx.emit(AvisoGlobo::Cierra);
                }
            }))
            .child(cuenta)
            .children(renglones)
            .child(pie)
    }
}

#[cfg(test)]
mod pruebas {
    use super::{AvisoGlobo, Choice, Datos, Momento, choices, explica, que_se_puede};
    use crate::lleno::Lleno;

    fn datos(momento: Momento) -> Datos {
        let lleno = Lleno::nuevo(76_000, 200_000, true).unwrap();
        Datos { lleno, momento, resume: true, de_fondo: false, refreshes: true, cut: false }
    }

    fn se_puede(datos: Datos) -> Vec<AvisoGlobo> {
        que_se_puede(&datos).into_iter().map(|(_, pide)| pide).collect()
    }

    #[test]
    fn solo_se_ofrece_lo_que_esa_ia_sabe_hacer() {
        let quiet = datos(Momento::Quieta);
        assert_eq!(se_puede(quiet), [AvisoGlobo::Refresh, AvisoGlobo::Resume, AvisoGlobo::DeNuevo]);
        assert_eq!(se_puede(Datos { resume: false, ..quiet }), [AvisoGlobo::Refresh, AvisoGlobo::DeNuevo]);
        // One that cannot be refreshed stays as it was.
        let cannot = Datos { refreshes: false, ..quiet };
        assert_eq!(se_puede(cannot), [AvisoGlobo::DeNuevo, AvisoGlobo::Resume]);
        assert_eq!(que_se_puede(&cannot)[0].0.nombre.as_ref(), "Start fresh here");
        assert_eq!(que_se_puede(&quiet)[2].0.nombre.as_ref(), "Start from nothing");
        assert_eq!(que_se_puede(&quiet)[0].0.nombre.as_ref(), "Refresh and carry on");
    }

    #[test]
    fn the_room_is_only_asked_about_where_opencode_cuts_it() {
        let quiet = datos(Momento::Quieta);
        assert!(!choices(&quiet).contains(&Choice::Room));
        assert!(choices(&Datos { cut: true, ..quiet }).contains(&Choice::Room));
        assert_eq!(choices(&Datos { cut: true, refreshes: false, ..quiet }), [Choice::Warns]);
        assert_eq!(quiet.lleno.at(50), "100,000");
    }

    #[test]
    fn a_medias_o_sin_haber_hablado_no_hay_nada_que_vaciar_y_se_dice() {
        for momento in [Momento::Ocupada, Momento::SinHablar] {
            assert_eq!(se_puede(datos(momento)), []);
            assert_ne!(explica(&datos(momento)), explica(&datos(Momento::Quieta)));
        }
        let vacio = Datos { lleno: Lleno::nuevo(0, 200_000, true).unwrap(), ..datos(Momento::SinHablar) };
        assert_ne!(explica(&vacio), explica(&datos(Momento::SinHablar)));
    }

    #[test]
    fn si_deja_algo_de_fondo_se_avisa_de_que_se_para() {
        let detalle = |datos: Datos| {
            que_se_puede(&datos).into_iter().find(|one| one.1 == AvisoGlobo::DeNuevo).unwrap().0.detalle
        };
        assert!(detalle(Datos { de_fondo: true, ..datos(Momento::Quieta) }).contains("background"));
        assert!(!detalle(datos(Momento::Quieta)).contains("background"));
        assert!(!se_puede(Datos { de_fondo: true, ..datos(Momento::Quieta) }).contains(&AvisoGlobo::Refresh), "it would do nothing");
    }
}
