//! The colors and the letters of kiri: the only place with colors. The brand book, `docs/brand/`, explains them.
//!
//! Three themes. Atlantic Night, the one kiri opens with, is a deep navy: coral for an AI at work, butter for what
//! waits for you, mint for what is added. Tetsu (dark) and Washi (light) are pigments of Japanese craft: blue iron to
//! work on, rice paper for the letters, burnt persimmon that points, aged brass that measures. In all three, rose is
//! only for what has failed. A color is asked for by what it means where it can be: `live`, `waits` and `good`. The one
//! exception is the logos of the brands, which keep their own color, muted: they only say whose each thing is.

use std::borrow::Cow;
use std::rc::Rc;

use gpui_kit::component::{Theme, ThemeConfig, ThemeMode};
use gpui_kit::*;
use rust_i18n::t;
use serde_json::json;

use crate::guardado::Tema;
use crate::logos::Casa;

pub const LETRA: &str = "Wix Madefor Text";
pub const FIJA: &str = "Cascadia Mono";

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Tintes {
    pub oscuro: bool,
    /// The work surface: the plates.
    pub base: u32,
    /// The chassis behind the plates (`chassis.rs`), and the side bar and title bar on it.
    pub chrome: u32,
    /// What is above: cards, menus.
    pub card: u32,
    /// Where one writes.
    pub well: u32,
    /// Under the mouse, and dialogs.
    pub raised: u32,
    /// What is chosen.
    pub selected: u32,
    /// The hairline that holds the structure, and how much of it covers: `ff` is all.
    pub line: u32,
    pub line_alpha: u8,
    /// The 1px of light on top of a plate, and how much of it covers.
    pub edge: u32,
    pub edge_alpha: u8,
    /// The edges of controls.
    pub line_strong: u32,
    /// What the chassis darkens to at the bottom, and the light on it from the top left.
    pub chassis_foot: u32,
    pub chassis_light: u32,
    /// The letters.
    pub ink: u32,
    /// What is filled with ink, under the mouse.
    pub ink_hover: u32,
    pub ink_soft: u32,
    /// Metadata that has to be read.
    pub ink_muted: u32,
    /// Only for what is not read, such as a scroll bar: as text it would not be legible.
    pub faint: u32,
    /// The accent: what fills a button, and its lettering.
    pub accent: u32,
    pub accent_hover: u32,
    pub on_accent: u32,
    /// The same accent, written.
    pub accent_ink: u32,
    /// Only if something has failed. Rose, so that it is not taken for the accent.
    pub error: u32,
    /// The second accent, brass or butter: how full, how fast, what waits.
    pub brass: u32,
    /// What a change adds and what it takes away.
    pub moss: u32,
    pub terracotta: u32,
    /// The ones programs ask for inside a terminal, and nobody else: green, yellow, mauve and turquoise.
    pub de_terminal: [u32; 4],
}

/// A color with each channel at so many hundredths of what it is.
const fn shade(color: u32, percent: u32) -> u32 {
    const fn channel(color: u32, shift: u32, percent: u32) -> u32 {
        let value = ((color >> shift) & 0xFF) * percent / 100;
        (if value > 0xFF { 0xFF } else { value }) << shift
    }
    channel(color, 16, percent) | channel(color, 8, percent) | channel(color, 0, percent)
}

/// A color so many hundredths of the way to white.
const fn whiter(color: u32, percent: u32) -> u32 {
    0xFFFFFF - shade(0xFFFFFF - color, 100 - percent)
}

/// The theme kiri opens with. `docs/brand/TOKENS.json` says the same of the three: a test compares them.
pub const ATLANTIC: Tintes = Tintes {
    oscuro: true,
    base: 0x191F33,
    chrome: 0x111524,
    card: 0x202842,
    well: 0x202842,
    raised: 0x28314F,
    selected: 0x2B3557,
    line: 0xFFFFFF,
    line_alpha: 0x0A,
    edge: 0xFFFFFF,
    edge_alpha: 0x14,
    line_strong: 0x4A5578,
    chassis_foot: 0x0D101C,
    chassis_light: 0x1E2744,
    ink: 0xF4F1EA,
    ink_hover: 0xDDD9D0,
    ink_soft: 0x9BA4BF,
    ink_muted: 0x929BB7,
    faint: 0x66709A,
    accent: 0xFF6B57,
    accent_hover: 0xFF8371,
    on_accent: 0x111524,
    accent_ink: 0xFF6B57,
    error: 0xF58BB0,
    brass: 0xFFD166,
    moss: 0x4ECDC4,
    terracotta: 0xF2A08C,
    de_terminal: [0x4ECDC4, 0xFFD166, 0xC3A6F5, 0x7CC4FA],
};

/// The other dark theme: blue iron.
pub const TETSU: Tintes = Tintes {
    oscuro: true,
    base: 0x12161A,
    chrome: 0x0D1013,
    card: 0x1A1719,
    well: 0x0D1013,
    raised: 0x221E21,
    selected: 0x1E2824,
    line: 0x272E2B,
    line_alpha: 0xFF,
    edge: 0xFFFFFF,
    edge_alpha: 0x0A,
    line_strong: 0x46514C,
    chassis_foot: shade(0x0D1013, 78),
    chassis_light: shade(0x0D1013, 180),
    ink: 0xEDE7DC,
    ink_hover: 0xD6CFC2,
    ink_soft: 0xA39E93,
    ink_muted: 0x918C82,
    faint: 0x66625B,
    accent: 0xE05D3A,
    accent_hover: 0xEA7352,
    on_accent: 0x0D1013,
    accent_ink: 0xE05D3A,
    error: 0xE27D88,
    brass: 0xD6A14E,
    moss: 0x8FAE7A,
    terracotta: 0xCF8468,
    de_terminal: [0x8FAE7A, 0xD6A14E, 0xB79CC4, 0x7FB3AE],
};

/// The light theme: washi paper.
pub const WASHI: Tintes = Tintes {
    oscuro: false,
    base: 0xEAE3D5,
    chrome: 0xE2DACA,
    card: 0xF1EBDF,
    well: 0xF4EFE4,
    raised: 0xDED5C3,
    selected: 0xD5D9C6,
    line: 0xCDC4B1,
    line_alpha: 0xFF,
    edge: 0xFFFFFF,
    edge_alpha: 0x80,
    line_strong: 0xA09680,
    chassis_foot: shade(0xE2DACA, 95),
    chassis_light: whiter(0xE2DACA, 60),
    ink: 0x1C1A17,
    ink_hover: 0x332F29,
    ink_soft: 0x48433B,
    ink_muted: 0x595349,
    faint: 0x8F8775,
    accent: 0xB8431F,
    accent_hover: 0xA2391A,
    on_accent: 0xF7F1E6,
    accent_ink: 0x9A3517,
    error: 0x9C1F33,
    brass: 0x734C0D,
    moss: 0x3D5C2B,
    terracotta: 0x8A3C24,
    de_terminal: [0x3D5C2B, 0x734C0D, 0x67467F, 0x1F5C64],
};

/// Lo más vivo que se pinta un logo (la saturación, de 0 a 1).
const SATURACION: f32 = 0.6;
/// Lo que un logo tiene que destacar, como poco, de lo que tiene detrás.
const SE_VE: f64 = 3.;

/// El color de cada marca, tal como viene en `@lobehub/icons` 6.21.0: su `COLOR_PRIMARY` y, en las de Google y
/// Hugging Face, que ahí pone blanco, el de su dibujo en color. Las que son negras o blancas no tienen, y Together
/// tampoco: la suya son varios colores.
fn de_la_marca(casa: Casa) -> Option<u32> {
    Some(match casa {
        Casa::Anthropic => 0xD97757,
        Casa::Google => 0x3186FF,
        Casa::DeepSeek => 0x4D6BFE,
        Casa::Alibaba => 0x082DFF,
        Casa::Mistral => 0xFA520F,
        Casa::Meta => 0x1D65C1,
        Casa::MiniMax => 0xF23F5D,
        Casa::Nvidia => 0x74B71B,
        Casa::Microsoft => 0x00A4EF,
        Casa::Cohere => 0x39594D,
        Casa::Perplexity => 0x22B8CD,
        Casa::Amazon => 0x222F3E,
        Casa::ByteDance => 0x325AB4,
        Casa::Tencent => 0x0052D9,
        Casa::Baidu => 0x2932E1,
        Casa::OpenRouter => 0xC8FF00,
        Casa::Groq => 0xF55036,
        Casa::Cerebras => 0xF15A29,
        Casa::HuggingFace => 0xFFD21E,
        Casa::Fireworks => 0x5019C5,
        Casa::LmStudio => 0x4338CA,
        Casa::OpenAi
        | Casa::Xai
        | Casa::Moonshot
        | Casa::Zai
        | Casa::Xiaomi
        | Casa::StepFun
        | Casa::Nous
        | Casa::GitHub
        | Casa::OpenCode
        | Casa::Ollama
        | Casa::Together
        | Casa::Vercel
        | Casa::Otra => return None,
    })
}

/// Cuánta luz da un color, como la miden las pautas de accesibilidad.
fn luz(color: u32) -> f64 {
    let canal = |c: u32| {
        let c = f64::from(c & 0xFF) / 255.;
        if c <= 0.04045 { c / 12.92 } else { ((c + 0.055) / 1.055).powf(2.4) }
    };
    0.2126 * canal(color >> 16) + 0.7152 * canal(color >> 8) + 0.0722 * canal(color)
}

fn contraste(a: u32, b: u32) -> f64 {
    let (a, b) = (luz(a).max(luz(b)), luz(a).min(luz(b)));
    (a + 0.05) / (b + 0.05)
}

/// El color de una marca, apagado para pintarlo encima de esos fondos, que son todos oscuros o todos claros: con menos
/// saturación y con la luz que haga falta para que se vea en todos.
fn apagado(marca: u32, fondos: &[u32]) -> u32 {
    let mut color: Hsla = rgb(marca).into();
    color.s = color.s.min(SATURACION);
    let fondo_oscuro = fondos.iter().all(|fondo| luz(*fondo) < 0.18);
    let (desde, hasta, paso) = if fondo_oscuro { (0.56, 0.70, 0.01) } else { (0.34, 0.50, -0.01) };
    color.l = color.l.clamp(desde, hasta);
    loop {
        let pintado = Rgba::from(color);
        let canal = |c: f32| (c * 255.).round() as u32;
        let pintado = (canal(pintado.r) << 16) | (canal(pintado.g) << 8) | canal(pintado.b);
        let se_ve = fondos.iter().all(|fondo| contraste(pintado, *fondo) >= SE_VE);
        if se_ve || color.l <= 0. || color.l >= 1. {
            return pintado;
        }
        color.l = (color.l + paso).clamp(0., 1.);
    }
}

impl Global for Tintes {}

impl Tintes {
    pub fn de(tema: Tema, sistema_oscuro: bool) -> Self {
        match tema {
            Tema::Atlantic => ATLANTIC,
            Tema::Negro => TETSU,
            Tema::Blanco => WASHI,
            Tema::Sistema if sistema_oscuro => ATLANTIC,
            Tema::Sistema => WASHI,
        }
    }

    /// El color del logo de una marca. Las que son negras o blancas van con `neutro`, el del texto de al lado.
    pub fn de_marca(&self, casa: Casa, neutro: Hsla) -> Hsla {
        de_la_marca(casa).map_or(neutro, |marca| rgb(apagado(marca, &self.fondos())).into())
    }

    /// Lo mismo en un botón macizo, que va relleno de lana: claro donde todo lo demás es oscuro, y al revés.
    pub fn de_marca_en_macizo(&self, casa: Casa, neutro: Hsla) -> Hsla {
        de_la_marca(casa).map_or(neutro, |marca| rgb(apagado(marca, &self.macizos())).into())
    }

    /// Todo lo que puede tener detrás un logo.
    fn fondos(&self) -> [u32; 6] {
        [self.base, self.chrome, self.card, self.well, self.raised, self.selected]
    }

    /// Lo mismo en un botón macizo: quieto, con el ratón encima y apretado.
    fn macizos(&self) -> [u32; 3] {
        [self.ink, self.ink_hover, self.ink_soft]
    }
}

/// How much terracotta there is behind a removed line: enough to tell it, little enough to read it.
const REMOVED_WASH: f32 = 0.13;

macro_rules! tintes {
    ($($nombre:ident),*) => {
        /// Atajo para pintar: `cx.t().ink()`.
        #[allow(dead_code)]
        impl Tintes {
            $(pub fn $nombre(&self) -> Hsla {
                rgb(self.$nombre).into()
            })*
        }
    };
}
tintes!(
    base, chrome, card, well, raised, selected, line_strong, chassis_foot, chassis_light, ink, ink_soft, ink_muted, faint,
    accent, accent_hover, on_accent, accent_ink, error, brass, moss, terracotta
);

/// A color that lets what is behind it through, unless `alpha` is `ff`.
fn see_through(color: u32, alpha: u8) -> Hsla {
    rgba((color << 8) | u32::from(alpha)).into()
}

impl Tintes {
    pub fn line(&self) -> Hsla {
        see_through(self.line, self.line_alpha)
    }

    pub fn edge(&self) -> Hsla {
        see_through(self.edge, self.edge_alpha)
    }

    /// For the few thin things that are filled and have to be seen, where a hairline lets too much through.
    pub fn line_fill(&self) -> Hsla {
        if self.line_alpha == 0xFF { self.line() } else { self.selected() }
    }
}

/// What a color means, in every theme.
impl Tintes {
    /// An AI is at work.
    pub fn live(&self) -> Hsla {
        self.accent()
    }

    /// It waits for you.
    pub fn waits(&self) -> Hsla {
        self.brass()
    }

    /// Butter under the mouse: away from the lettering on it, so that it reads no worse.
    fn waits_hover(&self) -> u32 {
        if self.oscuro { whiter(self.brass, 25) } else { shade(self.brass, 85) }
    }

    /// What is added, and what goes well.
    pub fn good(&self) -> Hsla {
        self.moss()
    }
}

/// Behind a line that a change takes away.
impl Tintes {
    pub fn removed_wash(&self) -> Hsla {
        self.terracotta().opacity(REMOVED_WASH)
    }
}

/// The image viewer's: dark in both themes, with light words on it.
impl Tintes {
    pub fn veil(&self) -> Hsla {
        Hsla::from(rgb(TETSU.chrome)).opacity(0.95)
    }

    pub fn on_veil(&self) -> Hsla {
        rgb(TETSU.ink).into()
    }

    pub fn on_veil_faint(&self) -> Hsla {
        rgb(TETSU.ink_soft).into()
    }
}

pub trait ConTintes {
    fn t(&self) -> Tintes;
}

impl ConTintes for App {
    fn t(&self) -> Tintes {
        *self.global::<Tintes>()
    }
}

pub fn letras(cx: &App) {
    let archivos: Vec<Cow<'static, [u8]>> = [
        include_bytes!("../recursos/letras/WixMadeforText-normal-400.ttf").as_slice(),
        include_bytes!("../recursos/letras/WixMadeforText-normal-500.ttf"),
        include_bytes!("../recursos/letras/WixMadeforText-normal-600.ttf"),
        include_bytes!("../recursos/letras/WixMadeforText-normal-700.ttf"),
        include_bytes!("../recursos/letras/WixMadeforText-italic-400.ttf"),
        include_bytes!("../recursos/letras/CascadiaMono-normal-400.ttf"),
        include_bytes!("../recursos/letras/CascadiaMono-normal-600.ttf"),
        include_bytes!("../recursos/letras/CascadiaMono-normal-700.ttf"),
        include_bytes!("../recursos/letras/CascadiaMono-italic-400.ttf"),
    ]
    .into_iter()
    .map(Cow::Borrowed)
    .collect();
    if let Err(error) = cx.text_system().add_fonts(archivos) {
        eprintln!("{}", t!("look.fonts_failed", error = error));
    }
}

/// Pone los tintes en toda la app: en lo nuestro y en las piezas del kit.
pub fn pon(tintes: Tintes, letra: f32, cx: &mut App) {
    cx.set_global(tintes);
    let modo = if tintes.oscuro { ThemeMode::Dark } else { ThemeMode::Light };
    match serde_json::from_value::<ThemeConfig>(configuracion(&tintes, letra)) {
        Ok(configuracion) => {
            let configuracion = Rc::new(configuracion);
            Theme::update(cx, |tema| {
                if tintes.oscuro {
                    tema.dark_theme = configuracion.clone();
                } else {
                    tema.light_theme = configuracion.clone();
                }
            });
            Theme::change(modo, None, cx);
        }
        Err(error) => eprintln!("{}", t!("look.theme_broken", error = error)),
    }
    cx.refresh_windows();
}

fn hex(color: u32) -> String {
    format!("#{color:06X}")
}

/// El mismo color, dejando ver lo de detrás.
fn velo(color: u32, opacidad: u8) -> String {
    format!("#{color:06X}{opacidad:02X}")
}

fn configuracion(t: &Tintes, letra: f32) -> serde_json::Value {
    let codigo = |color: u32| json!({"color": hex(color)});
    json!({
        "name": if t.oscuro { "Tetsu" } else { "Washi" },
        "mode": if t.oscuro { "dark" } else { "light" },
        "font.size": letra,
        "font.family": LETRA,
        "mono_font.family": FIJA,
        "mono_font.size": letra - 1.5,
        "radius": 7,
        "radius.lg": 11,
        "shadow": false,
        "colors": {
            "background": hex(t.base),
            "foreground": hex(t.ink),
            "border": velo(t.line, t.line_alpha),
            // Where the hairline lets through, a field would have no edge.
            "input.border": hex(if t.line_alpha == 0xFF { t.line } else { t.line_strong }),
            "ring": hex(t.ink_soft),
            "caret": hex(t.accent_ink),
            "selection.background": velo(t.accent_ink, 0x55),
            "accent.background": hex(t.selected),
            "accent.foreground": hex(t.ink),
            "muted.background": hex(t.card),
            "muted.foreground": hex(t.ink_muted),
            "primary.background": hex(t.ink),
            "primary.hover.background": hex(t.ink_hover),
            "primary.active.background": hex(t.ink_soft),
            "primary.foreground": hex(t.base),
            "secondary.background": hex(t.card),
            "secondary.hover.background": hex(t.raised),
            "secondary.active.background": hex(t.selected),
            "secondary.foreground": hex(t.ink),
            "popover.background": hex(t.card),
            "popover.foreground": hex(t.ink),
            "sidebar.background": hex(t.chrome),
            "sidebar.foreground": hex(t.ink),
            "sidebar.border": velo(t.line, t.line_alpha),
            "sidebar.accent.background": hex(t.raised),
            "sidebar.accent.foreground": hex(t.ink),
            "title_bar.background": hex(t.chrome),
            "title_bar.border": hex(t.chrome),
            "list.background": hex(t.base),
            "list.hover.background": hex(t.raised),
            "list.active.background": hex(t.selected),
            "list.active.border": hex(t.selected),
            "link": hex(t.accent_ink),
            "link.hover": hex(t.accent_ink),
            "link.active": hex(t.accent_ink),
            "danger.background": hex(t.error),
            "danger.hover.background": hex(t.error),
            "danger.active.background": hex(t.error),
            "danger.foreground": hex(t.chrome),
            "success.background": hex(t.ink),
            "success.foreground": hex(t.chrome),
            "warning.background": hex(t.ink),
            "warning.foreground": hex(t.base),
            "info.background": hex(t.accent_ink),
            "info.foreground": hex(t.base),
            // The button that waits for the person (`piezas::de_azul`): butter, with the lettering of the accent's.
            "button.info.background": hex(t.brass),
            "button.info.hover.background": hex(t.waits_hover()),
            "button.info.active.background": hex(t.waits_hover()),
            "button.info.foreground": hex(t.on_accent),
            "scrollbar.background": velo(t.base, 0),
            "scrollbar.thumb.background": velo(t.faint, 0x88),
            "scrollbar.thumb.hover.background": hex(t.faint),
            "skeleton.background": hex(t.raised),
            "drag.border": hex(t.ink_soft),
            "drop_target.background": velo(t.ink, 0x18),
            "overlay": velo(TETSU.chrome, if t.oscuro { 0x99 } else { 0x55 }),
            "tab_bar.background": hex(t.chrome),
            "window.border": velo(t.line, t.line_alpha),
            "base.red": hex(t.error),
            "base.green": hex(t.de_terminal[0]),
            "base.blue": hex(t.accent_ink),
            "base.yellow": hex(t.de_terminal[1]),
            "base.magenta": hex(t.de_terminal[2]),
            "base.cyan": hex(t.de_terminal[3]),
        },
        "highlight": {
            "editor.background": hex(t.base),
            "editor.foreground": hex(t.ink),
            // Como `roce`, pero deja ver lo de debajo: la línea del cursor puede estar encendida.
            "editor.active_line.background": velo(t.ink, if t.oscuro { 0x18 } else { 0x0D }),
            "editor.line_number": hex(t.ink_muted),
            "editor.active_line_number": hex(t.ink),
            "editor.invisible": hex(t.faint),
            "error": hex(t.error), "warning": hex(t.ink_soft), "info": hex(t.accent_ink),
            "hint": hex(t.accent_ink), "success": hex(t.ink), "created": hex(t.moss),
            "deleted": hex(t.terracotta), "modified": hex(t.brass),
            "syntax": {
                "attribute": codigo(t.ink_soft),
                "boolean": codigo(t.brass),
                "comment": {"color": hex(t.ink_muted), "font_style": "italic"},
                "comment.doc": {"color": hex(t.ink_muted), "font_style": "italic"},
                "constant": codigo(t.brass),
                "constructor": codigo(t.ink),
                "function": {"color": hex(t.ink), "font_weight": 600},
                "keyword": codigo(t.accent_ink),
                "link_text": codigo(t.accent_ink),
                "link_uri": codigo(t.accent_ink),
                "number": codigo(t.brass),
                "property": codigo(t.ink),
                "string": codigo(t.moss),
                "string.escape": codigo(t.brass),
                "string.regex": codigo(t.brass),
                "string.special": codigo(t.brass),
                "tag": codigo(t.accent_ink),
                "text.literal": codigo(t.moss),
                "title": {"color": hex(t.ink), "font_weight": 600},
                "type": codigo(t.ink),
                "variable.special": codigo(t.accent_ink),
            },
        },
    })
}

#[cfg(test)]
mod pruebas {
    use gpui_kit::{Hsla, Rgba, rgb};

    use super::{ATLANTIC, WASHI, TETSU, SATURACION, ThemeConfig, apagado, configuracion, contraste, de_la_marca};
    use crate::logos::{Casa, TODAS};

    #[test]
    fn todo_lo_que_se_lee_se_lee_bien() {
        for (tema, t) in [("Atlantic", ATLANTIC), ("Tetsu", TETSU), ("Washi", WASHI)] {
            let fondos = [
                ("paño", t.base), ("orillo", t.chrome), ("realce", t.card), ("hondo", t.well),
                ("roce", t.raised),
            ];
            let mut letras = vec![
                ("lana", t.ink), ("media", t.ink_soft), ("tenue", t.ink_muted),
                ("accent", t.accent_ink), ("error", t.error), ("brass", t.brass),
                ("moss", t.moss), ("terracotta", t.terracotta),
            ];
            letras.extend(t.de_terminal.iter().map(|h| ("de terminal", *h)));
            for (fondo, f) in fondos {
                for (letra, l) in &letras {
                    let c = contraste(*l, f);
                    assert!(c >= 4.5, "{tema}: {letra} {l:06X} sobre {fondo}: {c:.2}");
                }
            }
            for (letra, l) in [("lana", t.ink), ("media", t.ink_soft)] {
                let c = contraste(l, t.selected);
                assert!(c >= 4.5, "{tema}: {letra} sobre lo elegido: {c:.2}");
            }
            // What the header of a plate writes in color, asked as it asks for it.
            for (said, color) in [("working", t.accent_ink()), ("waiting", t.waits()), ("cached", t.good())] {
                let color = Rgba::from(color);
                let part = |part: f32| (part * 255.).round() as u32;
                let letters = (part(color.r) << 16) | (part(color.g) << 8) | part(color.b);
                let c = contraste(letters, t.base);
                assert!(c >= 4.5, "{tema}: {said} on a plate: {c:.2}");
            }
            for boton in [t.accent, t.accent_hover, t.brass, t.waits_hover()] {
                assert!(contraste(t.on_accent, boton) >= 4.5, "{tema}: la letra del botón");
            }
        }
    }

    #[test]
    fn los_logos_de_las_marcas_se_ven_y_no_chillan() {
        for (tema, t) in [("Atlantic", ATLANTIC), ("Tetsu", TETSU), ("Washi", WASHI)] {
            for (casa, marca) in TODAS.into_iter().filter_map(|casa| Some((casa, de_la_marca(casa)?))) {
                for fondos in [&t.fondos()[..], &t.macizos()[..]] {
                    let pintado = apagado(marca, fondos);
                    for fondo in fondos {
                        let c = contraste(pintado, *fondo);
                        assert!(c >= 3., "{tema}: {casa:?} {pintado:06X} sobre {fondo:06X}: {c:.2}");
                    }
                    // Al pasarlo a tres bytes, la saturación puede moverse una pizca.
                    let s = Hsla::from(rgb(pintado)).s;
                    assert!(s <= SATURACION + 0.01, "{tema}: {casa:?} {pintado:06X} chilla: {s:.3}");
                }
            }
        }
    }

    #[test]
    fn las_marcas_en_blanco_y_negro_van_del_color_del_texto() {
        let neutras = [
            Casa::OpenAi, Casa::Xai, Casa::Moonshot, Casa::Zai, Casa::Xiaomi, Casa::StepFun, Casa::Nous, Casa::GitHub,
            Casa::OpenCode, Casa::Ollama, Casa::Together, Casa::Vercel, Casa::Otra,
        ];
        for t in [TETSU, WASHI] {
            for casa in TODAS {
                let neutro = t.ink_soft();
                let (suelto, en_macizo) = (t.de_marca(casa, neutro), t.de_marca_en_macizo(casa, neutro));
                assert_eq!((suelto == neutro, en_macizo == neutro), (neutras.contains(&casa), neutras.contains(&casa)), "{casa:?}");
            }
        }
    }

    #[test]
    fn el_kit_entiende_los_dos_temas() {
        for t in [ATLANTIC, TETSU, WASHI] {
            serde_json::from_value::<ThemeConfig>(configuracion(&t, 15.)).unwrap();
        }
    }

    /// What a change takes away is still read, sign and letters, over its wash.
    #[test]
    fn removed_lines_can_be_read() {
        for t in [ATLANTIC, TETSU, WASHI] {
            let mixes = |shift: u32| {
                let part = |color: u32| ((color >> shift) & 0xFF) as f32;
                ((part(t.well) * (1. - super::REMOVED_WASH) + part(t.terracotta) * super::REMOVED_WASH) as u32) << shift
            };
            let behind = mixes(16) | mixes(8) | mixes(0);
            for (what, letter) in [("sign", t.terracotta), ("letters", t.ink_soft)] {
                let c = contraste(letter, behind);
                assert!(c >= 4.5, "{what}: {c:.2} on #{behind:06X}");
            }
        }
    }

    /// The brand book is made from `docs/brand/TOKENS.json`: a color changed here and not there would be a lie.
    #[test]
    fn the_brand_book_says_the_same_colors() {
        let book: serde_json::Value = serde_json::from_str(include_str!("../docs/brand/TOKENS.json")).unwrap();
        for (theme, t) in [("atlantic", ATLANTIC), ("tetsu", TETSU), ("washi", WASHI)] {
            let written = |color: u32, alpha: u8| match alpha {
                0xFF => format!("#{color:06X}"),
                _ => format!("#{color:06X}{alpha:02X}"),
            };
            let ours = [
                ("base", t.base), ("chrome", t.chrome), ("card", t.card), ("well", t.well), ("raised", t.raised),
                ("selected", t.selected), ("line_strong", t.line_strong), ("chassis_foot", t.chassis_foot),
                ("chassis_light", t.chassis_light), ("ink", t.ink),
                ("ink_hover", t.ink_hover), ("ink_soft", t.ink_soft), ("ink_muted", t.ink_muted), ("faint", t.faint),
                ("accent", t.accent), ("accent_hover", t.accent_hover), ("on_accent", t.on_accent),
                ("accent_ink", t.accent_ink), ("error", t.error), ("brass", t.brass), ("moss", t.moss),
                ("terracotta", t.terracotta),
            ];
            let theirs = book["color"][theme].as_object().unwrap();
            let see_through = [("line", t.line, t.line_alpha), ("edge", t.edge, t.edge_alpha)];
            assert_eq!(theirs.len(), ours.len() + see_through.len(), "{theme}");
            let all = ours.into_iter().map(|(name, color)| (name, color, 0xFF)).chain(see_through);
            for (name, color, alpha) in all {
                assert_eq!(theirs[name]["$value"], written(color, alpha), "{theme}: {name}");
            }
        }
    }
}
