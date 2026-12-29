//! Un texto en gris por delante del cursor: cómo sigue lo elegido, o lo que pide una orden.

use gpui_kit::component::StyledExt as _;
use gpui_kit::component::input::TextareaState;
use gpui_kit::*;

use crate::flotante::{LETRA_DEL_CUADRO, ancho_en_un_cuadro};
use crate::tema::ConTintes as _;

/// The least room worth drawing a long one in.
const MINIMO: Pixels = px(50.);

/// Va dentro de `deferred()`: así, al ponerlo, el cuadro ya sabe dónde tiene el cursor.
pub struct Gris {
    entrada: Entity<TextareaState>,
    texto: SharedString,
    /// The key that takes it, said quietly after it.
    key: Option<SharedString>,
    dentro: Option<(AnyElement, ContentMask<Pixels>)>,
}

impl Gris {
    pub fn nuevo(entrada: &Entity<TextareaState>, texto: SharedString) -> Self {
        Self { entrada: entrada.clone(), texto, key: None, dentro: None }
    }

    pub fn then_key(self, key: SharedString) -> Self {
        Self { key: Some(key), ..self }
    }

    /// Whether there is room to draw it after the cursor, as the box was last painted.
    pub fn fits(entrada: &Entity<TextareaState>, texto: &SharedString, window: &mut Window, cx: &App) -> bool {
        let sitio = entrada.read(cx).prepaint_caret_geometry();
        sitio.is_some_and(|sitio| {
            let queda = sitio.input_bounds().right() - sitio.cursor_bounds().left();
            queda >= ancho_en_un_cuadro(texto, window).min(MINIMO)
        })
    }
}

impl Element for Gris {
    type RequestLayoutState = ();
    type PrepaintState = ();

    fn id(&self) -> Option<ElementId> {
        None
    }

    fn source_location(&self) -> Option<&'static std::panic::Location<'static>> {
        None
    }

    fn request_layout(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        window: &mut Window,
        cx: &mut App,
    ) -> (LayoutId, ()) {
        let estilo = Style { position: Position::Absolute, ..Default::default() };
        (window.request_layout(estilo, [], cx), ())
    }

    fn prepaint(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        _: Bounds<Pixels>,
        _: &mut (),
        window: &mut Window,
        cx: &mut App,
    ) {
        let Some(sitio) = self.entrada.read(cx).prepaint_caret_geometry() else { return };
        let (cuadro, cursor, alto) = (sitio.input_bounds(), sitio.cursor_bounds(), sitio.line_height());
        // Donde irá de verdad, sin dejar sitio al cursor: así, al ponerlo, no se mueve ni un punto.
        let desde = point(cursor.left(), cursor.center().y + sitio.scroll_offset().y - alto / 2.);
        let queda = cuadro.right() - desde.x;
        // Al final de la línea, o cabe entero o se ve un buen trozo: unas letras sueltas no dicen nada.
        if queda < ancho_en_un_cuadro(&self.texto, window).min(MINIMO) {
            return;
        }
        let t = cx.t();
        let key = self.key.clone().map(|key| {
            let chip = div().flex_none().px(px(5.)).rounded(px(5.)).border_1().border_color(t.hebra());
            chip.text_xs().line_height(rems(1.1)).child(key)
        });
        let mut texto = div()
            .h_flex()
            .w(queda)
            .gap(px(8.))
            .text_size(LETRA_DEL_CUADRO)
            .line_height(alto)
            .text_color(t.lana_tenue())
            .child(div().min_w_0().truncate().child(self.texto.clone()))
            .children(key)
            .into_any_element();
        texto.layout_as_root(size(queda.into(), alto.into()), window, cx);
        // Si el cuadro corre por dentro, lo que se sale de él no se ve.
        let mascara = ContentMask { bounds: cuadro };
        window.with_content_mask(Some(mascara.clone()), |window| texto.prepaint_at(desde, window, cx));
        self.dentro = Some((texto, mascara));
    }

    fn paint(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        _: Bounds<Pixels>,
        _: &mut (),
        _: &mut (),
        window: &mut Window,
        cx: &mut App,
    ) {
        if let Some((texto, mascara)) = &mut self.dentro {
            window.with_content_mask(Some(mascara.clone()), |window| texto.paint(window, cx));
        }
    }
}
