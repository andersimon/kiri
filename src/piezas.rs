//! Piezas pequeñas que se repiten en varias pantallas.

use std::time::{SystemTime, UNIX_EPOCH};

use gpui_kit::component::button::{Button, ButtonCustomVariant, ButtonVariants as _};
use gpui_kit::assets::IconName;
use gpui_kit::component::{Disableable as _, Icon, Selectable as _, Sizable as _, StyledExt as _};
use gpui_kit::*;
use rust_i18n::t;

use crate::marcar::Marcado;
use crate::motor::herramienta::{Cambio, Signo};
use crate::tema::{ConTintes as _, FIJA, Tintes};

pub fn ahora() -> u64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |d| d.as_secs())
}

/// How long ago, in that language: "now", "5 min", "yesterday", "3 days".
pub fn hace_en(cuando: u64, locale: &str) -> String {
    hace_desde(cuando, ahora(), locale)
}

fn hace_desde(cuando: u64, ahora: u64, locale: &str) -> String {
    let segundos = ahora.saturating_sub(cuando);
    match segundos {
        0..=59 => t!("ago.now", locale = locale),
        60..=3_599 => t!("ago.minutes", locale = locale, count = segundos / 60),
        3_600..=86_399 => t!("ago.hours", locale = locale, count = segundos / 3_600),
        86_400..=172_799 => t!("ago.yesterday", locale = locale),
        _ => t!("ago.days", locale = locale, count = segundos / 86_400),
    }
    .into_owned()
}

/// How long ago, for the sentences that say it: the two that are told on their own, and the rest already in words.
#[derive(Debug, PartialEq)]
pub enum Rato {
    Now,
    Yesterday,
    Before(String),
}

pub fn rato(cuando: u64) -> Rato {
    let ahora = ahora();
    match ahora.saturating_sub(cuando) {
        0..=59 => Rato::Now,
        86_400..=172_799 => Rato::Yesterday,
        _ => Rato::Before(hace_desde(cuando, ahora, &crate::i18n::current())),
    }
}

pub fn duracion(segundos: u64) -> String {
    match segundos {
        0..=59 => format!("{segundos} s"),
        60..=3_599 => format!("{} min {:02} s", segundos / 60, segundos % 60),
        _ => format!("{} h {:02} min", segundos / 3_600, segundos / 60 % 60),
    }
}

/// Botón de solo icono, siempre con su nombre al pasar por encima.
pub fn boton(id: impl Into<ElementId>, icono: IconName, nombre: impl Into<SharedString>) -> Button {
    let nombre = nombre.into();
    Button::new(id)
        .ghost()
        .small()
        .icon(Icon::new(icono))
        .tooltip(nombre.clone())
        .accessibility_label(nombre)
}

/// Elegir una de unas pocas, todas a la vista.
pub fn segmentos(
    id: &'static str,
    cuales: Vec<(SharedString, bool)>,
    al_elegir: impl Fn(usize, &mut Window, &mut App) + Clone + 'static,
    cx: &App,
) -> Div {
    let t = cx.t();
    div()
        .h_flex()
        .flex_wrap()
        .flex_none()
        .p(px(2.))
        .gap(px(2.))
        .rounded(px(9.))
        .border_1()
        .border_color(t.line())
        .children(cuales.into_iter().enumerate().map(|(n, (nombre, aqui))| {
            let al_elegir = al_elegir.clone();
            Button::new((id, n))
                .ghost()
                .small()
                .selected(aqui)
                .label(nombre)
                .rounded(px(7.))
                .text_color(if aqui { t.ink() } else { t.ink_muted() })
                .on_click(move |_, window, cx| al_elegir(n, window, cx))
        }))
}

/// Una fila entera que se pulsa: se cuenta como botón, y con su nombre, a quien usa un lector de pantalla.
pub trait Pulsable: StatefulInteractiveElement {
    fn pulsable(self, nombre: impl Into<SharedString>) -> Self {
        self.role(Role::Button).aria_label(nombre)
    }
}

impl<T: StatefulInteractiveElement> Pulsable for T {}

/// The key action of a screen, such as starting or sending: coral while it can be pressed, and as any other main button
/// while it cannot.
pub fn key_action(boton: Button, can: bool, cx: &App) -> Button {
    if !can {
        return boton.primary().disabled(true);
    }
    let t = cx.t();
    let coral = ButtonCustomVariant::new(cx).foreground(t.on_accent()).hover(t.accent_hover()).active(t.accent_hover());
    // At rest the kit only tints a button of one's own: the fill is said apart.
    boton.custom(coral).bg(t.accent())
}

/// El botón de cuando alguien te está esperando. El azul macizo solo se usa para eso: el botón
/// principal de todo lo demás es `.primary()`, blanco sobre negro o negro sobre blanco.
pub fn de_azul(boton: Button) -> Button {
    boton.info()
}

/// Un texto pequeño y tenue.
pub fn nota(texto: impl Into<SharedString>, cx: &App) -> Div {
    div().text_xs().text_color(cx.t().ink_muted()).child(texto.into())
}

const TOPE_LINEAS: usize = 400;

/// Una línea de un cambio, con su signo delante.
pub fn linea_de_cambio(signo: Signo, linea: impl IntoElement, t: &Tintes) -> Div {
    let (marca, color_marca, letra) = match signo {
        Signo::Pone => ("+", t.moss(), t.ink()),
        Signo::Quita => ("−", t.terracotta(), t.ink_soft()),
        Signo::Igual => (" ", t.ink_muted(), t.ink_muted()),
        Signo::Salto => ("⋯", t.ink_muted(), t.ink_muted()),
    };
    let fila = div()
        .flex()
        .min_w_full()
        .h(rems(1.25))
        .px_3()
        .text_color(letra)
        .child(div().w(px(16.)).flex_none().text_color(color_marca).child(marca))
        .child(div().whitespace_nowrap().child(linea));
    match signo {
        Signo::Pone => fila.bg(t.moss().opacity(if t.oscuro { 0.15 } else { 0.14 })),
        Signo::Quita => fila.bg(t.removed_wash()),
        _ => fila,
    }
}

/// Las líneas que quita y pone un cambio. Se marcan y se copian sin su signo, para poder pegarlas como código.
pub fn lineas(cambio: &Cambio, marcado: &Marcado, cx: &App) -> Div {
    let t = cx.t();
    let sobran = cambio.lineas.len().saturating_sub(TOPE_LINEAS);
    let trozo = marcado.trozo(cambio.lineas.iter().map(|(_, linea)| linea.as_str()).collect::<Vec<_>>().join("\n"));
    let mut sigue = 0;
    div()
        .flex()
        .flex_col()
        .min_w_full()
        .py_1()
        .font_family(FIJA)
        .text_size(rems(0.8))
        .line_height(rems(1.25))
        .children(cambio.lineas.iter().take(TOPE_LINEAS).map(|(signo, linea)| {
            let desde = sigue;
            sigue += linea.len() + 1;
            linea_de_cambio(*signo, trozo.pinta(desde, linea.clone(), cx), &t)
        }))
        .children((sobran > 0).then(|| {
            let more = if sobran == 1 { t!("lines.more_one") } else { t!("lines.more", count = sobran) };
            div().px_3().py_1().text_color(t.ink_muted()).child(more)
        }))
}

pub fn cuenta(cambio: &Cambio, cx: &App) -> Div {
    cuantas(cambio.cuenta(), cx)
}

/// «+12 −3», cada uno de su color.
pub fn cuantas((pone, quita): (usize, usize), cx: &App) -> Div {
    let t = cx.t();
    div()
        .flex()
        .flex_none()
        .gap_1()
        .text_xs()
        .children((pone > 0).then(|| div().text_color(t.moss()).child(format!("+{pone}"))))
        .children((quita > 0).then(|| div().text_color(t.terracotta()).child(format!("−{quita}"))))
}

/// Una ruta corta: dentro del proyecto, sin lo de fuera.
pub fn ruta_corta(ruta: &str, proyecto: &std::path::Path) -> String {
    std::path::Path::new(ruta)
        .strip_prefix(proyecto)
        .map_or_else(|_| ruta.to_string(), |corta| corta.to_string_lossy().replace('\\', "/"))
}

/// Con los puntos de los miles. For the screens that are still in Spanish.
pub fn con_puntos(numero: u64) -> String {
    con_miles(numero, &crate::i18n::current())
}

/// The same, with the thousands mark of that language.
pub fn con_miles(numero: u64, locale: &str) -> String {
    let mark = t!("units.thousands", locale = locale);
    let cifras = numero.to_string();
    let mut dicho = String::new();
    for (ix, cifra) in cifras.chars().enumerate() {
        if ix > 0 && (cifras.len() - ix).is_multiple_of(3) {
            dicho.push_str(&mark);
        }
        dicho.push(cifra);
    }
    dicho
}

/// "3.5 GB", with the decimal mark of that language.
pub fn peso_en(ocupa: u64, locale: &str) -> String {
    let (cuanto, de) = match ocupa as f64 {
        muchos if muchos >= 1e9 => (muchos / 1e9, "GB"),
        otros if otros >= 1e6 => (otros / 1e6, "MB"),
        pocos => (pocos / 1e3, "KB"),
    };
    let decimales = usize::from(cuanto < 9.95);
    format!("{cuanto:.decimales$} {de}").replace('.', &t!("units.decimal", locale = locale))
}

pub fn nombre_de(proyecto: &std::path::Path) -> String {
    proyecto
        .file_name()
        .map_or_else(|| proyecto.display().to_string(), |nombre| nombre.to_string_lossy().into_owned())
}

#[cfg(test)]
mod pruebas {
    use super::{duracion, hace_desde, peso_en, ruta_corta};

    #[test]
    fn lo_que_ocupa_se_dice_corto() {
        let dichos = [3_500_000_000, 12_400_000_000, 48_000_000, 1_240_000, 900].map(|ocupa| peso_en(ocupa, "es"));
        assert_eq!(dichos, ["3,5 GB", "12 GB", "48 MB", "1,2 MB", "0,9 KB"]);
        assert_eq!(peso_en(3_500_000_000, "en"), "3.5 GB");
    }

    #[test]
    fn las_rutas_se_ensenan_desde_la_carpeta_y_con_la_barra_de_siempre() {
        let casa = std::path::Path::new(r"C:\casa\obrador");
        assert_eq!(ruta_corta(r"C:\casa\obrador\src\cuentas.js", casa), "src/cuentas.js");
        assert_eq!(ruta_corta(r"D:\otra\cosa.txt", casa), r"D:\otra\cosa.txt");
    }

    #[test]
    fn el_tiempo_se_dice_como_se_habla() {
        let ahora = 1_000_000;
        for (antes, dicho) in [(5, "ahora"), (300, "5 min"), (7_200, "2 h"), (90_000, "ayer"), (300_000, "3 días")] {
            assert_eq!(hace_desde(ahora - antes, ahora, "es"), dicho);
        }
        for (antes, said) in [(5, "now"), (300, "5 min"), (7_200, "2 h"), (90_000, "yesterday"), (300_000, "3 days")] {
            assert_eq!(hace_desde(ahora - antes, ahora, "en"), said);
        }
        assert_eq!(hace_desde(ahora + 50, ahora, "es"), "ahora");
        assert_eq!(duracion(75), "1 min 15 s");
    }
}
