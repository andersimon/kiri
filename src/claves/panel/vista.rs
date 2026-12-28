//! Lo que se ve de «Claves y proveedores».

use std::borrow::Cow;

use gpui_kit::assets::IconName;
use gpui_kit::component::button::{Button, ButtonVariants as _};
use gpui_kit::component::input::{Input, InputState};
use gpui_kit::component::{Disableable as _, Icon, Sizable as _, StyledExt as _};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;
use rust_i18n::t;

use super::super::{Puesto, shown_name};
use super::super::direccion::Direccion;
use super::{Catalogo, Claves, Como, Contenido, Enter, Fila, MoveDown, MoveUp, Proveedor, Sitio};
use crate::piezas::Pulsable as _;
use crate::tema::{ConTintes as _, FIJA};

/// "Works with OpenCode, Claude Code and what the wolf does."
fn para_que_vale(uno: &Proveedor) -> String {
    let conocido = uno.conocido();
    let claude = conocido.is_some_and(|uno| uno.claude.is_some()).then_some("Claude Code");
    let codex = conocido.is_some_and(|uno| uno.codex.is_some()).then_some("Codex");
    let lobo = uno.direccion().map(|_| t!("keys.what_the_wolf_does").into_owned());
    let programs = [Some("OpenCode"), claude, codex].into_iter().flatten().map(String::from);
    let valen: Vec<String> = programs.chain(lobo).collect();
    t!("keys.works_with", list = crate::i18n::and(&valen, &crate::i18n::current())).into_owned()
}

/// «openrouter.ai», de su página.
fn servidor(pagina: &str) -> String {
    Direccion::de(pagina).map_or_else(|_| t!("keys.their_page").into_owned(), |una| una.servidor.trim_start_matches("www.").to_string())
}

fn pequeno(cx: &App) -> Div {
    div().max_w(px(470.)).text_sm().line_height(rems(1.35)).text_color(cx.t().lana_tenue())
}

impl Contenido {
    fn icono(&self, puesto: &Puesto, cx: &App) -> Icon {
        let t = cx.t();
        if puesto.listo() {
            Icon::new(IconName::CircleCheck).text_color(t.lana())
        } else {
            Icon::new(IconName::Circle).text_color(t.azul_letra())
        }
    }

    /// Una fila que se despliega. A la derecha, algo corto.
    #[allow(clippy::too_many_arguments)]
    fn fila(
        &self,
        n: usize,
        icono: Option<Icon>,
        nombre: String,
        detalle: String,
        lado: Option<AnyElement>,
        dentro: Option<AnyElement>,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let t = cx.t();
        let (abierta, elegida) = (dentro.is_some(), self.en == n);
        let sangria = if icono.is_some() { px(40.) } else { px(12.) };
        div()
            .v_flex()
            .flex_none()
            .rounded(px(10.))
            .when(abierta, |caja| caja.bg(t.hondo()).border_1().border_color(t.hebra()))
            .child(
                div()
                    .id(("proveedor", n))
                    .pulsable(nombre.clone())
                    .h_flex()
                    .flex_none()
                    .gap(px(12.))
                    .h(px(48.))
                    .px(px(12.))
                    .rounded(px(8.))
                    .cursor_pointer()
                    .when(elegida && !abierta, |fila| fila.bg(t.roce()))
                    .hover(|fila| fila.bg(t.roce()))
                    .children(icono.map(|icono| icono.size(px(16.)).flex_none()))
                    .child(
                        div()
                            .v_flex()
                            .flex_1()
                            .min_w_0()
                            .child(div().truncate().font_weight(FontWeight::SEMIBOLD).line_height(rems(1.3)).child(nombre))
                            .child(div().truncate().text_xs().line_height(rems(1.1)).text_color(t.lana_tenue()).child(detalle)),
                    )
                    .children(lado)
                    .on_click(cx.listener(move |este, _, window, cx| este.elige(n, window, cx))),
            )
            .children(dentro.map(|dentro| div().v_flex().gap(px(10.)).pl(sangria).pr(px(14.)).pt(px(2.)).pb(px(14.)).child(dentro)))
            .into_any_element()
    }

    /// Qué hace con lo que se le manda, según él, y dónde lo dice.
    fn lo_que_guarda(&self, uno: &Proveedor, cx: &App) -> Option<Div> {
        let datos = uno.conocido()?.datos?;
        let t = cx.t();
        let donde = datos.donde;
        Some(
            pequeno(cx).child(t!(datos.dice)).child(
                div().flex().child(
                    div()
                        .id("donde-lo-dice")
                        .pulsable(t!("keys.where_said"))
                        .cursor_pointer()
                        .text_xs()
                        .text_color(t.lana_tenue())
                        .underline()
                        .hover(|enlace| enlace.text_color(t.lana()))
                        .child(t!("keys.stated_by", site = servidor(donde), when = t!(datos.cuando)))
                        .on_click(move |_, _, cx| cx.open_url(donde)),
                ),
            ),
        )
    }

    fn lo_que_ha_salido(&self, cx: &App) -> Option<Div> {
        let t = cx.t();
        let linea = |icono, color, dicho: String| {
            div()
                .flex()
                .items_start()
                .gap(px(8.))
                .text_sm()
                .line_height(rems(1.35))
                .child(Icon::new(icono).size(px(15.)).mt(px(2.)).flex_none().text_color(color))
                .child(div().min_w_0().text_color(color).child(dicho))
        };
        Some(match &self.como {
            Como::Nada => return None,
            Como::Probando => linea(IconName::CircleDot, t.azul_letra(), t!("keys.asking").into_owned()),
            Como::Bien(dicho) => linea(IconName::Check, t.lana(), dicho.clone()),
            Como::Mal(dicho) => linea(IconName::CircleAlert, t.grana(), dicho.clone()),
        })
    }

    /// El cuadro de la clave, de dónde se saca y los dos botones.
    fn pon_la_clave(&self, uno: Option<&Proveedor>, cx: &mut Context<Self>) -> Div {
        let probando = self.como == Como::Probando;
        let hace_falta = uno.is_none_or(Proveedor::necesita_clave);
        let guarda = Button::new("prueba-y-guarda")
            .small()
            .primary()
            .disabled(probando)
            .label(if probando { t!("keys.trying") } else { t!("keys.try_and_save") })
            .on_click(cx.listener(|este, _, window, cx| este.prueba_y_guarda(false, window, cx)));
        let igual = matches!(self.como, Como::Mal(_)).then(|| {
            Button::new("guarda-sin-probar")
                .small()
                .ghost()
                .label(t!("keys.save_untried"))
                .on_click(cx.listener(|este, _, window, cx| este.prueba_y_guarda(true, window, cx)))
        });
        let saca = uno.and_then(Proveedor::pagina).map(|pagina| {
            let (pagina, donde) = (pagina.to_string(), servidor(pagina));
            let label = if hace_falta { t!("keys.get_at", site = donde) } else { t!("keys.download_from", site = donde) };
            Button::new("saca-la-clave")
                .small()
                .outline()
                .icon(Icon::new(IconName::ExternalLink))
                .label(label)
                .on_click(move |_, _, cx| cx.open_url(&pagina))
        });
        div()
            .v_flex()
            .gap(px(10.))
            .child(Input::new(&self.clave).mask_toggle())
            .children(self.lo_que_ha_salido(cx))
            .child(div().h_flex().flex_wrap().gap_2().child(guarda).children(igual).children(saca))
    }

    fn detalle_de_uno_puesto(&self, puesto: &Puesto, cx: &mut Context<Self>) -> AnyElement {
        let uno = &puesto.proveedor;
        let dentro = div()
            .v_flex()
            .gap(px(10.))
            .child(pequeno(cx).child(uno.para()))
            .child(pequeno(cx).child(t!("keys.chosen_at_start", works = para_que_vale(uno))))
            .children(self.lo_que_guarda(uno, cx));
        if self.cambia || !puesto.listo() {
            return dentro.child(self.pon_la_clave(Some(uno), cx)).into_any_element();
        }
        if self.quitando {
            let aviso = match puesto.tapada {
                Some(_) => t!("keys.ask_delete_key", name = shown_name(&uno.nombre)),
                None => t!("keys.ask_remove", name = shown_name(&uno.nombre)),
            };
            let quita = Button::new("quita-de-verdad").small().primary().label(t!("keys.remove_from_here"));
            let deja = Button::new("no-la-quites").small().ghost().label(t!("keys.keep_it"));
            return dentro
                .child(div().text_sm().line_height(rems(1.35)).child(aviso))
                .child(
                    div()
                        .h_flex()
                        .gap_2()
                        .child(quita.on_click(cx.listener(|este, _, window, cx| este.quita(window, cx))))
                        .child(deja.on_click(cx.listener(|este, _, _, cx| {
                            este.quitando = false;
                            cx.notify();
                        }))),
                )
                .into_any_element();
        }
        let probando = self.como == Como::Probando;
        let prueba = Button::new("prueba").small().outline().disabled(probando).label(if probando { t!("keys.trying") } else { t!("keys.try") });
        let change = if puesto.tapada.is_some() { t!("keys.change_key") } else { t!("keys.add_key") };
        let otra = Button::new("otra-clave").small().ghost().label(change);
        let quita = Button::new("quita").small().ghost().label(t!("keys.remove"));
        dentro
            .children(self.lo_que_ha_salido(cx))
            .child(
                div()
                    .h_flex()
                    .flex_wrap()
                    .gap_2()
                    .child(prueba.on_click(cx.listener(|este, _, _, cx| este.prueba_otra_vez(cx))))
                    .child(otra.on_click(cx.listener(|este, _, window, cx| este.escribe_otra(window, cx))))
                    .child(quita.on_click(cx.listener(|este, _, _, cx| {
                        (este.quitando, este.como) = (true, Como::Nada);
                        cx.notify();
                    }))),
            )
            .into_any_element()
    }

    fn los_puestos(&self, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let puestos = Claves::puestos(cx).to_vec();
        let mut filas: Vec<AnyElement> = puestos
            .iter()
            .enumerate()
            .map(|(n, puesto)| {
                let t = cx.t();
                let uno = &puesto.proveedor;
                let detalle = match puesto.modelos.len() {
                    0 => uno.para().into_owned(),
                    1 => t!("keys.one_model").into_owned(),
                    cuantos => t!("keys.models", count = crate::piezas::con_puntos(cuantos as u64)).into_owned(),
                };
                let lado = div().flex_none().text_sm();
                let lado = match &puesto.tapada {
                    Some(tapada) => lado.font_family(FIJA).text_color(t.lana_tenue()).child(tapada.clone()),
                    None if puesto.listo() => lado.text_color(t.lana_tenue()).child(t!("payment.no_key")),
                    None => lado.text_color(t.azul_letra()).child(t!("keys.missing")),
                };
                let abierto = self.abierto.as_ref().is_some_and(|abierto| abierto.id == uno.id);
                let dentro = abierto.then(|| self.detalle_de_uno_puesto(puesto, cx));
                self.fila(n, Some(self.icono(puesto, cx)), shown_name(&uno.nombre), detalle, Some(lado.into_any_element()), dentro, cx)
            })
            .collect();
        let mas = Icon::new(IconName::Plus).text_color(cx.t().lana_media());
        let (more, which) = (t!("keys.add_another").into_owned(), t!("keys.add_another_hint").into_owned());
        filas.push(self.fila(puestos.len(), Some(mas), more, which, None, None, cx));
        filas
    }

    fn detalle_de_uno_nuevo(&self, uno: &Proveedor, cx: &mut Context<Self>) -> AnyElement {
        let conocido = uno.conocido();
        let ajeno = conocido.is_some_and(|uno| uno.claude.is_some() && uno.id != "anthropic");
        // Lo que se manda, y a quién, antes de pegar nada.
        let a_quien = uno.direccion().filter(|_| conocido.is_none()).map(|una| t!("keys.only_sent_to", server = una.servidor));
        div()
            .v_flex()
            .gap(px(10.))
            .child(pequeno(cx).child(para_que_vale(uno)))
            .children(a_quien.map(|dicho| pequeno(cx).child(dicho)))
            .children(self.lo_que_guarda(uno, cx))
            .when(ajeno, |caja| {
                caja.child(pequeno(cx).child(t!("keys.claude_with_others")))
            })
            .child(self.pon_la_clave(Some(uno), cx))
            .into_any_element()
    }

    fn los_que_faltan(&self, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let filas = self.filas(cx);
        // Sin dibujo: el mismo en todos no diría nada.
        let una = |(n, fila): (usize, &Fila)| {
            match fila {
                Fila::Uno { proveedor, detalle } => {
                    let abierto = self.abierto.as_ref().is_some_and(|abierto| abierto.id == proveedor.id);
                    let dentro = abierto.then(|| self.detalle_de_uno_nuevo(proveedor, cx));
                    self.fila(n, None, shown_name(&proveedor.nombre), detalle.clone(), None, dentro, cx)
                }
                Fila::PideMas { proveedor } => {
                    let detalle = t!("keys.needs_more").into_owned();
                    self.fila(n, None, shown_name(&proveedor.nombre), detalle, None, None, cx)
                }
                Fila::Otro => {
                    let detalle = t!("keys.any_openai").into_owned();
                    self.fila(n, None, t!("keys.other_address").into_owned(), detalle, None, None, cx)
                }
            }
        };
        filas.iter().enumerate().map(una).collect()
    }

    /// Lo que pasa con el catálogo, si no es que está.
    fn como_va_el_catalogo(&self, cx: &App) -> Option<Div> {
        let dicho = match &self.catalogo {
            Catalogo::Pidiendo => t!("keys.fetching").into_owned(),
            Catalogo::NoLlega(porque) => t!("keys.only_common", why = porque).into_owned(),
            Catalogo::Hay(_) if self.filas(cx).len() == 1 => t!("keys.none_by_name").into_owned(),
            _ => return None,
        };
        Some(pequeno(cx).px(px(20.)).pb(px(8.)).child(dicho))
    }

    fn a_mano(&self, cx: &mut Context<Self>) -> Div {
        let t = cx.t();
        let campo = |nombre: Cow<'static, str>, cuadro: &Entity<InputState>| {
            div()
                .v_flex()
                .gap(px(5.))
                .child(div().text_sm().text_color(t.lana_media()).child(nombre))
                .child(Input::new(cuadro))
        };
        div()
            .v_flex()
            .gap(px(14.))
            .px(px(20.))
            .pb(px(20.))
            .child(pequeno(cx).child(t!("keys.by_hand")))
            .child(campo(t!("keys.name"), &self.nombre))
            .child(campo(t!("keys.address"), &self.direccion))
            .child(campo(t!("keys.models_field"), &self.modelos))
            .child(
                div()
                    .v_flex()
                    .gap(px(5.))
                    .child(div().text_sm().text_color(t.lana_media()).child(t!("keys.key_if_asked")))
                    .child(self.pon_la_clave(None, cx)),
            )
    }

    /// Por dónde se vuelve a lo de antes.
    fn vuelta(&self, nombre: Cow<'static, str>, cx: &mut Context<Self>) -> Div {
        let vuelve = Button::new("vuelve")
            .small()
            .ghost()
            .icon(Icon::new(IconName::ArrowLeft))
            .label(nombre)
            .on_click(cx.listener(|este, _, window, cx| {
                este.escapa(window, cx);
            }));
        div().h_flex().flex_none().px(px(12.)).pb(px(8.)).child(vuelve)
    }
}

impl Render for Contenido {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let lista = |filas: Vec<AnyElement>| {
            div()
                .id("los-proveedores")
                .v_flex()
                .min_h_0()
                .overflow_y_scroll()
                .track_scroll(&self.corre)
                .gap(px(2.))
                .px(px(8.))
                .pb(px(10.))
                .children(filas)
        };
        let hay_puestos = !Claves::puestos(cx).is_empty();
        let caja = div()
            .id("contenido-claves")
            .v_flex()
            .min_h_0()
            // Las teclas las recibe la hoja, que se hace pasar por un cuadro de escribir: son las mismas.
            .track_focus(&self.foco)
            .key_context("Input")
            .capture_action(cx.listener(|este, _: &MoveUp, window, cx| este.mueve(true, window, cx)))
            .capture_action(cx.listener(|este, _: &MoveDown, window, cx| este.mueve(false, window, cx)))
            .capture_action(cx.listener(|este, _: &Enter, window, cx| este.intro(window, cx)));
        match self.sitio {
            Sitio::Puestos => {
                let filas = self.los_puestos(cx);
                caja.child(lista(filas))
            }
            Sitio::Anade => {
                let (filas, dicho) = (self.los_que_faltan(cx), self.como_va_el_catalogo(cx));
                let vuelta = hay_puestos.then(|| self.vuelta(t!("keys.yours"), cx));
                caja.children(vuelta)
                    .child(div().flex_none().px(px(20.)).pb(px(10.)).child(Input::new(&self.busca).prefix(
                        Icon::new(IconName::Search).size(px(15.)).text_color(cx.t().lana_tenue()),
                    )))
                    .children(dicho)
                    .child(lista(filas))
            }
            Sitio::Otro => {
                let (vuelta, a_mano) = (self.vuelta(t!("keys.all"), cx), self.a_mano(cx));
                caja.child(vuelta).child(div().id("a-mano").v_flex().min_h_0().overflow_y_scroll().child(a_mano))
            }
        }
    }
}
