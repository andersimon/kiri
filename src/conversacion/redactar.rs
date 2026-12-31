//! El pie de la conversación: lo que haya que decir, lo que espera turno, el sitio de la hebra y el cuadro de
//! escribir.

use std::borrow::Cow;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Instant;

use base64::Engine as _;
use gpui_kit::component::button::{Button, ButtonVariants as _};
use gpui_kit::component::input::{
    Enter, Escape, IndentInline, InlineTokenClickEvent, MoveDown, MoveToNextWord, MoveUp, Paste, Textarea, TextareaState,
};
use gpui_kit::component::tooltip::Tooltip;
use gpui_kit::assets::IconName;
use gpui_kit::component::{Disableable as _, Icon, Sizable as _, StyledExt as _};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;
use rust_i18n::t;

use super::piezas::ANCHO;
use super::suggestion;
use super::twice::{self, Target};
use super::{AvisoHilo, Conversacion, Hoja, Recado};
use crate::ayuda::Ayuda;
use crate::charla::Pieza;
use crate::claves::Claves;
use crate::copias::Copias;
use crate::efectos::{self, FRANJA, FRANJA_BAJA, Viva};
use crate::flotante::ancho_en_un_cuadro;
use crate::hilo::Estado;
use crate::ias::{Habla, Ia};
use crate::esquema::CONTEXTO as EN_EL_ESQUEMA;
use crate::listas::Listas;
use crate::marcar::CONTEXTO;
use crate::motor::{ClasePermiso, Imagen, ONLY_IF_RISKY, VACIA, lee_a_mitad};
use crate::piezas::{boton, duracion};
use crate::sugerencias::ahead::{first_word, to_walk};
use crate::sugerencias::{Gris, named, nombrado, typed};
use crate::tema::ConTintes as _;
use crate::viewer::{Shown, Source, openable};

/// Cómo lo llama Claude Code, su nombre, lo que explica y su dibujo. El nombre y lo que explica son claves de `locales/`.
pub type Modo = (&'static str, &'static str, &'static str, IconName);

pub use crate::motor::SIN_PREGUNTAR;

const PREGUNTA_ANTES: Modo = ("default", "mode.ask.name", "mode.ask.detail", IconName::Hand);
const EDITS: Modo = ("acceptEdits", "mode.edits.name", "mode.edits.detail", IconName::PencilLine);
const RISKY: Modo = (ONLY_IF_RISKY, "mode.risky.name", "mode.risky.detail", IconName::ShieldCheck);
const PLAN: Modo = ("plan", "mode.plan.name", "mode.plan.detail", IconName::Map);
const NO_PREGUNTA: Modo = (SIN_PREGUNTAR, "mode.never.name", "mode.never.detail", IconName::ShieldOff);

/// Cuánta mano se le da. Las palabras son las de Claude Code; Codex las traduce a las suyas.
const MODOS: [Modo; 4] = [PREGUNTA_ANTES, EDITS, PLAN, NO_PREGUNTA];
/// Claude has one more, which the others can't follow.
const CLAUDES: [Modo; 5] = [PREGUNTA_ANTES, EDITS, RISKY, PLAN, NO_PREGUNTA];
/// De las demás no se sabe si entienden esas palabras. Lo que sí se puede es contestarles que sí a todo.
const SI_PREGUNTA_O_NO: [Modo; 2] = [PREGUNTA_ANTES, NO_PREGUNTA];

/// Entre cuáles se elige con esa IA.
pub fn modos(ia: Ia) -> &'static [Modo] {
    match ia.ficha().habla {
        Habla::Claude => &CLAUDES,
        Habla::Codex => &MODOS,
        // Habla la lengua común, y además tiene los mismos modos con casi los mismos nombres.
        Habla::Comun(_) if ia == Ia::Antigravity => &MODOS,
        Habla::Comun(_) => &SI_PREGUNTA_O_NO,
        Habla::SoloTerminal => &[],
    }
}

/// Si a esa IA se le dice en qué modo va. A las que no, solo les contesta Lup a los permisos.
pub fn se_le_dice_el_modo(ia: Ia) -> bool {
    modos(ia).len() > SI_PREGUNTA_O_NO.len()
}

/// Con varias a la vez, los de la que más tenga.
pub fn modos_de(ias: &[Ia]) -> &'static [Modo] {
    ias.iter().map(|ia| modos(*ia)).max_by_key(|modos| modos.len()).unwrap_or_default()
}

pub fn modo_con(valor: &str) -> &'static Modo {
    CLAUDES.iter().find(|modo| modo.0 == valor).unwrap_or(&CLAUDES[0])
}

/// El que de verdad tendrá esa IA si se elige este: si no lo entiende, pregunta antes.
pub fn modo_para(ia: Ia, valor: &str) -> &'static str {
    modos(ia).iter().find(|modo| modo.0 == valor).unwrap_or(&PREGUNTA_ANTES).0
}

/// El botón que dice cuánta mano se le da. `abierta`, si ya cuelga de él la lista para cambiarla.
pub fn boton_de_modo(valor: &str, abierta: bool) -> Button {
    let (_, nombre, _, icono) = *modo_con(valor);
    Button::new("modo")
        .ghost()
        .small()
        .icon(Icon::new(icono))
        .label(t!(nombre))
        .aria_expanded(abierta)
        .when(!abierta, |boton| boton.tooltip(t!("mode.how_much")))
}

/// Donde van los botones de la izquierda de un cuadro de escribir. En una columna estrecha se recortan estos, y no los
/// de la derecha. Lo que se sale por los bordes es para el aro del teclado, que va por fuera de cada botón.
pub fn a_la_izquierda() -> Div {
    const ARO: Pixels = px(3.);
    div().h_flex().flex_1().min_w_0().overflow_x_hidden().gap_1().pl(ARO).py(ARO).ml(-ARO).my(-ARO)
}

#[derive(Clone)]
pub struct Adjunto(pub Arc<Image>);

impl Adjunto {
    /// Una imagen del portapapeles. Las que ninguna IA lee se pasan a PNG.
    pub fn de_imagen(imagen: &Image) -> Option<Self> {
        let vale = matches!(
            imagen.format,
            ImageFormat::Png | ImageFormat::Jpeg | ImageFormat::Webp | ImageFormat::Gif
        );
        if vale {
            return Some(Self(Arc::new(imagen.clone())));
        }
        let mut png = std::io::Cursor::new(Vec::new());
        image::load_from_memory(&imagen.bytes).ok()?.write_to(&mut png, image::ImageFormat::Png).ok()?;
        Some(Self(Arc::new(Image::from_bytes(ImageFormat::Png, png.into_inner()))))
    }

    pub fn de_archivo(ruta: &Path) -> Option<Self> {
        let formato = match ruta.extension()?.to_str()?.to_lowercase().as_str() {
            "png" => ImageFormat::Png,
            "jpg" | "jpeg" => ImageFormat::Jpeg,
            "webp" => ImageFormat::Webp,
            "gif" => ImageFormat::Gif,
            "bmp" => ImageFormat::Bmp,
            _ => return None,
        };
        Self::de_imagen(&Image::from_bytes(formato, std::fs::read(ruta).ok()?))
    }

    /// Lo que haya de imágenes en el portapapeles, copiadas o como archivos.
    pub fn del_portapapeles(cosa: &ClipboardItem) -> Vec<Self> {
        cosa.entries()
            .iter()
            .flat_map(|entrada| match entrada {
                ClipboardEntry::Image(imagen) => Self::de_imagen(imagen).into_iter().collect(),
                ClipboardEntry::ExternalPaths(rutas) => {
                    rutas.paths().iter().filter_map(|ruta| Self::de_archivo(ruta)).collect::<Vec<_>>()
                }
                ClipboardEntry::String(_) => vec![],
            })
            .collect()
    }

    pub fn para_mandar(&self) -> Imagen {
        Imagen {
            tipo: self.0.format.mime_type().into(),
            base64: base64::engine::general_purpose::STANDARD.encode(&self.0.bytes),
        }
    }

    /// The small one of the box: a click opens it large, and the X in its corner takes it out.
    pub fn miniatura(
        &self,
        ix: usize,
        open: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static,
        remove: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static,
        cx: &App,
    ) -> Div {
        let name = t!("chat.one_image");
        let small = openable(("adjunto", ix), &name, cx)
            .size(px(52.))
            .overflow_hidden()
            .child(img(self.0.clone()).size_full().object_fit(ObjectFit::Cover))
            .on_click(open);
        let cross = Button::new(("remove-image", ix))
            .xsmall()
            .icon(Icon::new(IconName::X))
            .tooltip(t!("viewer.remove"))
            .accessibility_label(t!("viewer.remove"))
            .on_click(remove);
        // Without it, a press on the X is also one on the small one under it, which opens what is left.
        let cross = div().absolute().top_0().right_0().occlude().child(cross);
        div().relative().flex_none().pt_1().pr_1().child(small).child(cross)
    }

    /// Those of a box, to be gone through in the viewer.
    pub fn shown(all: &[Self]) -> Vec<Shown> {
        let name = SharedString::from(t!("chat.one_image"));
        all.iter().map(|one| Shown { name: name.clone(), from: Source::Memory(one.0.clone()), small: None }).collect()
    }
}

/// Pone en un cuadro lo que se dejó a medio escribir, con el cursor detrás. No cuenta como escribir: por eso no se
/// despierta a ninguna IA.
pub fn recupera(borrador: &str, entrada: &Entity<TextareaState>, window: &mut Window, cx: &mut App) {
    if !borrador.is_empty() {
        entrada.update(cx, |entrada, cx| {
            entrada.set_value(borrador.to_string(), window, cx);
            entrada.set_selected_range(borrador.len()..borrador.len(), cx);
        });
    }
}

/// Puts a text where all of the box was, with the cursor behind it, so that Ctrl Z brings back what there was.
pub fn replace_box(text: &str, entrada: &Entity<TextareaState>, window: &mut Window, cx: &mut App) {
    entrada.update(cx, |entrada, cx| {
        entrada.replace_all(text.to_string(), window, cx);
        entrada.set_selected_range(text.len()..text.len(), cx);
    });
}

/// En un solo texto: lo que aún no ha leído y, detrás, lo del cuadro.
pub(super) fn sin_mandar<'a>(sin_leer: impl Iterator<Item = &'a Recado>, cuadro: &'a str) -> String {
    let textos = sin_leer.map(|recado| recado.texto.as_str()).chain([cuadro]);
    textos.filter(|texto| !texto.trim().is_empty()).collect::<Vec<_>>().join("\n\n")
}

impl Conversacion {
    /// Lo que hay escrito y sin mandar.
    pub fn escrito(&self, cx: &App) -> String {
        let cuadro = self.entrada.read(cx).value();
        sin_mandar(self.los_sin_leer(), &cuadro)
    }

    fn los_sin_leer(&self) -> impl Iterator<Item = &Recado> {
        self.de_camino.recados().chain(&self.cola).chain(self.away.not_sent())
    }

    /// Las que hay puestas y sin mandar.
    pub fn imagenes(&self) -> usize {
        self.adjuntos.len() + self.los_sin_leer().map(|recado| recado.adjuntos.len()).sum::<usize>()
    }

    /// La hebra nota cada letra, a la altura del cursor.
    pub(super) fn pellizca(&mut self, cx: &mut Context<Self>) {
        let entrada = self.entrada.read(cx);
        let algo = !entrada.value().trim().is_empty();
        let cursor = entrada.prepaint_caret_geometry().map(|sitio| f32::from(sitio.cursor_bounds().left()));
        self.hebra.update(cx, |hebra, cx| hebra.escribe(cursor, algo, cx));
    }

    pub(super) fn ha_escrito(&mut self, cx: &mut Context<Self>) {
        // Al empezar a escribir se va despertando la IA, para que conteste antes.
        let dormida = self.motor.is_none() && !self.se_resiste;
        let vacio = self.entrada.read(cx).value().is_empty();
        if !vacio && dormida && crate::ias::Instaladas::de(self.hilo.ia, cx).is_some() {
            self.arranca(cx);
        }
        self.typed.changed();
        self.rest.stirs();
        cx.notify();
    }

    pub(super) fn sube(&mut self, _: &MoveUp, window: &mut Window, cx: &mut Context<Self>) {
        if !self.mueve_la_eleccion(-1, window, cx) {
            self.walks(true, window, cx);
        }
    }

    pub(super) fn baja(&mut self, _: &MoveDown, window: &mut Window, cx: &mut Context<Self>) {
        if !self.mueve_la_eleccion(1, window, cx) {
            self.walks(false, window, cx);
        }
    }

    /// Whether the arrow was for the `/` or `@` list.
    fn mueve_la_eleccion(&mut self, paso: isize, window: &Window, cx: &mut Context<Self>) -> bool {
        let moved = self.sugerencias.update(cx, |lista, cx| lista.mueve(paso, window, cx));
        if moved {
            cx.stop_propagation();
        }
        moved
    }

    /// What was sent in this chat, the most recent first: also what it has not read yet.
    fn sent_here(&self) -> Vec<String> {
        let waiting: Vec<&str> = self.los_sin_leer().map(|recado| recado.texto.as_str()).collect();
        let said = self.charla.piezas.iter().rev().filter_map(|pieza| match pieza {
            Pieza::Persona { texto, .. } if texto != VACIA => Some(texto.as_str()),
            _ => None,
        });
        to_walk(waiting.into_iter().rev().chain(said))
    }

    /// Up and Down through what was sent, from an empty box. Nothing is sent by it.
    fn walks(&mut self, up: bool, window: &mut Window, cx: &mut Context<Self>) {
        let entrada = self.entrada.read(cx);
        let (written, cursor) = (entrada.value(), entrada.cursor());
        let elsewhere = !self.entrada.focus_handle(cx).is_focused(window)
            || entrada.is_composing()
            || !entrada.selected_range().is_empty();
        if elsewhere || self.hay_algo_abierto() || self.preparador.read(cx).is_working() {
            return;
        }
        let sent = self.sent_here();
        let Some(text) = self.walk.arrow(up, &written, cursor, &sent) else { return };
        replace_box(&text, &self.entrada, window, cx);
        // What comes back may end like a name: the arrows are not to be left to its list.
        self.sugerencias.update(cx, |lista, cx| lista.calla(cx));
        self.walk.landed(&self.entrada.read(cx).value());
        cx.stop_propagation();
        cx.notify();
    }

    pub(super) fn acepta(&mut self, intro: &Enter, window: &mut Window, cx: &mut Context<Self>) {
        if intro.shift {
            return;
        }
        // La misma pulsación que manda un mensaje no puede contestar a lo que salga después.
        if !self.tecla.nueva(Instant::now()) {
            cx.stop_propagation();
            return;
        }
        // Es para la lista de los modelos, o para el globo del medidor o el del móvil.
        if self.hay_algo_abierto() {
            return;
        }
        // Escribir y dar a Intro con unas preguntas delante es contestarlas.
        let preguntan = matches!(self.permisos.front().map(|p| &p.clase), Some(ClasePermiso::Preguntas(_)));
        if !intro.secondary && self.sugerencias.update(cx, |lista, cx| lista.intro(window, cx)) {
            cx.stop_propagation();
        } else if preguntan || (intro.secondary && !self.permisos.is_empty()) {
            self.da_permiso(window, cx);
            cx.stop_propagation();
        }
    }

    fn hay_algo_abierto(&self) -> bool {
        self.selector.is_some() || self.medidor.abierto() || self.movil.abierto()
    }

    pub(super) fn acepta_con_tabulador(&mut self, _: &IndentInline, window: &mut Window, cx: &mut Context<Self>) {
        if self.hay_algo_abierto() {
            return;
        }
        // El que elige de la lista, si se queda apretado, no se va del cuadro.
        let nueva = self.tecla.nueva(Instant::now());
        if nueva
            && !self.sugerencias.update(cx, |lista, cx| lista.tabulador(window, cx))
            && !self.takes_typed(window, cx)
            && !self.takes_suggestion(window, cx)
        {
            window.focus_next(cx);
        }
        cx.stop_propagation();
    }

    /// A file named in the box opens beside the chat. A folder has nothing to open.
    fn opens_a_label(&mut self, click: &InlineTokenClickEvent, _: &mut Window, cx: &mut Context<Self>) {
        let place = PathBuf::from(click.token().id().as_ref());
        if place.is_file() {
            cx.emit(AvisoHilo::Archivo(place, None));
        }
    }

    /// Whether this chat's program is asked to suggest the next message.
    pub(super) fn asks_for_suggestions(&self, cx: &App) -> bool {
        let propias = Listas::de(self.hilo.ia, &self.hilo.proyecto, cx).unwrap_or_default();
        let paid = Claves::cobro(self.hilo.ia, self.hilo.clave_de.as_deref(), self.hilo.modelo.as_deref(), &propias, cx);
        suggestion::wanted(Ayuda::puesta(cx).suggest_next, paid)
    }

    /// The suggestion as it is seen: not while working, with a request waiting or where nothing can be written.
    fn grey_suggestion(&self, cx: &App) -> Option<SharedString> {
        let hidden = self.trabaja()
            || !self.permisos.is_empty()
            || self.abierta_en.is_some()
            || Ayuda::puesta(cx).suggest_next == Some(false);
        let shown = self.suggestion.shown(&self.entrada.read(cx).value())?;
        (!hidden).then(|| shown.to_string().into())
    }

    /// Tab puts it in the box to be changed or sent. Returns whether there was one.
    fn takes_suggestion(&mut self, window: &mut Window, cx: &mut Context<Self>) -> bool {
        let typing = self.entrada.focus_handle(cx).is_focused(window);
        let Some(text) = self.grey_suggestion(cx).filter(|_| typing) else { return false };
        recupera(&text, &self.entrada, window, cx);
        cx.notify();
        true
    }

    /// The grey that finishes what is being typed: also while the AI works, but not with something waiting for an
    /// answer, the wolf tidying it or where nothing can be written.
    fn grey_typed(&self, window: &Window, cx: &App) -> Option<SharedString> {
        let hidden = !self.permisos.is_empty()
            || self.abierta_en.is_some()
            || self.hay_algo_abierto()
            || self.preparador.read(cx).is_working()
            // What an arrow brought back is not being typed.
            || self.walk.on(&self.entrada.read(cx).value());
        if hidden {
            return None;
        }
        let project = Copias::proyecto_de(&self.hilo.proyecto, cx);
        self.typed.grey(&self.entrada, &self.sugerencias, project, window, cx)
    }

    /// Tab puts all of it after what is typed. Returns whether there was one.
    fn takes_typed(&mut self, window: &mut Window, cx: &mut Context<Self>) -> bool {
        let Some(rest) = self.grey_typed(window, cx) else { return false };
        typed::take(&rest, &self.entrada, &self.sugerencias, window, cx)
    }

    /// Ctrl Right takes one word of it. With no grey, it moves the cursor as ever.
    pub(super) fn takes_a_word(&mut self, _: &MoveToNextWord, window: &mut Window, cx: &mut Context<Self>) {
        let Some(rest) = self.grey_typed(window, cx) else { return };
        if typed::take(first_word(&rest), &self.entrada, &self.sugerencias, window, cx) {
            cx.stop_propagation();
        }
    }

    pub(super) fn escapa(&mut self, _: &Escape, window: &mut Window, cx: &mut Context<Self>) {
        if self.hay_algo_abierto() {
            // Lo cierra. Si se queda apretada, que no pare también lo que esté haciendo.
            self.tecla.nueva(Instant::now());
            self.armed.disarm();
            cx.notify();
            return;
        }
        self.deja(window, cx);
        cx.stop_propagation();
    }

    /// Esc: the first of these there is. What is harmless takes one press. Saying no to a request and stopping the
    /// turn take two, so that neither happens by accident.
    pub(super) fn deja(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if !self.tecla.nueva(Instant::now()) {
            return;
        }
        // Una cosa cada vez: con otro Esc, lo siguiente.
        let harmless = if self.sugerencias.update(cx, |lista, cx| lista.escapa(window, cx))
            || self.marcado.desmarca(cx)
            || self.deja_lo_de_volver(window, cx)
            || self.quita_lo_del_lobo(cx)
        {
            true
        } else if !self.se_ve_lo_hablado() {
            self.vuelve_a_la_hoja(window, cx);
            true
        } else if self.se_ve_el_esquema() {
            self.pon(Hoja::Chat, window, cx);
            true
        } else if self.grey_suggestion(cx).is_some() {
            self.suggestion.forget();
            true
        } else {
            let grey = self.grey_typed(window, cx);
            self.typed.hide(grey, &self.entrada, window, cx)
        };
        if harmless {
            self.armed.disarm();
            cx.notify();
        } else {
            self.stop_or_deny(window, cx);
        }
    }

    /// What a second Esc would do now: say no to what is being asked, or else stop the turn.
    fn esc_would(&self) -> Option<Target> {
        match self.permisos.front() {
            Some(permiso) => Some(Target::Deny(permiso.id.clone())),
            None => self.desde.filter(|_| self.motor.is_some()).map(Target::Stop),
        }
    }

    /// What the hint has to ask a second press for, if it is waiting for one.
    pub(super) fn waiting_for_esc(&self) -> Option<Target> {
        self.esc_would().filter(|target| self.armed.waits_for(target, Instant::now()))
    }

    fn stop_or_deny(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        cx.notify();
        // A request that has only just come out is not answered nor armed: the key was for what was there before.
        if !self.permisos.is_empty() && !self.borrador.se_ha_visto() {
            return self.armed.disarm();
        }
        let Some(target) = self.esc_would() else { return self.armed.disarm() };
        if !self.armed.press(target.clone(), Instant::now()) {
            return self.hint_goes_by_itself(cx);
        }
        match target {
            Target::Deny(_) => self.niega(window, cx),
            Target::Stop(_) => self.para(cx),
            // Esc never waits to answer.
            Target::Answer(_) => {}
        }
    }

    /// The hint to press again goes once it is too late for it.
    pub(super) fn hint_goes_by_itself(&mut self, cx: &mut Context<Self>) {
        cx.notify();
        self.hint = cx.spawn(async move |este, cx| {
            cx.background_executor().timer(twice::WAIT).await;
            este.update(cx, |_, cx| cx.notify()).ok();
        });
    }

    /// Al pulsar en la conversación o en el esquema, el teclado es suyo, para poder copiar o ir de uno a otro. Si se escribe, va al cuadro. Con el teclado
    /// en uno de sus botones, el Intro y el espacio lo pulsan.
    pub(super) fn escribe_desde_fuera(&mut self, suceso: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        let en_la_charla = window
            .context_stack()
            .last()
            .is_some_and(|contexto| contexto.contains(CONTEXTO) || (contexto.contains(EN_EL_ESQUEMA) && self.se_ve_el_esquema()));
        let (letra, orden) = (letra_de(suceso), orden_de(&suceso.keystroke));
        let pulsa = matches!(suceso.keystroke.key.as_str(), "enter" | "space") && !self.marcado.tiene_el_foco(window);
        if !en_la_charla || pulsa || (letra.is_none() && orden.is_none()) {
            return;
        }
        self.marcado.desmarca(cx);
        // Al irse el teclado del cuadro, su lista dejó de verse: que no elija nada al volver.
        self.sugerencias.update(cx, |lista, cx| lista.cierra(cx));
        self.entrada.update(cx, |entrada, cx| {
            entrada.focus(window, cx);
            if let Some(Letra::Entera(letra)) = letra {
                cx.stop_propagation();
                entrada.insert(letra, window, cx);
            }
        });
        if let Some(orden) = orden {
            cx.stop_propagation();
            window.dispatch_action(orden, cx);
        }
    }

    fn pega(&mut self, cosa: &ClipboardItem, cx: &mut Context<Self>) -> bool {
        let imagenes = Adjunto::del_portapapeles(cosa);
        let hay = !imagenes.is_empty();
        self.adjuntos.extend(imagenes);
        cx.notify();
        hay
    }

    fn suelta(&mut self, rutas: &ExternalPaths, window: &mut Window, cx: &mut Context<Self>) {
        for ruta in rutas.paths() {
            if let Some(imagen) = Adjunto::de_archivo(ruta) {
                self.adjuntos.push(imagen);
                continue;
            }
            let corta = crate::piezas::ruta_corta(&ruta.to_string_lossy(), &self.hilo.proyecto);
            self.entrada.update(cx, |entrada, cx| entrada.insert(format!("{} ", nombrado(&corta)), window, cx));
        }
        cx.notify();
    }

    fn elige_archivos(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        // En las pruebas nadie puede manejar esa ventana de Windows, y saldría en la pantalla de quien esté trabajando.
        if cfg!(feature = "manejo") {
            return;
        }
        let pide = cx.prompt_for_paths(PathPromptOptions {
            files: true,
            directories: false,
            multiple: true,
            prompt: Some(t!("chat.box.attach").into()),
        });
        cx.spawn_in(window, async move |este, cx| {
            if let Ok(Ok(Some(rutas))) = pide.await {
                este.update_in(cx, |este, window, cx| este.suelta(&ExternalPaths(rutas.into()), window, cx)).ok();
            }
        })
        .detach();
    }

    /// Lo que se lee en el cuadro vacío, según lo ancha que sea la columna.
    pub(super) fn invitacion(&self, window: &Window, cx: &App) -> SharedString {
        // The suggested message takes its place.
        if self.grey_suggestion(cx).is_some() {
            return "".into();
        }
        // Los dos márgenes de la columna y los dos del cuadro.
        const LADOS: Pixels = px(66.);
        let ancho = self.hueco.map_or(ANCHO, |hueco| hueco.size.width).min(ANCHO + LADOS) - LADOS;
        let con_agentes = !self.sabe(cx).agentes.is_empty();
        // While it works, that one can write, if it fits.
        if self.trabaja() {
            let writes = SharedString::from(match lee_a_mitad(self.hilo.ia) {
                true => t!("chat.box.write_reading"),
                false => t!("chat.box.write_when_done"),
            });
            if ancho_en_un_cuadro(&writes, window) <= ancho {
                return writes;
            }
        }
        let dice = t!("chat.box.write_to", ai = self.hilo.ia.nombre());
        invita(&dice, &crate::i18n::current(), con_agentes, ancho, |texto| ancho_en_un_cuadro(texto, window))
    }

    fn pon_la_invitacion(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let dice = self.invitacion(window, cx);
        if self.dice != dice {
            self.dice = dice.clone();
            self.entrada.update(cx, |entrada, cx| entrada.set_placeholder(dice, window, cx));
        }
    }

    pub(super) fn pie(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        self.pon_la_invitacion(window, cx);
        self.gives_back_to_box(window, cx);
        let t = cx.t();
        // While the wolf works on it, what is written waits, dimmed.
        let tidying = self.preparador.read(cx).is_working();
        let tarjeta = self.tarjeta(window, cx);
        // They never meet: one is for the empty box and the other needs something typed.
        let grey = self.grey_suggestion(cx).or_else(|| self.grey_typed(window, cx)).map(|text| {
            deferred(Gris::nuevo(&self.entrada, text).then_key(t!("chat.box.tab_key").into_owned().into()))
        });
        let enfocado = self.entrada.focus_handle(cx).is_focused(window);
        div()
            .v_flex()
            .flex_none()
            .px_4()
            .pb_4()
            .on_drop(cx.listener(Self::suelta))
            .children(self.hay_que_decir(cx))
            .children(self.lo_que_ha_cambiado(cx))
            .children(self.tarjeta_al_dia(cx))
            .children(self.barra_de_agentes(cx))
            .children(tarjeta)
            .children(self.sin_leer(cx))
            .children(self.tarjeta_de_ordenar(cx))
            .children(self.tarjeta_de_volver(cx))
            .children(self.refresh_line(cx))
            .children(self.away_line(cx))
            .children(self.away_back_line(cx))
            .children(self.cut_off_line(cx))
            .children(self.limit_line(cx))
            .children(self.shot_above_the_box(cx))
            .child(self.sitio_de_la_hebra(cx))
            .child(
                div()
                    .relative()
                    .w_full()
                    .max_w(ANCHO)
                    .mx_auto()
                    .child(
                        div()
                            .v_flex()
                            .rounded(px(11.))
                            .border_1()
                            .border_color(if enfocado { t.hebra_fuerte() } else { t.hebra() })
                            .bg(t.hondo())
                            .when(!self.adjuntos.is_empty(), |caja| {
                                caja.child(div().h_flex().flex_wrap().gap_2().px_3().pt_3().children(
                                    self.adjuntos.iter().enumerate().map(|(ix, adjunto)| {
                                        let open = cx.listener(move |este, _, window, cx| {
                                            este.show_viewer(Adjunto::shown(&este.adjuntos), ix, window, cx);
                                        });
                                        let remove = cx.listener(move |este, _, _, cx| {
                                            if ix < este.adjuntos.len() {
                                                este.adjuntos.remove(ix);
                                                cx.notify();
                                            }
                                        });
                                        adjunto.miniatura(ix, open, remove, cx)
                                    }),
                                ))
                            })
                            .child(
                                div().px_1p5().pt_1().when(tidying, |wrap| wrap.opacity(0.45)).child(Textarea::new(&self.entrada).appearance(false).token(|token, _, _| named::label(token)).on_token_click(cx.listener(Self::opens_a_label)).on_paste({
                                    let este = cx.entity().downgrade();
                                    move |cosa, _, cx| este.update(cx, |este, cx| este.pega(cosa, cx)).unwrap_or(false)
                                })).children(grey),
                            )
                            .child(self.mandos(window, cx)),
                    ),
            )
    }

    /// Encima del cuadro. Aquí solo se le guarda el sitio: se pinta aparte, que no para de moverse.
    fn sitio_de_la_hebra(&self, cx: &Context<Self>) -> impl IntoElement + use<> {
        let este = cx.entity();
        let coloca = move |franja, window: &mut Window, cx: &mut App| {
            let Self { hebra, hueco, .. } = este.read(cx);
            let (hebra, Some(hueco)) = (hebra.clone(), *hueco) else { return };
            hebra.update(cx, |hebra, _| hebra.coloca(franja, hueco));
            efectos::pon(&hebra, Viva::pinta, window, cx);
        };
        canvas(coloca, |_, _, _, _| {})
            .flex_none()
            .w_full()
            .max_w(ANCHO)
            .mx_auto()
            .h(if self.es_bajo() { FRANJA_BAJA } else { FRANJA })
    }

    /// Lo que solo pasa a veces y hay que decir con palabras. Lo demás lo cuentan la hebra y la cabecera.
    fn hay_que_decir(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        let t = cx.t();
        let fila = div().h_flex().w_full().max_w(ANCHO).mx_auto().min_h(px(28.)).gap_2().text_sm().text_color(t.lana_tenue());
        if let Some(programa) = &self.abierta_en {
            let dicho = t!("chat.box.open_in", program = programa);
            let sigue = Button::new("de-todos-modos")
                .outline()
                .small()
                .label(t!("chat.box.go_anyway"))
                .tooltip(t!("chat.box.go_anyway_tip"))
                .on_click(cx.listener(|este, _, _, cx| este.sigue_de_todos_modos(cx)));
            let fila = fila.flex_wrap().justify_between().child(div().text_color(t.lana()).child(dicho)).child(sigue);
            return Some(fila.into_any_element());
        }
        if self.cargando {
            return Some(fila.child(t!("chat.box.loading")).into_any_element());
        }
        // Si cada cosa ya tiene su fila, aquí no hay nada que añadir.
        if self.agentes.trabajando() > 0 {
            return None;
        }
        // Lo de fondo sigue cuando acaba el turno, y Esc no lo para: solo su botón.
        let para = boton("para-fondo", IconName::Square, t!("chat.box.stop_background"))
            .xsmall()
            .on_click(cx.listener(|este, _, _, cx| este.para_lo_de_fondo(cx)));
        let dicho = div().min_w_0().truncate().child(self.dicho_de_fondo()?);
        Some(fila.child(dicho).child(para).into_any_element())
    }

    /// How long it has been going, or how long the answer took.
    fn tiempo(&self) -> Option<(SharedString, Cow<'static, str>)> {
        let (segundos, explica) = match (self.estado, self.desde) {
            (Estado::Trabaja, Some(desde)) => (desde.elapsed().as_secs(), t!("chat.box.working_time")),
            (_, None) => (self.tardo?, t!("chat.box.answer_time")),
            _ => return None,
        };
        Some((duracion(segundos).into(), explica))
    }

    /// The room left of the buttons on the right: the time and, while it works, how to stop it. It takes what the mode,
    /// the model and the fullness leave, and says as much as fits in it.
    fn junto_a_los_botones(&self, window: &Window, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        /// What a small button and the time add around their words, with a hair to spare.
        const AIRE: Pixels = px(18.);
        const AIRE_CIFRA: Pixels = px(10.);
        let t = cx.t();
        let libre = self.hueco_dicho;
        let pide = |texto: &SharedString| ancho_en_un_cuadro(texto, window) + AIRE;
        let pide_cifra = |texto: &SharedString| ancho_en_un_cuadro(texto, window) + AIRE_CIFRA;
        let cabe = |ancho: Pixels| libre.is_none_or(|libre| ancho <= libre);
        let este = cx.entity().downgrade();
        let mide = move |hueco: Bounds<Pixels>, window: &mut Window, cx: &mut App| {
            este.update(cx, |este, cx| {
                if este.hueco_dicho != Some(hueco.size.width) {
                    este.hueco_dicho = Some(hueco.size.width);
                    cx.on_next_frame(window, |_, _, cx| cx.notify());
                }
            })
            .ok();
        };
        let hueco = div()
            .relative()
            .h_flex()
            .flex_1()
            .justify_end()
            .child(canvas(mide, |_, _, _, _| {}).absolute().size_full());
        // After one Esc, asking for the second takes the place of it all, and is said even if it has to push.
        if let Some(Target::Stop(_)) = self.waiting_for_esc() {
            let otra = div().flex_none().px_1().text_sm().text_color(t.lana()).child(t!("chat.box.esc_again"));
            return hueco.child(otra);
        }
        let tiempo = self.tiempo();
        let cifra = |(dicho, explica): (SharedString, Cow<'static, str>)| {
            let cifra = div().id("tiempo").flex_none().px_1().text_sm().text_color(t.lana_tenue());
            cifra.child(dicho).tooltip(move |window, cx| Tooltip::new(explica.clone().into_owned()).build(window, cx))
        };
        if !self.trabaja() {
            return hueco.min_w_0().children(tiempo.filter(|(dicho, _)| cabe(pide_cifra(dicho))).map(cifra));
        }
        let para = |dicho: SharedString| {
            Button::new("para")
                .ghost()
                .small()
                .flex_none()
                .cursor_pointer()
                .text_color(t.lana_tenue())
                .label(dicho)
                .tooltip(t!("chat.box.stop"))
                .accessibility_label(t!("chat.box.stop"))
                .on_click(cx.listener(|este, _, _, cx| este.para(cx)))
        };
        let corto = SharedString::from(t!("chat.box.stop_word"));
        let hueco = hueco.min_w(pide(&corto));
        // With a request in front, Esc twice says no to it: it does not stop.
        let como = self.permisos.is_empty().then(|| SharedString::from(t!("chat.box.stop_hint")));
        let entero = como.map(|como| match &tiempo {
            Some((dicho, _)) => SharedString::from(format!("{dicho} · {como}")),
            None => como,
        });
        if let Some(entero) = entero.filter(|entero| cabe(pide(entero))) {
            return hueco.child(para(entero));
        }
        let tiempo = tiempo.filter(|(dicho, _)| cabe(pide_cifra(dicho) + pide(&corto)));
        hueco.children(tiempo.map(cifra)).child(para(corto))
    }

    fn mandos(&self, window: &Window, cx: &mut Context<Self>) -> impl IntoElement {
        let trabaja = self.trabaja();
        let vacio = self.entrada.read(cx).value().trim().is_empty() && self.adjuntos.is_empty();
        div()
            .h_flex()
            .gap_1()
            .px_2()
            .pb_2()
            .pt_1()
            .child(
                a_la_izquierda()
                    .flex_initial()
                    .child(self.which_folder(cx))
                    .children(self.lock_label(cx))
                    .children(self.cuanta_mano(cx))
                    .child(self.con_quien(cx))
                    .children(self.cuanto_lleva(cx))
                    .children(self.cache_readout(cx)),
            )
            .child(self.junto_a_los_botones(window, cx))
            .children(self.boton_de_ordenar(cx))
            .children(self.boton_del_movil(cx))
            .child(
                boton("adjunta", IconName::Paperclip, t!("chat.box.attach_tip"))
                    .on_click(cx.listener(|este, _, window, cx| este.elige_archivos(window, cx))),
            )
            .child({
                let nombre = match trabaja {
                    true if lee_a_mitad(self.hilo.ia) => t!("chat.box.send_reading"),
                    true => t!("chat.box.send_when_done"),
                    false => t!("chat.box.send"),
                };
                let explica = match trabaja {
                    true => t!("chat.box.send_hint", send = nombre),
                    false => nombre.clone(),
                };
                Button::new("manda")
                    .primary()
                    .small()
                    .icon(Icon::new(IconName::ArrowUp))
                    .tooltip(explica)
                    .accessibility_label(nombre)
                    .disabled(vacio || self.abierta_en.is_some())
                    .on_click(cx.listener(|este, _, window, cx| este.envia(false, window, cx)))
            })
    }
}

/// Lo de «@» y «/» se explica si cabe en una línea: cortado por la mitad no explica nada.
pub fn invita(
    dice: &str,
    locale: &str,
    con_agentes: bool,
    cabe: Pixels,
    mide: impl Fn(&SharedString) -> Pixels,
) -> SharedString {
    let con = |key: &'static str| SharedString::from(t!(key, locale = locale, lead = dice).into_owned());
    let entera = con_agentes.then(|| con("start.hint_agent")).into_iter().chain([con("start.hint_file")]);
    entera.into_iter().find(|entera| mide(entera) <= cabe).unwrap_or_else(|| dice.to_string().into())
}

#[derive(Debug, PartialEq)]
enum Letra {
    Entera(String),
    /// Un acento, que Windows guarda hasta la letra siguiente: esa ya la recibe el cuadro.
    Acento,
}

/// Lo que se escribiría con esa tecla. Con Ctrl o con Alt es una orden; con los dos, Alt Gr.
fn letra_de(suceso: &KeyDownEvent) -> Option<Letra> {
    let tecla = &suceso.keystroke;
    let Modifiers { control, alt, platform, .. } = tecla.modifiers;
    if platform || control != alt {
        return None;
    }
    let letra = tecla.key_char.clone()?;
    Some(if suceso.prefer_character_input && !alt { Letra::Acento } else { Letra::Entera(letra) })
}

/// Mandar y pegar también valen con el teclado en la conversación.
fn orden_de(tecla: &Keystroke) -> Option<Box<dyn Action>> {
    match tecla.key.as_str() {
        "enter" if !tecla.modifiers.modified() => Some(Box::new(Enter { secondary: false, shift: false })),
        "v" if tecla.modifiers == Modifiers::control() => Some(Box::new(Paste)),
        _ => None,
    }
}

#[cfg(test)]
mod pruebas {
    use gpui_kit::{KeyDownEvent, Keystroke, Modifiers, SharedString, px};

    use super::{Letra, invita, letra_de, modo_con, modo_para, modos, orden_de, sin_mandar};
    use crate::conversacion::Recado;
    use crate::ias::Ia;

    fn tecla(cual: &str, letra: Option<&str>, modifiers: Modifiers, rara: bool) -> KeyDownEvent {
        KeyDownEvent {
            keystroke: Keystroke { modifiers, key: cual.into(), key_char: letra.map(Into::into) },
            is_held: false,
            prefer_character_input: rara,
        }
    }

    #[test]
    fn en_una_columna_estrecha_el_cuadro_vacio_no_deja_la_frase_a_medias() {
        let mide = |texto: &SharedString| px(texto.chars().count() as f32 * 7.);
        let dice = |con_agentes, cabe| invita("Escribe a Claude", "es", con_agentes, px(cabe), mide);
        assert_eq!(dice(false, 800.), "Escribe a Claude. Con @ nombras un archivo y con / ves las órdenes");
        assert_eq!(dice(true, 800.), "Escribe a Claude. Con @ nombras un archivo o un agente y con / ves las órdenes");
        // Si con los agentes no cabe, sin ellos puede que sí.
        assert_eq!(dice(true, 500.), dice(false, 800.));
        assert_eq!(dice(true, 300.), "Escribe a Claude");
    }

    #[test]
    fn lo_que_esperaba_turno_tampoco_se_pierde_al_cerrar() {
        let cola = |textos: &[&str]| {
            textos.iter().map(|texto| Recado { texto: texto.to_string(), adjuntos: vec![] }).collect::<Vec<_>>()
        };
        assert_eq!(sin_mandar(cola(&["Uno", "Dos"]).iter(), "y tres "), "Uno\n\nDos\n\ny tres ");
        assert_eq!(sin_mandar(cola(&["Uno", ""]).iter(), " "), "Uno");
        assert_eq!(sin_mandar(cola(&[]).iter(), "Solo lo del cuadro"), "Solo lo del cuadro");
        assert_eq!(sin_mandar(cola(&[]).iter(), ""), "");
    }

    #[test]
    fn escribir_fuera_del_cuadro_no_se_confunde_con_dar_una_orden() {
        let (nada, ctrl, alt) = (Modifiers::default(), Modifiers::control(), Modifiers::alt());
        let alt_gr = Modifiers { control: true, alt: true, ..nada };
        let entera = |letra: &str| Some(Letra::Entera(letra.into()));
        assert_eq!(letra_de(&tecla("h", Some("h"), nada, false)), entera("h"));
        assert_eq!(letra_de(&tecla("h", Some("H"), Modifiers::shift(), false)), entera("H"));
        assert_eq!(letra_de(&tecla("2", Some("@"), alt_gr, true)), entera("@"));
        assert_eq!(letra_de(&tecla("´", Some("´"), nada, true)), Some(Letra::Acento));
        for orden in [tecla("c", None, ctrl, false), tecla("1", Some("1"), alt, false), tecla("enter", None, nada, false)] {
            assert_eq!(letra_de(&orden), None);
        }
        for (tecla, pasa) in [("enter", true), ("ctrl-v", true), ("ctrl-c", false), ("v", false), ("escape", false)] {
            assert_eq!(orden_de(&Keystroke::parse(tecla).unwrap()).is_some(), pasa, "{tecla}");
        }
    }

    #[test]
    fn ask_only_if_risky_is_claudes_alone_and_elsewhere_it_asks_first() {
        let values = |ia| modos(ia).iter().map(|mode| mode.0).collect::<Vec<_>>();
        assert_eq!(values(Ia::Claude), ["default", "acceptEdits", "auto", "plan", "bypassPermissions"]);
        for ia in Ia::TODAS.into_iter().filter(|ia| *ia != Ia::Claude) {
            assert!(!values(ia).contains(&"auto"), "{ia:?}");
            assert_eq!(modo_para(ia, "auto"), "default", "{ia:?}");
        }
        assert_eq!(modo_para(Ia::Claude, "auto"), "auto");
        assert_eq!(modo_con("auto").1, "mode.risky.name");
    }
}
