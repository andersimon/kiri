//! Cómo se pintan las listas de modelos: cada renglón con el logo de quien lo hace, los nombres de los grupos con el
//! suyo y, si hay sitio, a la izquierda, las marcas para ver solo los modelos de una.

use gpui_kit::assets::IconName;
use gpui_kit::component::{Icon, StyledExt as _};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;
use rust_i18n::t;

use super::{Fila, Selector};
use crate::logos::Casa;
use crate::piezas::Pulsable as _;
use crate::tema::ConTintes as _;

/// Desde qué ancho libre caben las marcas a la izquierda, y lo que mide entonces la hoja.
pub(super) const CON_LADO: Pixels = px(640.);
pub(super) const ANCHO: Pixels = px(780.);
pub(super) const ALTO: Pixels = px(600.);
const LADO: f32 = 188.;

/// La ficha donde va el logo, lo que deja un renglón antes de ella y lo que la separa del nombre.
const FICHA: f32 = 30.;
const DENTRO: f32 = 8.;
const HUECO: f32 = 11.;
/// Dónde empieza el nombre de un renglón, desde el borde de la lista.
pub(super) const DONDE_VA_EL_NOMBRE: f32 = DENTRO + FICHA + HUECO;

/// Para que la lupa caiga en la columna de las fichas y lo escrito, en la de los nombres.
const LUPA: f32 = 15.;
pub(super) const ANTES_DE_LA_LUPA: f32 = 6. + DENTRO + (FICHA - LUPA) / 2.;
pub(super) const TRAS_LA_LUPA: f32 = 6. + DONDE_VA_EL_NOMBRE - ANTES_DE_LA_LUPA - LUPA;

/// El logo de quien hace el modelo o, en lo que no es un modelo, un icono: todo en una ficha igual, y así se alinea.
fn ficha(fila: &Fila, elegida: bool, cx: &App) -> Div {
    let t = cx.t();
    let dentro = match fila.casa {
        Some(casa) => casa.logo(16., t.de_marca(casa, t.lana())).into_any_element(),
        None => Icon::new(fila.renglon.icono).size(px(15.)).text_color(t.lana_tenue()).into_any_element(),
    };
    div()
        .flex()
        .flex_none()
        .items_center()
        .justify_center()
        .size(px(FICHA))
        .rounded(px(8.))
        .border_1()
        .border_color(if elegida { t.hebra_fuerte() } else { t.hebra() })
        .bg(t.hondo())
        .child(dentro)
}

/// El nombre arriba y lo que se cuenta debajo; a la derecha, cómo se paga y la marca del que se lleva.
pub(super) fn renglon(fila: &Fila, elegida: bool, cx: &App) -> Div {
    let t = cx.t();
    let lo_suyo = &fila.renglon;
    let texto = div()
        .v_flex()
        .flex_1()
        .min_w_0()
        .child(div().truncate().line_height(rems(1.35)).child(lo_suyo.con_sus_letras()))
        .when(!lo_suyo.detalle.is_empty(), |texto| {
            let detalle = div().truncate().text_size(rems(0.8)).line_height(rems(1.15)).text_color(t.lana_tenue());
            texto.child(detalle.child(lo_suyo.detalle.clone()))
        });
    let marca = || Icon::new(IconName::Check).size(rems(1.)).text_color(t.azul_letra());
    div()
        .h_flex()
        .flex_none()
        .gap(px(HUECO))
        .min_h(px(46.))
        .px(px(DENTRO))
        .py(px(5.))
        .rounded(px(8.))
        .when(elegida, |renglon| renglon.bg(t.pulsado()))
        .child(ficha(fila, elegida, cx))
        .child(texto)
        .when(!lo_suyo.valor.is_empty(), |renglon| {
            let valor = div().flex_none().text_size(rems(0.75)).text_color(t.lana_tenue());
            renglon.child(valor.child(lo_suyo.valor.clone()))
        })
        // Su sitio se guarda aunque no haya marca: así cómo se paga queda en columna.
        .child(div().flex().flex_none().w(rems(1.)).children((lo_suyo.marcado == Some(true)).then(marca)))
}

/// El nombre de un grupo, con su logo si es el de alguien.
pub(super) fn titulo(nombre: &str, brand: Option<&str>, cx: &App) -> Div {
    let t = cx.t();
    let casa = brand.and_then(Casa::de_nombre);
    div()
        .h_flex()
        .flex_none()
        .h(px(30.))
        .pt(px(6.))
        .px(px(DENTRO))
        .gap(px(7.))
        .text_xs()
        .font_medium()
        .text_color(t.lana_tenue())
        // Todos empiezan donde las fichas, lleven logo o no.
        .children(casa.map(|casa| casa.logo(13., t.de_marca(casa, t.lana_media()))))
        .child(div().min_w_0().truncate().child(SharedString::from(nombre.to_string())))
}

impl Selector {
    /// Las marcas a la izquierda y la lista a la derecha.
    pub(super) fn pinta_dos_partes(
        &self,
        quienes: &[(Casa, usize)],
        filas: AnyElement,
        cx: &mut Context<Self>,
    ) -> impl IntoElement + use<> {
        let hebra = cx.t().hebra();
        let cuantos = quienes.iter().map(|(_, cuantos)| cuantos).sum();
        // La de una marca que ya no tiene ninguno no se queda encendida.
        let puesta = self.solo.filter(|solo| quienes.iter().any(|(casa, _)| casa == solo));
        let mut marcas = vec![self.pinta_marca(None, cuantos, puesta.is_none(), cx)];
        marcas.extend(quienes.iter().map(|(casa, cuantos)| self.pinta_marca(Some(*casa), *cuantos, puesta == Some(*casa), cx)));
        let lado = div()
            .id("lado")
            .v_flex()
            .flex_none()
            .w(px(LADO))
            .min_h_0()
            .h_full()
            .gap(px(2.))
            .p(px(6.))
            .border_r_1()
            .border_color(hebra)
            .overflow_y_scroll()
            .track_scroll(&self.lado)
            .children(marcas);
        let lista = div().v_flex().flex_1().min_w_0().min_h_0().h_full().px(px(6.)).child(filas);
        // Llega hasta los bordes de la hoja, para que las rayas se junten.
        div().flex().flex_1().min_h_0().mx(px(-6.)).child(lado).child(lista)
    }

    /// Una de la izquierda. Sin marca, la de verlos todos.
    fn pinta_marca(&self, casa: Option<Casa>, cuantos: usize, puesta: bool, cx: &mut Context<Self>) -> AnyElement {
        let t = cx.t();
        let tinta = if puesta { t.lana() } else { t.lana_media() };
        let nombre: SharedString = match casa {
            None => t!("selector.all_brands").into(),
            Some(casa) => casa.nombre().map_or_else(|| t!("selector.other_brands").into(), SharedString::from),
        };
        let dibujo = match casa {
            Some(casa) => casa.logo(15., t.de_marca(casa, tinta)).into_any_element(),
            None => Icon::new(IconName::LayoutGrid).size(px(15.)).text_color(tinta).into_any_element(),
        };
        div()
            .id(SharedString::from(format!("marca-{casa:?}")))
            .pulsable(match casa {
                Some(_) => SharedString::from(t!("selector.only_brand", name = nombre).into_owned()),
                None => nombre.clone(),
            })
            .h_flex()
            .flex_none()
            .h(px(32.))
            .px(px(DENTRO))
            .gap(px(9.))
            .rounded(px(7.))
            .text_sm()
            .text_color(tinta)
            .cursor_pointer()
            .when(puesta, |marca| marca.bg(t.pulsado()))
            .when(!puesta, |marca| marca.hover(|marca| marca.bg(t.roce())))
            .child(div().flex().flex_none().justify_center().w(px(18.)).child(dibujo))
            .child(div().flex_1().min_w_0().truncate().child(nombre))
            .child(div().flex_none().text_xs().text_color(t.lana_tenue()).child(cuantos.to_string()))
            .on_click(cx.listener(move |este, _, window, cx| este.mira_solo(casa, window, cx)))
            .into_any_element()
    }
}
