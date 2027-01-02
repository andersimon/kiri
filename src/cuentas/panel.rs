//! The "Agents" window, with two tabs. "Agents": all the AIs kiri knows how to drive, which are ready and what each one
//! still needs. "API keys & local models": the panel of `claves`, shown here as it is.

use std::borrow::Cow;

use gpui_kit::assets::IconName;
use gpui_kit::component::button::{Button, ButtonVariants as _};
use gpui_kit::component::input::{Enter, Escape, Input, InputEvent, InputState, MoveDown, MoveUp};
use gpui_kit::component::Disableable as _;
use gpui_kit::component::{Icon, Sizable as _, StyledExt as _};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;
use rust_i18n::t;

use super::vista::lo_siguiente;
use super::{Cuentas, Paso, Situacion, conexion};
use crate::claves::{Claves, ContenidoDeClaves};
use crate::ias::{Entra, Ia, Instaladas};
use crate::logos::Casa;
use crate::piezas::{Pulsable as _, boton, segmentos};
use crate::tema::ConTintes as _;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Tab {
    Agents,
    Keys,
}

impl Tab {
    const ALL: [Self; 2] = [Self::Agents, Self::Keys];
}

pub enum AvisoPanel {
    /// Se empieza ese paso con esa IA.
    Pide(Ia, Paso),
    /// Empezar un hilo con ella.
    Usa(Ia),
    /// The person chose a named Claude account as this project's default.
    UseClaudeAccount(String),
    Cierra,
}

pub struct Panel {
    foco: FocusHandle,
    /// Por cuál se va, y la que está desplegada.
    en: usize,
    abierta: Option<Ia>,
    tab: Tab,
    /// New named Claude account being typed.
    new_account: Entity<InputState>,
    /// Made the first time its tab is shown, and kept while the window is open.
    keys: Option<Entity<ContenidoDeClaves>>,
    _miran: Vec<Subscription>,
}

impl EventEmitter<AvisoPanel> for Panel {}

impl Focusable for Panel {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.foco.clone()
    }
}

fn todas() -> impl Iterator<Item = Ia> {
    Ia::TODAS.into_iter().filter(|ia| *ia != Ia::Gemini && ia.conversa())
}

/// Lo que se dice de ella a la derecha, si no hay un botón.
fn palabra(como: Situacion) -> Cow<'static, str> {
    match como {
        Situacion::EnMarcha(Paso::Instala) => t!("accounts.installing"),
        Situacion::EnMarcha(Paso::Entra) => t!("accounts.waiting_browser"),
        Situacion::EnMarcha(Paso::PonAlDia) => t!("accounts.updating"),
        Situacion::HaFallado(_) => t!("accounts.did_not_work"),
        Situacion::Lista => t!("accounts.ready"),
        Situacion::NoEsta | Situacion::FaltaEntrar | Situacion::NoSeSabe => "".into(),
    }
}

impl Panel {
    /// Con una ya desplegada, si se ha abierto por ella.
    pub fn nuevo(abierta: Option<Ia>, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let foco = cx.focus_handle();
        foco.focus(window, cx);
        Cuentas::pregunta_quien_esta(cx);
        Cuentas::mira_si_hay_nuevas(cx);
        let en = todas().position(|ia| Some(ia) == abierta).unwrap_or(0);
        let new_account = cx.new(|cx| InputState::new(window, cx).placeholder(t!("accounts.new_name")));
        let oye_nuevo = cx.subscribe_in(&new_account, window, |este, _, suceso: &InputEvent, window, cx| {
            if let InputEvent::PressEnter { .. } = suceso {
                este.add_account(window, cx);
            }
        });
        let _miran = vec![
            cx.observe_global::<Cuentas>(|_, cx| cx.notify()),
            cx.observe_global::<Instaladas>(|_, cx| {
                Cuentas::pregunta_quien_esta(cx);
                cx.notify();
            }),
            // The line about having no account goes once there is a key.
            cx.observe_global::<Claves>(|_, cx| cx.notify()),
            oye_nuevo,
        ];
        Self { foco, en, abierta, tab: Tab::Agents, new_account, keys: None, _miran }
    }

    /// Goes to that tab, and the keyboard with it.
    pub fn show(&mut self, tab: Tab, window: &mut Window, cx: &mut Context<Self>) {
        self.tab = tab;
        let focus = match tab {
            Tab::Agents => self.foco.clone(),
            Tab::Keys => self.keys.get_or_insert_with(|| cx.new(|cx| ContenidoDeClaves::nuevo(window, cx))).focus_handle(cx),
        };
        focus.focus(window, cx);
        cx.notify();
    }

    pub fn ensena(&mut self, ia: Ia, cx: &mut Context<Self>) {
        self.en = todas().position(|otra| otra == ia).unwrap_or(0);
        self.abierta = Some(ia);
        cx.notify();
    }

    fn add_account(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let name = self.new_account.read(cx).value().trim().to_string();
        if name.is_empty() || !super::add_claude_account(&name, cx) {
            return;
        }
        self.new_account.update(cx, |input, cx| input.set_value("", window, cx));
        // Starting a sign-in in the new account's own folder, and making it this project's default.
        Cuentas::claude_sign_in(&name, cx);
        cx.emit(AvisoPanel::UseClaudeAccount(name));
        cx.notify();
    }

    fn mueve(&mut self, atras: bool, cx: &mut Context<Self>) {
        cx.stop_propagation();
        let ultima = todas().count() - 1;
        self.en = if atras { self.en.saturating_sub(1) } else { (self.en + 1).min(ultima) };
        cx.notify();
    }

    /// Con Intro: primero la despliega y, si ya lo está, hace lo que toque.
    fn elige(&mut self, cx: &mut Context<Self>) {
        cx.stop_propagation();
        let Some(ia) = todas().nth(self.en) else { return };
        let siguiente = lo_siguiente(ia, Cuentas::como_esta(ia, cx), Cuentas::hay_nueva(ia, cx));
        match siguiente.filter(|_| self.abierta == Some(ia)) {
            Some((_, paso)) => cx.emit(AvisoPanel::Pide(ia, paso)),
            None if self.abierta == Some(ia) && Cuentas::como_esta(ia, cx) == Situacion::Lista => cx.emit(AvisoPanel::Usa(ia)),
            None => self.ensena(ia, cx),
        }
    }

    fn una(&self, n: usize, ia: Ia, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let t = cx.t();
        let (como, nueva) = (Cuentas::como_esta(ia, cx), Cuentas::hay_nueva(ia, cx));
        let (abierta, elegida) = (self.abierta == Some(ia), self.en == n);
        let lista = como == Situacion::Lista;
        let casa = Casa::de(ia, None);
        let mal = matches!(como, Situacion::HaFallado(_));
        // Desplegada, el botón está abajo, con su explicación.
        let siguiente = lo_siguiente(ia, como, nueva).filter(|_| !abierta && !mal).map(|(nombre, paso)| {
            let nombre = if paso == Paso::Entra { t!("accounts.sign_in_short") } else { nombre };
            Button::new(("empieza", n)).small().outline().label(nombre).on_click(cx.listener(move |este, _, _, cx| {
                este.ensena(ia, cx);
                cx.emit(AvisoPanel::Pide(ia, paso));
            }))
        });
        let te_toca = matches!(como, Situacion::EnMarcha(Paso::Entra) | Situacion::FaltaEntrar);
        let color = match () {
            _ if mal => t.error(),
            _ if lista => t.ink_soft(),
            _ if te_toca => t.waits(),
            _ => t.accent_ink(),
        };
        // "Ready" also beside "Update": nothing else in the row would say that it is signed in.
        let dice = (siguiente.is_none() || lista).then(|| div().flex_none().text_sm().text_color(color).child(palabra(como)));
        // El botón va al lado, y no dentro: son dos cosas que se pueden pulsar.
        let nombrada = div()
            .id(("ia", n))
            .pulsable(ia.nombre())
            .h_flex()
            .flex_1()
            .min_w_0()
            .h_full()
            .gap(px(12.))
            .cursor_pointer()
            // Con su color solo si está lista: si no, apagado como el resto.
            .child(casa.logo(18., if lista { t.de_marca(casa, t.ink()) } else { t.ink_muted() }))
            .child(
                div()
                    .v_flex()
                    .flex_1()
                    .min_w_0()
                    .child(div().font_weight(FontWeight::SEMIBOLD).line_height(rems(1.3)).child(ia.nombre()))
                    .child(
                        div()
                            .truncate()
                            .text_xs()
                            .line_height(rems(1.1))
                            .text_color(t.ink_muted())
                            .child(ia.account(&crate::i18n::current())),
                    ),
            )
            .children(dice)
            .on_click(cx.listener(move |este, _, _, cx| {
                este.en = n;
                este.abierta = if abierta { None } else { Some(ia) };
                cx.notify();
            }));
        let fila = div()
            .id(("fila", n))
            .h_flex()
            .gap(px(12.))
            .h(px(48.))
            .px(px(12.))
            .rounded(px(8.))
            .when(elegida && !abierta, |fila| fila.bg(t.raised()))
            .hover(|fila| fila.bg(t.raised()))
            .child(nombrada)
            .children(siguiente);
        let este = cx.entity().downgrade();
        div()
            .v_flex()
            .flex_none()
            .rounded(px(10.))
            .when(abierta, |caja| caja.bg(t.well()).border_1().border_color(t.line()))
            .child(fila)
            .when(abierta, |caja| {
                let camino = conexion(("camino", n), ia, move |paso, _, cx| {
                    este.update(cx, |_, cx| cx.emit(AvisoPanel::Pide(ia, paso))).ok();
                });
                let usa = lista.then(|| {
                    let boton = Button::new(("usa", n)).small().primary().label(t!("accounts.start_with", ai = ia.nombre()));
                    div().h_flex().child(boton.on_click(cx.listener(move |_, _, _, cx| cx.emit(AvisoPanel::Usa(ia)))))
                });
                // Under the name.
                let dentro = div().v_flex().gap(px(10.)).pl(px(42.)).pr(px(14.)).pt(px(2.)).pb(px(14.));
                let named = (ia == Ia::Claude).then(|| self.claude_accounts(cx));
                caja.child(dentro.child(camino).children(usa).children(named))
            })
    }
}

impl Panel {
    /// Named Claude accounts: each with its own `CLAUDE_CONFIG_DIR`, plus a box to add another.
    fn claude_accounts(&self, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let t = cx.t();
        let accounts = super::claude_accounts(cx);
        let rows: Vec<_> = accounts.into_iter().map(|account| {
            let busy = Cuentas::claude_account_gestion(&account, cx).is_some();
            let name = account.clone();
            div()
                .id(SharedString::from(format!("cuenta-claude-{account}")))
                .h_flex()
                .gap_2()
                .child(div().flex_1().min_w_0().truncate().child(account.clone()))
                .child(
                    Button::new(SharedString::from(format!("usa-cuenta-{account}")))
                        .small()
                        .outline()
                        .label(t!("accounts.use_in_project"))
                        .on_click(cx.listener(move |_, _, _, cx| cx.emit(AvisoPanel::UseClaudeAccount(name.clone())))),
                )
                .child(
                    Button::new(SharedString::from(format!("entra-cuenta-{account}")))
                        .small()
                        .ghost()
                        .disabled(busy)
                        .label(t!("accounts.sign_in_short"))
                        .on_click(cx.listener(move |_, _, _, cx| Cuentas::claude_sign_in(&account, cx))),
                )
        }).collect();
        div()
            .v_flex()
            .gap_2()
            .pt_1()
            .child(div().text_xs().text_color(t.ink_muted()).child(t!("accounts.claude_accounts")))
            .children(rows)
            .child(Input::new(&self.new_account).small())
            .child(
                Button::new("anade-cuenta")
                    .small()
                    .ghost()
                    .label(t!("accounts.add"))
                    .on_click(cx.listener(|este, _, window, cx| este.add_account(window, cx))),
            )
    }

    /// The two tabs, the close button and one line on what the tab is for.
    fn header(&self, cx: &mut Context<Self>) -> Div {
        let t = cx.t();
        let this = cx.entity().downgrade();
        let tabs = Tab::ALL.map(|tab| {
            let name = match tab {
                Tab::Agents => t!("accounts.title"),
                Tab::Keys => t!("keys.title"),
            };
            (SharedString::from(name), tab == self.tab)
        });
        let choose = move |n: usize, window: &mut Window, cx: &mut App| {
            this.update(cx, |this, cx| this.show(Tab::ALL[n], window, cx)).ok();
        };
        let intro = match self.tab {
            Tab::Agents => t!("accounts.intro"),
            Tab::Keys => t!("keys.explain"),
        };
        div()
            .v_flex()
            .flex_none()
            .gap(px(10.))
            .pl(px(20.))
            .pr(px(12.))
            .pt(px(14.))
            .pb(px(10.))
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap_3()
                    .child(div().flex().flex_1().min_w_0().child(segmentos("tabs", tabs.into(), choose, cx)))
                    .child(
                        boton("cierra-ias", IconName::X, t!("accounts.close"))
                            .on_click(cx.listener(|_, _, _, cx| cx.emit(AvisoPanel::Cierra))),
                    ),
            )
            .child(div().pr(px(8.)).text_sm().line_height(rems(1.3)).text_color(t.ink_muted()).child(intro))
    }

    /// For someone signed in nowhere and with no key yet: the other way in.
    fn without_account(&self, cx: &mut Context<Self>) -> Option<impl IntoElement + use<>> {
        // Updating, or having failed to, it is signed in as before.
        let signed_in = |ia: Ia| {
            ia.ficha().entra != Entra::SinCuenta
                && matches!(
                    Cuentas::como_esta(ia, cx),
                    Situacion::Lista | Situacion::EnMarcha(Paso::PonAlDia) | Situacion::HaFallado(Paso::PonAlDia)
                )
        };
        if todas().any(signed_in) || !Claves::puestos(cx).is_empty() {
            return None;
        }
        let t = cx.t();
        let said = t!("accounts.no_account");
        Some(
            div()
                .id("no-account")
                .pulsable(said.clone())
                .h_flex()
                .flex_none()
                .gap(px(8.))
                .mx(px(8.))
                .mb(px(8.))
                .px(px(12.))
                .py(px(8.))
                .rounded(px(8.))
                .cursor_pointer()
                .text_sm()
                .line_height(rems(1.3))
                .text_color(t.ink_soft())
                .hover(|line| line.bg(t.raised()).text_color(t.ink()))
                .child(div().flex_1().min_w_0().child(said))
                .child(Icon::new(IconName::ArrowRight).size(px(14.)).flex_none())
                .on_click(cx.listener(|this, _, window, cx| this.show(Tab::Keys, window, cx))),
        )
    }
}

impl Render for Panel {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let t = cx.t();
        let agents = self.tab == Tab::Agents;
        let header = self.header(cx);
        let (list, without_account) = if agents {
            let filas: Vec<_> = todas().enumerate().map(|(n, ia)| self.una(n, ia, cx).into_any_element()).collect();
            let list = div()
                .id("las-ia")
                .v_flex()
                .min_h_0()
                .overflow_y_scroll()
                .gap(px(2.))
                .px(px(8.))
                .pb(px(10.))
                .children(filas);
            (Some(list), self.without_account(cx))
        } else {
            (None, None)
        };
        let keys = self.keys.clone().filter(|_| !agents);
        div()
            .id("velo-ias")
            .absolute()
            .inset_0()
            .occlude()
            .bg(black().opacity(if t.oscuro { 0.35 } else { 0.18 }))
            .on_mouse_down(MouseButton::Left, cx.listener(|_, _, _, cx| cx.emit(AvisoPanel::Cierra)))
            .child(
                div()
                    .id("tus-ia")
                    .v_flex()
                    .mx_auto()
                    .mt(px(64.))
                    .w(px(580.))
                    .max_w(relative(0.94))
                    .max_h(relative(0.86))
                    .rounded(px(14.))
                    .border_1()
                    .border_color(t.line_strong())
                    .bg(t.card())
                    .shadow_lg()
                    // Las teclas las recibe la hoja, que se hace pasar por un cuadro de escribir: son las mismas. En la
                    // otra pestaña son de su panel, que tiene su propio foco.
                    .when(agents, |sheet| sheet.track_focus(&self.foco))
                    .key_context("Input")
                    .capture_action(cx.listener(|este, _: &MoveUp, _, cx| {
                        if este.tab == Tab::Agents {
                            este.mueve(true, cx);
                        }
                    }))
                    .capture_action(cx.listener(|este, _: &MoveDown, _, cx| {
                        if este.tab == Tab::Agents {
                            este.mueve(false, cx);
                        }
                    }))
                    .on_action(cx.listener(|este, _: &Enter, _, cx| match este.tab {
                        Tab::Agents => este.elige(cx),
                        Tab::Keys => cx.propagate(),
                    }))
                    .capture_action(cx.listener(|este, _: &Escape, window, cx| {
                        cx.stop_propagation();
                        // In the keys panel there may be a step to take back first.
                        let keys = este.keys.clone().filter(|_| este.tab == Tab::Keys);
                        if !keys.is_some_and(|keys| keys.update(cx, |keys, cx| keys.escapa(window, cx))) {
                            cx.emit(AvisoPanel::Cierra);
                        }
                    }))
                    .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                    .child(header)
                    .children(list)
                    .children(without_account)
                    .children(keys),
            )
    }
}
