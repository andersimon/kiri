//! Donde empieza un hilo: con quién, en qué carpeta y qué hay que hacer.

mod copias;
mod ordenar;
mod pago;
mod trust;
mod under_way;

use std::cell::Cell;
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::sync::Arc;
use std::time::{Instant, UNIX_EPOCH};

use gpui_kit::assets::IconName;
use gpui_kit::base::ElementExt as _;
use gpui_kit::component::button::{Button, ButtonRounded, ButtonVariants as _};
use gpui_kit::component::input::{
    Enter, Escape, IndentInline, InputEvent, MoveDown, MoveToNextWord, MoveUp, Textarea, TextareaState,
};
use gpui_kit::component::{Disableable as _, Icon, Placement, Sizable as _, StyledExt as _};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;
use rust_i18n::t;

use crate::ayuda::{Tidy, Ayuda, Preparador};
use crate::brand;
use crate::chassis;
use crate::claves::{Claves, Cobro};
use crate::conversacion::video_order;
use crate::conversacion::{
    Adjunto, Recado, Tecla, a_la_izquierda, boton_de_modo, invita, modo_con, modo_para, modos_de, recupera,
};
use crate::cuentas::{Cuentas, Paso, Situacion};
use crate::flotante::{Junto, ancho_en_un_cuadro};
use crate::guardado::{Finish, Gusto};
use crate::historial::{self, Vieja};
use crate::ias::{Ia, Instaladas};
use crate::listas::Listas;
use crate::logos::Casa;
use crate::mascot::{self, MascotStatus};
use crate::modelos::{Uso, default_label, el_de_siempre_de, quien_y_cual};
use crate::motion::{self, Entrance, smoke, spring};
use crate::conversacion::FocusView;
use crate::own_commands::Own;
use crate::motor::Capacidades;
use crate::piezas::{Pulsable as _, hace_en, key_action, nombre_de};
use crate::selector::{AvisoSelector, Cual, Para, Percha, Selector, colgador};
use crate::sugerencias::ahead::{Sent, first_word};
use crate::sugerencias::typed::{self, Typed};
use crate::sugerencias::{Contexto, Elegido, Gris, Sugerencias, named, nombra, nombrado, pon_aparte};
use crate::tema::{ATLANTIC, ConTintes as _};
use crate::under_way::UnderWay;
use crate::viewer::{Viewer, ViewerEvent};
use copias::AlEmpezar;
use pago::en_macizo;
pub use pago::cobro_de;

/// Pone o quita la IA número tal de la fila, contando desde la izquierda.
#[derive(Clone, PartialEq, Action)]
#[action(namespace = kiri, no_json)]
pub struct PonIa(pub usize);

pub fn teclas() -> Vec<KeyBinding> {
    const NUMEROS: [&str; 9] = ["alt-1", "alt-2", "alt-3", "alt-4", "alt-5", "alt-6", "alt-7", "alt-8", "alt-9"];
    NUMEROS.iter().enumerate().map(|(n, tecla)| KeyBinding::new(tecla, PonIa(n), Some("Lanzador"))).collect()
}

pub enum AvisoLanzador {
    /// Con cada una va el modelo y cuánto piensa. En copias, lo escrito sigue en el cuadro hasta que estén hechas.
    Empieza { ias: Vec<Gusto>, recado: Recado, en_copias: bool },
    Sigue(Vieja),
    Proyecto(PathBuf),
    OtraCarpeta,
    /// Abrir «Tus IA»: por una, y empezando ya algo con ella.
    Conecta(Option<Ia>, Option<Paso>),
    /// Abrir «Claves y proveedores».
    Claves,
    /// Ha cambiado a quién o cómo se le manda, para recordarlo.
    Gustos,
    /// Write a shot in the studio, with this already said.
    Video(String),
}

pub struct Lanzador {
    pub proyecto: Option<PathBuf>,
    pub elegidas: Vec<Ia>,
    /// Con qué modelo se usa cada una y cuánto piensa, también las que ahora no están elegidas.
    pub gustos: Vec<Gusto>,
    pub modo: String,
    pub copias: AlEmpezar,
    /// What is chosen about the ground: with a clean one, nothing is painted behind the name either.
    pub finish: Finish,
    proyectos: Vec<PathBuf>,
    entrada: Entity<TextareaState>,
    /// Lo que dice el cuadro cuando está vacío.
    dice: SharedString,
    adjuntos: Vec<Adjunto>,
    /// La lista que sale al escribir «/» o «@».
    sugerencias: Entity<Sugerencias>,
    /// The grey that finishes what is being typed.
    typed: Typed,
    /// Lo escrito, ordenado antes de mandarlo.
    preparador: Entity<Preparador>,
    /// Lo que había elegido antes de usar el modelo que propone kiri, que vale para un hilo y no más.
    antes_de_la_ayuda: Option<Gusto>,
    /// Lo que había elegido en cada una antes de pagar con una clave, que también vale para un hilo y no más.
    antes_de_la_clave: Vec<Gusto>,
    /// La lista de uno de los botones, mientras está abierta.
    selector: Option<(Entity<Selector>, Subscription)>,
    /// The attachment open large, if there is one.
    viewer: Option<(Entity<Viewer>, Subscription)>,
    /// Dónde está el cuadro de escribir: esa lista sale de su borde y no se pasa de sus lados, y según lo ancho que
    /// sea cabe más o menos en él.
    borde: Percha,
    tecla: Tecla,
    viejas: Vec<Vieja>,
    /// Where the project of that folder is, if it is one that is under way.
    under_way: Option<UnderWay>,
    /// What its git settings would run, while the person has not said that it is fine.
    runs: Vec<crate::trust::Runs>,
    entrance: Entrance,
    /// How tall the panel it is in came out, once it has been painted.
    tall: Rc<Cell<Option<Pixels>>>,
    /// It has to make its entrance: it is the first thing seen of kiri, or one has just come back to the start.
    estreno: bool,
    /// Cuándo han llegado las conversaciones de otros días.
    llegaron: Option<Instant>,
    _oye: Subscription,
    _oye_sugerencias: Subscription,
    _oye_preparador: Subscription,
    _miran: [Subscription; 6],
}

impl EventEmitter<AvisoLanzador> for Lanzador {}

impl Focusable for Lanzador {
    fn focus_handle(&self, cx: &App) -> FocusHandle {
        self.entrada.focus_handle(cx)
    }
}

const VIEJAS: usize = 7;

/// The emblem and the name over the title, and what is behind them: the glass in Atlantic Night, behind both; the smoke
/// in the other themes, behind the name. In a short window, as on a laptop with its screen at 150%, both are smaller, and
/// in a shorter one they give way: what is needed is the box.
const SEAL: f32 = 112.;
const NAME: f32 = 44.;
const MASCOT: f32 = 144.;
/// How far it rises into its place as the screen comes in.
const RISE: f32 = 8.;
/// Between the mascot and the name.
const BREATH: f32 = 16.;
/// The block that holds the two, and the glass behind them: wider and taller than what it takes up, so that its light
/// reaches past them before it is gone, and taller than the block by the gap under it on each side, so that it stays
/// inside the panel and never runs under the title.
const PAIR_BLOCK: f32 = 248.;
const PAIR_GLASS: (f32, f32) = (340., PAIR_BLOCK + 32.);
/// The window, and the panel, which may be one over another, have to be tall enough for the box to stay in sight.
const MASCOT_NEEDS: Pixels = px(856.);
const MASCOT_ROOM: Pixels = px(648.);
/// The two in a window that is not as tall.
const MIDDLE: Pair = Pair { mascot: 108., name: 38., gap: 12., block: 200., glass: (270., 232.) };
const MIDDLE_NEEDS: Pixels = px(808.);
const MIDDLE_ROOM: Pixels = px(600.);
/// The two in a short window or panel, and the least that each of those can measure.
const SMALL: Pair = Pair { mascot: 68., name: 28., gap: 8., block: 112., glass: (190., 144.) };
const SMALL_NEEDS: Pixels = px(600.);
const SMALL_ROOM: Pixels = px(440.);

/// How large the mascot and the name are, what is between them, the block that holds them and the glass behind.
#[derive(Clone, Copy)]
struct Pair {
    mascot: f32,
    name: f32,
    gap: f32,
    block: f32,
    glass: (f32, f32),
}

impl Pair {
    /// What fits in a window and in a panel of those heights; that of the panel is not known until it is first placed.
    fn that_fits(window: Pixels, panel: Option<Pixels>) -> Option<Self> {
        let fits = |needs, room| window >= needs && panel.is_none_or(|tall| tall >= room);
        let full = Self { mascot: MASCOT, name: NAME, gap: BREATH, block: PAIR_BLOCK, glass: PAIR_GLASS };
        match () {
            _ if fits(MASCOT_NEEDS, MASCOT_ROOM) => Some(full),
            _ if fits(MIDDLE_NEEDS, MIDDLE_ROOM) => Some(MIDDLE),
            _ if fits(SMALL_NEEDS, SMALL_ROOM) => Some(SMALL),
            _ => None,
        }
    }
}

/// Lo que tarda en aparecer cada conversación de otro día, y lo que espera a la de encima, en segundos.
const FILA: f32 = 0.22;
const SIGUIENTE: f32 = 0.035;

impl Lanzador {
    pub fn nuevo(
        elegidas: Vec<Ia>,
        gustos: Vec<Gusto>,
        modo: String,
        borrador: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let entrada = cx.new(|cx| {
            TextareaState::new(window, cx)
                .auto_grow(3, 14)
                .submit_on_enter(true)
        });
        recupera(borrador, &entrada, window, cx);
        let _oye = cx.subscribe_in(&entrada, window, |este, _, suceso: &InputEvent, window, cx| match suceso {
            InputEvent::PressEnter { shift: false, .. } => este.empieza(window, cx),
            InputEvent::Change => {
                este.typed.changed();
                cx.notify();
            }
            _ => {}
        });
        let este = cx.weak_entity();
        let contexto = move |cx: &App| este.read_with(cx, |este, cx| este.para_la_lista(cx)).unwrap_or_default();
        let sugerencias = cx.new(|cx| Sugerencias::nueva(&entrada, contexto, cx));
        let _oye_sugerencias = cx.subscribe_in(&sugerencias, window, |este, _, elegido, window, cx| match elegido {
            Elegido::Ia(ia) => este.elige(*ia, window, cx),
            // Not offered here: there is no chat yet to do it.
            Elegido::Own(_) => {}
            Elegido::Modo(modo) => este.pon_modo(modo, cx),
            Elegido::Modelo(valor) => {
                if let Some(ia) = este.la_que_elige_modelo(cx) {
                    let gusto = este.uso(ia).con_modelo(Some(valor.clone()), &este.sabe(ia, cx));
                    este.elige_gusto(&gusto, cx);
                }
            }
            Elegido::Ias(pide) => este.abre(None, pide, window, cx),
            Elegido::Modelos(pide) => {
                if let Some(ia) = este.la_que_elige_modelo(cx) {
                    este.abre(Some(ia), pide, window, cx);
                }
            }
        });
        let preparador = cx.new(|_| Preparador::default());
        let _oye_preparador = cx.subscribe_in(&preparador, window, Self::oye_al_preparador);
        Self {
            proyecto: None,
            elegidas,
            gustos,
            modo,
            copias: AlEmpezar::default(),
            finish: Finish::default(),
            proyectos: vec![],
            entrada,
            dice: "".into(),
            adjuntos: vec![],
            sugerencias,
            typed: Typed::default(),
            selector: None,
            viewer: None,
            borde: Percha::default(),
            tecla: Tecla::default(),
            viejas: vec![],
            under_way: None,
            runs: vec![],
            entrance: Entrance::default(),
            tall: Rc::default(),
            estreno: true,
            llegaron: None,
            _oye,
            _oye_sugerencias,
            _oye_preparador,
            _miran: [
                cx.observe(&preparador, |_, _, cx| cx.notify()),
                cx.observe_global::<Ayuda>(|_, cx| cx.notify()),
                cx.observe_global::<Instaladas>(|este, cx| este.pide_listas(cx)),
                // Cada IA lleva en su botón el nombre de su modelo.
                cx.observe_global::<Listas>(|_, cx| cx.notify()),
                cx.observe_global::<Claves>(|_, cx| cx.notify()),
                // Being signed in or not changes the line under the box.
                cx.observe_global::<Cuentas>(|_, cx| cx.notify()),
            ],
            preparador,
            antes_de_la_ayuda: None,
            antes_de_la_clave: vec![],
        }
    }

    /// Que llegue todo desde fuera otra vez, como al abrir kiri.
    pub fn entra(&mut self, cx: &mut Context<Self>) {
        self.estreno = true;
        cx.notify();
    }

    /// Lo que hay en el cuadro, sin mandar.
    pub fn escrito(&self, cx: &App) -> String {
        self.entrada.read(cx).value().to_string()
    }

    /// Deja nombrado un archivo, o unas líneas suyas, junto a lo que ya hubiera escrito. No empieza nada.
    pub fn nombra(
        &mut self,
        ruta: &Path,
        lineas: Option<(usize, usize)>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        // Lo mismo les llega a todas: si alguna no es Claude, se dice con palabras, que lo entienden todas.
        let a_claude = self.quienes(cx).iter().all(|ia| *ia == Ia::Claude);
        let dicho = nombra(ruta, lineas, self.proyecto.as_deref().unwrap_or(Path::new("")), a_claude);
        self.entrada.update(cx, |entrada, cx| pon_aparte(entrada, &dicho, window, cx));
    }

    /// Deja una petición ya escrita, sin mandarla. Si había algo a medias se queda, y la nueva va detrás.
    pub fn deja_escrito(&mut self, peticion: &str, window: &mut Window, cx: &mut Context<Self>) {
        let antes = self.escrito(cx);
        let junto = if antes.trim().is_empty() { peticion.into() } else { format!("{}\n\n{peticion}", antes.trim_end()) };
        self.entrada.update(cx, |entrada, cx| entrada.set_value(junto, window, cx));
        cx.notify();
    }

    pub fn imagenes(&self) -> usize {
        self.adjuntos.len()
    }

    /// Con algo escrito o adjunto, y sin mandar.
    pub fn a_medias(&self, cx: &App) -> bool {
        self.imagenes() > 0 || !self.escrito(cx).trim().is_empty()
    }

    /// En qué carpeta se trabaja y entre cuáles se puede elegir.
    pub fn pon_proyecto(&mut self, proyecto: Option<PathBuf>, proyectos: Vec<PathBuf>, cx: &mut Context<Self>) {
        self.proyectos = proyectos;
        if self.proyecto != proyecto {
            self.sugerencias.update(cx, |lista, cx| lista.cierra(cx));
            self.selector = None;
            self.under_way = None;
            self.runs.clear();
            // Those of the folder before would still be there to be pressed.
            self.viejas.clear();
        }
        self.proyecto = proyecto;
        self.mira_si_hay_copias(cx);
        self.lee_viejas(cx);
        self.pide_listas(cx);
        cx.notify();
    }

    /// Lo que sabe hacer aquí cada una de las elegidas, para tenerlo antes de empezar.
    fn pide_listas(&self, cx: &mut Context<Self>) {
        let Some(proyecto) = &self.proyecto else { return };
        for ia in self.quienes(cx) {
            Listas::pide(ia, proyecto, false, cx);
        }
    }

    pub fn lee_viejas(&mut self, cx: &mut Context<Self>) {
        self.repasa_si_hay_copias(cx);
        self.sees_what_it_runs(cx);
        self.sees_where_it_is(cx);
        let Some(proyecto) = self.proyecto.clone() else {
            self.viejas.clear();
            return;
        };
        let lee = cx.background_spawn({
            let proyecto = proyecto.clone();
            async move { historial::lista(&proyecto, VIEJAS) }
        });
        cx.spawn(async move |este, cx| {
            let viejas = lee.await;
            este.update(cx, |este, cx| {
                if este.proyecto.as_ref() == Some(&proyecto) {
                    if este.viejas.is_empty() && !viejas.is_empty() && !cx.reduce_motion() {
                        este.llegaron = Some(Instant::now());
                    }
                    este.viejas = viejas;
                    cx.notify();
                }
            })
            .ok();
        })
        .detach();
    }

    /// Lo que la lista de «/» y «@» necesita saber.
    fn para_la_lista(&self, cx: &App) -> Contexto {
        let con = self.quienes(cx);
        Contexto {
            carpeta: self.proyecto.clone(),
            ias: Instaladas::cuales(cx).into_iter().map(|ia| (ia, self.elegidas.contains(&ia))).collect(),
            otras: None,
            modo: self.modo.clone(),
            modos: modos_de(&con),
            modelo: self.la_que_elige_modelo(cx).map(|ia| (ia, self.modelo_de(ia, cx))),
            crew: self.proyecto.is_some(),
            con,
        }
    }

    fn mueve_la_eleccion(&mut self, paso: isize, window: &Window, cx: &mut Context<Self>) {
        if self.sugerencias.update(cx, |lista, cx| lista.mueve(paso, window, cx)) {
            cx.stop_propagation();
        }
    }

    fn intro(&mut self, intro: &Enter, window: &mut Window, cx: &mut Context<Self>) {
        if intro.shift {
            return;
        }
        // El Intro que elige de la lista, si se queda apretado, no manda el mensaje.
        let repetida = !self.tecla.nueva(Instant::now());
        if repetida || (!intro.secondary && self.sugerencias.update(cx, |lista, cx| lista.intro(window, cx))) {
            cx.stop_propagation();
        }
    }

    fn tabulador(&mut self, _: &IndentInline, window: &mut Window, cx: &mut Context<Self>) {
        if self.selector.is_some() {
            return;
        }
        // El que elige de la lista, si se queda apretado, no se va del cuadro.
        let nueva = self.tecla.nueva(Instant::now());
        if nueva && !self.sugerencias.update(cx, |lista, cx| lista.tabulador(window, cx)) && !self.takes_typed(window, cx) {
            window.focus_next(cx);
        }
        cx.stop_propagation();
    }

    fn escapa(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.sugerencias.update(cx, |lista, cx| lista.escapa(window, cx))
            || self.preparador.update(cx, |preparador, cx| preparador.dismiss(cx))
        {
            cx.stop_propagation();
            return;
        }
        let grey = self.grey_typed(window, cx);
        if self.typed.hide(grey, &self.entrada, window, cx) {
            cx.stop_propagation();
            cx.notify();
        }
    }

    /// The grey that finishes what is being typed.
    fn grey_typed(&self, window: &Window, cx: &App) -> Option<SharedString> {
        if self.selector.is_some() || self.copias.en_ello().is_some() || self.preparador.read(cx).is_working() {
            return None;
        }
        let project = self.proyecto.as_deref().unwrap_or(Path::new(""));
        self.typed.grey(&self.entrada, &self.sugerencias, project, window, cx)
    }

    fn takes_typed(&mut self, window: &mut Window, cx: &mut Context<Self>) -> bool {
        let Some(rest) = self.grey_typed(window, cx) else { return false };
        typed::take(&rest, &self.entrada, &self.sugerencias, window, cx)
    }

    fn takes_a_word(&mut self, _: &MoveToNextWord, window: &mut Window, cx: &mut Context<Self>) {
        let Some(rest) = self.grey_typed(window, cx) else { return };
        if typed::take(first_word(&rest), &self.entrada, &self.sugerencias, window, cx) {
            cx.stop_propagation();
        }
    }

    /// Las elegidas que de verdad están en este ordenador, en el orden en que se han elegido: al cambiar una por otra, la
    /// nueva se queda en su sitio.
    fn quienes(&self, cx: &App) -> Vec<Ia> {
        let esta = |ia: &Ia| *ia != Ia::Terminal && Instaladas::de(*ia, cx).is_some();
        self.elegidas.iter().copied().filter(esta).collect()
    }

    fn puede(&self, cx: &App) -> bool {
        self.proyecto.is_some() && !self.quienes(cx).is_empty() && self.copias.en_ello().is_none()
    }

    fn empieza(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let own = Own::typed(self.entrada.read(cx).value().trim()).filter(|_| self.adjuntos.is_empty());
        // The focus view is for the whole app: it starts no chat.
        if own == Some(Own::Focus) {
            self.vacia(window, cx);
            return FocusView::switch(cx);
        }
        if !self.puede(cx) {
            return;
        }
        // Asked again here: it may not have been looked at yet.
        if self.proyecto.as_ref().is_some_and(|folder| !crate::trust::asks(folder).is_empty()) {
            return self.sees_what_it_runs(cx);
        }
        let cuantas = self.quienes(cx).len();
        if self.copias.hay_que_esperar(cuantas, self.proyecto.as_deref()) {
            return cx.notify();
        }
        let texto = self.entrada.read(cx).value().trim().to_string();
        // Before choosing whom to send it to: no AI hears it.
        if let Some(prompt) = video_order(&texto) {
            cx.emit(AvisoLanzador::Video(prompt.to_string()));
            return self.vacia(window, cx);
        }
        // kiri's own are not messages: they are not offered again in grey.
        if let Some(project) = self.proyecto.as_ref().filter(|_| own.is_none()) {
            Sent::add(project, &texto, cx);
        }
        let recado = Recado { texto, adjuntos: self.adjuntos.clone() };
        let ias = self.quienes(cx).into_iter().map(|ia| Gusto::de(ia, &self.gustos)).collect();
        let en_copias = self.copias.van(cuantas, self.proyecto.as_deref());
        if en_copias {
            let preparing = if cuantas > 1 { t!("start.preparing_copies") } else { t!("start.preparing_copy") };
            self.va_por(preparing.into_owned(), cx);
        } else {
            self.vacia(window, cx);
        }
        cx.emit(AvisoLanzador::Empieza { ias, recado, en_copias });
    }

    fn elige(&mut self, ia: Ia, window: &mut Window, cx: &mut Context<Self>) {
        if self.elegidas.contains(&ia) {
            self.elegidas.retain(|otra| *otra != ia);
            self.deja_de_ir(ia, cx);
        } else {
            self.elegidas.push(ia);
        }
        self.van_otras(cx);
        // Puede haberse ido el botón del que colgaba la lista.
        if self.abierta(cx).is_some_and(|cual| !self.tiene_boton(cual, cx)) {
            self.cierra(window, cx);
        }
        self.pide_listas(cx);
        cx.emit(AvisoLanzador::Gustos);
        cx.notify();
    }

    /// Recién conectada, se empieza con ella.
    pub fn solo_con(&mut self, ia: Ia, cx: &mut Context<Self>) {
        for estaba in std::mem::replace(&mut self.elegidas, vec![ia]) {
            self.deja_de_ir(estaba, cx);
        }
        self.van_otras(cx);
        self.pide_listas(cx);
        cx.emit(AvisoLanzador::Gustos);
        cx.notify();
    }

    fn pon_la_numero(&mut self, n: usize, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(ia) = Instaladas::cuales(cx).get(n) {
            self.elige(*ia, window, cx);
        }
    }

    fn uso(&self, ia: Ia) -> Uso {
        Uso::sin_empezar(Gusto::de(ia, &self.gustos))
    }

    fn sabe(&self, ia: Ia, cx: &App) -> Arc<Capacidades> {
        let propias = if ia == Ia::KiriAgent {
            Listas::kiri_agent(cx)
        } else {
            self.proyecto.as_deref().and_then(|carpeta| Listas::de(ia, carpeta, cx)).unwrap_or_default()
        };
        Claves::sabe(ia, Gusto::de(ia, &self.gustos).clave_de.as_deref(), propias, cx)
    }

    /// The name of the model it runs with, for the "/" list.
    fn modelo_de(&self, ia: Ia, cx: &App) -> String {
        self.uso(ia).nombre(&self.sabe(ia, cx)).unwrap_or_else(|| default_label().into_owned())
    }

    /// El mismo, para su botón: ahí no se ve de qué IA es, y si no se sabe cuál es, se dice.
    fn letrero_de(&self, ia: Ia, cx: &App) -> String {
        let sin_saber = || el_de_siempre_de(ia);
        self.uso(ia).nombre(&self.sabe(ia, cx)).map_or_else(sin_saber, |nombre| quien_y_cual(ia, &nombre).1.to_string())
    }

    /// A cuál se lo cambia «/modelo»: a la primera de las elegidas que tenga ese botón.
    fn la_que_elige_modelo(&self, cx: &App) -> Option<Ia> {
        self.proyecto.as_ref()?;
        self.quienes(cx).into_iter().next()
    }

    /// Lo que enseña cada lista.
    fn para_elegir(&self, cual: Cual, cx: &App) -> Option<Para> {
        Some(match cual {
            Cual::Modelo(ia) => self.todos_los_modelos(Some(ia), cx),
            Cual::Quien => self.todos_los_modelos(None, cx),
            Cual::Modo => Para::Modo { puesto: self.modo.clone(), entre: modos_de(&self.quienes(cx)) },
            Cual::Carpeta => Para::Carpeta { entre: self.proyectos.clone(), esta: self.proyecto.clone() },
            // Eso es seguir un chat, y aquí aún no hay ninguno.
            Cual::Otras | Cual::Rol => return None,
        })
    }

    fn todos_los_modelos(&self, cambia: Option<Ia>, cx: &App) -> Para {
        Para::Todos {
            usos: Instaladas::cuales(cx).into_iter().map(|ia| self.uso(ia)).collect(),
            cambia,
            elegidas: self.quienes(cx),
            carpeta: self.proyecto.clone(),
        }
    }

    fn tiene_boton(&self, cual: Cual, cx: &App) -> bool {
        match cual {
            Cual::Modelo(ia) => self.elegidas.contains(&ia),
            Cual::Modo => !modos_de(&self.quienes(cx)).is_empty(),
            Cual::Quien | Cual::Carpeta => true,
            Cual::Otras | Cual::Rol => false,
        }
    }

    /// Qué lista está abierta.
    fn abierta(&self, cx: &App) -> Option<Cual> {
        self.selector.as_ref().map(|(selector, _)| selector.read(cx).cual())
    }

    /// Dónde cuelga la lista abierta, si es la de ese botón.
    fn percha(&self, de: impl Into<Cual>, cx: &App) -> Option<Percha> {
        self.selector.as_ref()?.0.read(cx).percha(de.into())
    }

    /// El botón abre su lista, con `pide` ya buscado, y si ya es la suya la que está abierta, la cierra.
    fn abre(&mut self, cual: impl Into<Cual>, pide: &str, window: &mut Window, cx: &mut Context<Self>) {
        let cual = cual.into();
        let estaba = self.abierta(cx) == Some(cual);
        self.cierra(window, cx);
        let Some(para) = self.para_elegir(cual, cx).filter(|_| !estaba) else { return };
        let selector = cx.new(|cx| Selector::nuevo(para, pide, window, cx));
        let oye = cx.subscribe_in(&selector, window, Self::oye_al_selector);
        self.selector = Some((selector, oye));
        self.sugerencias.update(cx, |lista, cx| lista.cierra(cx));
        cx.notify();
    }

    fn cierra(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some((selector, _)) = self.selector.take() else { return };
        // Si el teclado ya se ha ido a otra parte, allí se queda.
        if selector.focus_handle(cx).is_focused(window) {
            self.entrada.update(cx, |entrada, cx| entrada.focus(window, cx));
        }
        cx.notify();
    }

    /// La lista abierta, por debajo de su botón.
    fn selector_abierto(&self, cx: &mut Context<Self>) -> Option<impl IntoElement + use<>> {
        let (selector, _) = self.selector.as_ref()?;
        let para = self.para_elegir(selector.read(cx).cual(), cx)?;
        let cuadro = self.borde.sitio()?;
        Selector::flota(selector, para, |boton| Junto::al_cuadro(boton, cuadro), cx)
    }

    fn oye_al_selector(
        &mut self,
        _: &Entity<Selector>,
        aviso: &AvisoSelector,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        match aviso {
            AvisoSelector::Marca(ia) => return self.elige(*ia, window, cx),
            AvisoSelector::Piensa(gusto) => return self.elige_gusto(gusto, cx),
            AvisoSelector::Modelo(gusto) => self.pon_modelo(gusto, cx),
            // Sigue abierta: los modelos entre los que se elige son otros.
            AvisoSelector::Paga(gusto) => return self.paga_con(gusto, cx),
            AvisoSelector::Claves => cx.emit(AvisoLanzador::Claves),
            AvisoSelector::Conecta(ia, paso) => cx.emit(AvisoLanzador::Conecta(*ia, *paso)),
            AvisoSelector::Modo(modo) => self.pon_modo(modo, cx),
            AvisoSelector::Carpeta(ruta) => cx.emit(AvisoLanzador::Proyecto(ruta.clone())),
            AvisoSelector::OtraCarpeta => cx.emit(AvisoLanzador::OtraCarpeta),
            // Seguir con otra y elegir un papel solo se ofrecen en un chat.
            AvisoSelector::SigueCon(_) | AvisoSelector::Rol(_) | AvisoSelector::Pregunta(_) | AvisoSelector::Cierra => {}
        }
        self.cierra(window, cx);
    }

    /// El elegido en la lista. Si es de otra IA, va en el sitio de la que se estaba cambiando o, si no era ninguna, además
    /// de las que hay.
    fn pon_modelo(&mut self, gusto: &Gusto, cx: &mut Context<Self>) {
        let cambia = match self.abierta(cx) {
            Some(Cual::Modelo(ia)) => Some(ia),
            _ => None,
        };
        if cambia != Some(gusto.ia) {
            if let Some(sale) = cambia {
                self.deja_de_ir(sale, cx);
            }
            pon_en_su_sitio(&mut self.elegidas, cambia, gusto.ia);
            self.van_otras(cx);
            self.pide_listas(cx);
        }
        // A key that costs money lasts one thread, chosen in this list or in "How to pay".
        self.paga_con(gusto, cx);
        self.elige_gusto(gusto, cx);
    }

    /// Las elegidas ya no son las mismas: el modelo que propusiera kiri era para las de antes.
    fn van_otras(&self, cx: &mut Context<Self>) {
        self.preparador.update(cx, |preparador, cx| preparador.van_otras(&self.elegidas, cx));
    }

    /// Lo elige la persona: se queda para la próxima vez, aunque antes hubiera puesto otro kiri.
    fn elige_gusto(&mut self, gusto: &Gusto, cx: &mut Context<Self>) {
        self.antes_de_la_ayuda.take_if(|antes| antes.ia == gusto.ia);
        self.pon_gusto(gusto, cx);
    }

    fn pon_gusto(&mut self, gusto: &Gusto, cx: &mut Context<Self>) {
        self.gustos.retain(|otro| otro.ia != gusto.ia);
        self.gustos.push(gusto.clone());
        cx.emit(AvisoLanzador::Gustos);
        cx.notify();
    }

    fn pon_modo(&mut self, modo: &str, cx: &mut Context<Self>) {
        self.modo = modo.to_string();
        cx.emit(AvisoLanzador::Gustos);
        cx.notify();
    }

    fn suelta(&mut self, rutas: &ExternalPaths, window: &mut Window, cx: &mut Context<Self>) {
        for ruta in rutas.paths() {
            match Adjunto::de_archivo(ruta) {
                Some(imagen) => self.adjuntos.push(imagen),
                None => {
                    let dicho = format!("{} ", nombrado(&ruta.to_string_lossy().replace('\\', "/")));
                    self.entrada.update(cx, |entrada, cx| entrada.insert(dicho, window, cx));
                }
            }
        }
        cx.notify();
    }

    /// Uno de los elegidos: su modelo, que abre la lista para cambiarlo. Con varios, cada uno se puede quitar.
    fn uno(&self, n: usize, ia: Ia, varios: bool, cx: &mut Context<Self>) -> AnyElement {
        const ESQUINA: Pixels = px(7.);
        let (percha, sabe) = (self.percha(Some(ia), cx), self.sabe(ia, cx));
        let (por_uso, cobro) = (self.por_uso(ia, cx), self.cobro(ia, cx));
        let puede = || (cobro == Cobro::PuedeCobrar).then(|| t!("start.may_charge").into_owned());
        let uso = self.uso(ia);
        let letrero = self.letrero_de(ia, cx);
        let casa = Casa::de(ia, uso.va(&sabe).map(|(modelo, _)| modelo).or(uso.gusto.modelo.clone()).as_deref());
        let rule = uso.regla(&sabe).filter(|rule| !rule.pasos.is_empty());
        let has_effort = rule.is_some();
        let explica = por_uso.or_else(puede).unwrap_or_else(|| t!("start.goes_with", ai = ia.nombre()).into_owned());
        let modelo = Button::new(("modelo-de", n))
            .primary()
            // In a narrow column the name is cut: what it may cost, never.
            .flex_shrink_1()
            .min_w_0()
            .rounded(ButtonRounded::None)
            .rounded_l(ESQUINA)
            .when(!varios && !has_effort, |boton| boton.rounded_r(ESQUINA))
            .child(casa.logo(14., cx.t().de_marca_en_macizo(casa, cx.t().base())))
            .child(div().min_w_0().truncate().child(letrero.clone()))
            .children(uso.nivel(&sabe).map(|nivel| div().flex_none().opacity(0.6).child(nivel)))
            .children(cobro.puede_costar().then(|| en_macizo(cobro.dicho(), cx)))
            .children((cobro == Cobro::TokenPass).then(|| en_macizo(cobro.dicho(), cx)))
            .child(Icon::new(IconName::ChevronDown).size(px(13.)).flex_none())
            .accessibility_label(letrero.clone())
            .aria_expanded(percha.is_some())
            .when(percha.is_none(), |boton| boton.tooltip(explica))
            // Encima taparía la pregunta de arriba.
            .tooltip_placement(Placement::Bottom)
            .disabled(self.proyecto.is_none())
            .on_click(cx.listener(move |este, _, window, cx| este.abre(Some(ia), "", window, cx)));
        let line_color = cx.t().line();
        let effort_pill = rule.map(|rule| {
            let current = rule.en.map(|index| rule.pasos[index].valor);
            div()
                .h_flex()
                .flex_none()
                .items_center()
                .gap(px(1.))
                .p(px(2.))
                .rounded(px(8.))
                .border_1()
                .border_color(line_color)
                .children(rule.pasos.into_iter().map(|step| {
                    let on = current == Some(step.valor);
                    Button::new(SharedString::from(format!("start-effort-{n}-{}", step.valor)))
                        .xsmall()
                        .when(on, |boton| boton.primary())
                        .when(!on, |boton| boton.ghost())
                        .label(step.corto)
                        .tooltip(t!(step.explica))
                        .on_click(cx.listener(move |este, _, _, cx| {
                            let gusto = Gusto { esfuerzo: Some(step.valor.to_string()), ..este.uso(ia).gusto };
                            este.elige_gusto(&gusto, cx);
                        }))
                }))
        });
        let quita = varios.then(|| {
            Button::new(("quita", n))
                .primary()
                .rounded(ButtonRounded::None)
                .rounded_r(ESQUINA)
                .child(Icon::new(IconName::X).size(px(13.)))
                .accessibility_label(t!("start.remove", name = letrero).into_owned())
                .tooltip(t!("start.remove", name = letrero).into_owned())
                .tooltip_placement(Placement::Bottom)
                .on_click(cx.listener(move |este, _, window, cx| este.elige(ia, window, cx)))
        });
        colgador(percha, div().h_flex().gap(px(1.)).child(modelo).children(effort_pill).children(quita))
            .min_w_0()
            .max_w_full()
            .into_any_element()
    }

    /// Con qué modelos se empieza, y el botón de añadir otro o, sin ninguno, el de elegir el primero.
    fn quien(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let (percha, quienes) = (self.percha(None, cx), self.quienes(cx));
        let varios = quienes.len() > 1;
        let otro = Button::new("mas-ia")
            .map(|boton| if quienes.is_empty() { boton.outline() } else { boton.ghost() })
            .icon(Icon::new(IconName::Plus))
            .label(if quienes.is_empty() { t!("start.choose_model") } else { t!("start.compare") })
            .aria_expanded(percha.is_some())
            .on_click(cx.listener(|este, _, window, cx| este.abre(None, "", window, cx)));
        div()
            .h_flex()
            .flex_wrap()
            .gap_2()
            .min_h(px(30.))
            .opacity(self.entrance.entered())
            .children(quienes.into_iter().enumerate().map(|(n, ia)| self.uno(n, ia, varios, cx)))
            .when(Instaladas::se_sabe(cx), |fila| fila.child(colgador(percha, otro)))
    }

    fn pon_la_invitacion(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        /// Lo que deja el cuadro a los dos lados de la letra.
        const LADOS: Pixels = px(34.);
        let cabe = self.borde.sitio().map_or(Pixels::MAX, |cuadro| cuadro.size.width - LADOS);
        let con_agentes = self.quienes(cx).iter().any(|ia| !self.sabe(*ia, cx).agentes.is_empty());
        let measure = |texto: &SharedString| ancho_en_un_cuadro(texto, window);
        let dice = invita(&t!("start.describe"), &crate::i18n::current(), con_agentes, cabe, measure);
        if self.dice != dice {
            self.dice = dice.clone();
            self.entrada.update(cx, |entrada, cx| entrada.set_placeholder(dice, window, cx));
        }
    }

    fn cuadro(&self, window: &Window, cx: &mut Context<Self>) -> impl IntoElement {
        let t = cx.t();
        let enfocado = self.entrada.focus_handle(cx).is_focused(window);
        let quienes = self.quienes(cx);
        let letrero = match self.copias.en_ello() {
            Some(en_ello) => en_ello,
            None if quienes.len() > 1 => t!("start.begin_many", count = quienes.len()).into_owned(),
            None => t!("start.begin").into_owned(),
        };
        let grey = self.grey_typed(window, cx).map(|text| {
            deferred(Gris::nuevo(&self.entrada, text).then_key(t!("chat.box.tab_key").into_owned().into()))
        });
        let modo = self.tiene_boton(Cual::Modo, cx).then(|| {
            let percha = self.percha(Cual::Modo, cx);
            let boton = boton_de_modo(&self.modo, percha.is_some())
                .on_click(cx.listener(|este, _, window, cx| este.abre(Cual::Modo, "", window, cx)));
            colgador(percha, boton).flex_none()
        });
        div()
            .v_flex()
            .rounded(px(11.))
            .border_1()
            .border_color(if enfocado { t.line_strong() } else { t.line() })
            .bg(t.well())
            .when(!self.adjuntos.is_empty(), |caja| {
                caja.child(div().h_flex().flex_wrap().gap_2().px_3().pt_3().children(
                    self.adjuntos.iter().enumerate().map(|(ix, adjunto)| {
                        let open = cx.listener(move |este, _, window, cx| este.see(ix, window, cx));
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
            // While kiri works on it, what is written waits, dimmed.
            .child(div().px_1p5().pt_1().when(self.preparador.read(cx).is_working(), |wrap| wrap.opacity(0.45)).child(Textarea::new(&self.entrada).appearance(false).token(|token, _, _| named::label(token)).disabled(self.copias.en_ello().is_some()).on_paste({
                let este = cx.entity().downgrade();
                move |cosa, _, cx| {
                    este.update(cx, |este, cx| {
                        let imagenes = Adjunto::del_portapapeles(cosa);
                        let hay = !imagenes.is_empty();
                        este.adjuntos.extend(imagenes);
                        cx.notify();
                        hay
                    })
                    .unwrap_or(false)
                }
            })).children(grey))
            .child(
                div()
                    .h_flex()
                    .gap_1()
                    .px_2()
                    .pb_2()
                    .pt_1()
                    .child(a_la_izquierda().child(self.donde(cx)).children(modo))
                    .children(self.boton_de_ordenar(cx))
                    .child(
                        key_action(Button::new("empieza"), self.puede(cx), cx)
                            .small()
                            .label(letrero)
                            .on_click(cx.listener(|este, _, window, cx| este.empieza(window, cx))),
                    ),
            )
    }

    fn donde(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let explica = SharedString::from(t!("start.folder_hint"));
        let percha = self.percha(Cual::Carpeta, cx);
        let nombre = self.proyecto.as_deref().map_or_else(|| t!("start.choose_a_folder").into_owned(), nombre_de);
        // En una columna estrecha cede el nombre de la carpeta, y no cuánta mano se le da.
        let boton = Button::new("donde")
            .ghost()
            .small()
            .flex_initial()
            .min_w_0()
            .icon(Icon::new(IconName::Folder))
            .child(div().max_w(px(220.)).truncate().child(nombre))
            .accessibility_label(explica.clone())
            .aria_expanded(percha.is_some())
            .when(percha.is_none(), |boton| boton.tooltip(explica))
            .on_click(cx.listener(|este, _, window, cx| este.abre(Cual::Carpeta, "", window, cx)));
        colgador(percha, boton).flex().min_w_0()
    }

    /// Una sola línea de aviso, la que más importe.
    fn aviso(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        let t = cx.t();
        let quienes = self.quienes(cx);
        let fila = div().h_flex().flex_wrap().gap_2().text_sm().text_color(t.ink_muted());
        // En una columna estrecha sigue en la línea de abajo en vez de salirse.
        let frase = |texto: SharedString| div().flex_1().min_w(px(240.)).child(texto);
        if !Instaladas::se_sabe(cx) {
            return None;
        }
        if self.proyecto.is_none() {
            return Some(
                fila.child(t!("start.folder_first").into_owned())
                    .child(
                        Button::new("primera").primary()
                            .small()
                            .label(t!("start.choose_folder"))
                            .on_click(cx.listener(|_, _, _, cx| cx.emit(AvisoLanzador::OtraCarpeta))),
                    )
                    .into_any_element(),
            );
        }
        if quienes.is_empty() {
            if !self.elegidas.is_empty() || Instaladas::cuales(cx).is_empty() {
                let falta = t!("start.connect_first");
                let boton = Button::new("conecta").primary().small().label(t!("start.connect"));
                let boton = boton.on_click(cx.listener(|_, _, _, cx| cx.emit(AvisoLanzador::Conecta(None, None))));
                return Some(fila.child(boton).child(frase(falta.into())).into_any_element());
            }
            return Some(fila.child(frase(t!("start.choose_model_first").into())).into_any_element());
        }
        // Se sabe antes de mandar nada: mejor entrar ahora que después de haberlo escrito todo.
        let con_cuenta = |ia: &Ia| Gusto::de(*ia, &self.gustos).clave_de.is_none();
        let falta = |ia: &Ia| con_cuenta(ia) && Cuentas::como_esta(*ia, cx) == Situacion::FaltaEntrar;
        if let Some(ia) = quienes.iter().copied().find(falta) {
            let boton = Button::new("entra").small().outline().label(t!("start.sign_in"));
            let boton = boton.on_click(cx.listener(move |_, _, _, cx| {
                cx.emit(AvisoLanzador::Conecta(Some(ia), Some(Paso::Entra)));
            }));
            let falta = t!("start.sign_in_needed", ai = ia.nombre());
            let con_clave = self.o_con_la_de_windows(ia, cx);
            return Some(fila.child(frase(falta.into())).child(boton).children(con_clave).into_any_element());
        }
        if let Some(dicho) = no_lo_siguen(&self.modo, &quienes) {
            return Some(fila.child(frase(dicho.into())).into_any_element());
        }
        let prestada = quienes.contains(&Ia::Claude) && Instaladas::de(Ia::Claude, cx).is_some_and(|e| e.prestada);
        prestada.then(|| {
            fila.child(frase(t!("start.borrowed_claude").into()))
                .child(
                    Button::new("aparte")
                        .small()
                        .outline()
                        .label(t!("start.install_apart"))
                        .on_click(cx.listener(|_, _, _, cx| {
                            cx.emit(AvisoLanzador::Conecta(Some(Ia::Claude), Some(Paso::Instala)));
                        })),
                )
                .into_any_element()
        })
    }

    fn seguir(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        let (t, llegaron) = (cx.t(), self.llegaron);
        // La primera vez, además, entran con todo lo demás.
        let entrado = self.entrance.entered();
        let se_ve = move |ix: usize| {
            let lleva = llegaron.map_or(f32::MAX, |llegaron| llegaron.elapsed().as_secs_f32());
            motion::frena((lleva - ix as f32 * SIGUIENTE) / FILA).min(entrado)
        };
        (!self.viejas.is_empty()).then(|| {
            div()
                .v_flex()
                .pt_6()
                .child(
                    div()
                        .pb_1()
                        .text_sm()
                        .text_color(t.ink_muted())
                        .opacity(se_ve(0))
                        .child(t!("start.resume").into_owned()),
                )
                .children(self.viejas.iter().enumerate().map(|(ix, vieja)| {
                    let cuando = vieja.cuando.duration_since(UNIX_EPOCH).map_or(0, |d| d.as_secs());
                    let vieja = vieja.clone();
                    div()
                        .id(("vieja", ix))
                        .pulsable(vieja.titulo.clone())
                        .h_flex()
                        .gap_3()
                        .h(px(36.))
                        .mx(px(-10.))
                        .px(px(10.))
                        .rounded(px(7.))
                        .opacity(se_ve(ix + 1))
                        .cursor_pointer()
                        .hover(|fila| fila.bg(t.raised()))
                        .child(div().flex_1().min_w_0().truncate().child(vieja.titulo.clone()))
                        .child(div().flex_none().text_sm().text_color(t.ink_muted()).child(hace_en(cuando, &crate::i18n::current())))
                        .on_click(cx.listener(move |_, _, _, cx| cx.emit(AvisoLanzador::Sigue(vieja.clone()))))
                }))
                .into_any_element()
        })
    }
}

fn pon_en_su_sitio(elegidas: &mut Vec<Ia>, cambia: Option<Ia>, nueva: Ia) {
    if elegidas.contains(&nueva) {
        return;
    }
    match elegidas.iter_mut().find(|ia| Some(**ia) == cambia) {
        Some(sitio) => *sitio = nueva,
        None => elegidas.push(nueva),
    }
}

/// Lo elegido no lo siguen todas: que nadie crea que sí.
fn no_lo_siguen(modo: &str, quienes: &[Ia]) -> Option<String> {
    let que = t!(modo_con(modo).1);
    let preguntan: Vec<&str> =
        quienes.iter().filter(|ia| modo_para(**ia, modo) != modo).map(|ia| ia.nombre()).collect();
    let ais: Vec<String> = preguntan.iter().map(|name| name.to_string()).collect();
    let ais = crate::i18n::and(&ais, &crate::i18n::current());
    let dicho = match preguntan.len() {
        0 => return None,
        1 => t!("start.cannot_follow_one", mode = que, ais = ais),
        _ => t!("start.cannot_follow_many", mode = que, ais = ais),
    };
    Some(dicho.into_owned())
}

impl Lanzador {
    /// Opens large what is attached.
    fn see(&mut self, at: usize, window: &mut Window, cx: &mut Context<Self>) {
        let viewer = cx.new(|cx| Viewer::new(Adjunto::shown(&self.adjuntos), at, window, cx));
        // With nothing but what is in memory, the only thing it asks for is to be closed.
        let hears = cx.subscribe_in(&viewer, window, |this, viewer, _: &ViewerEvent, window, cx| {
            viewer.update(cx, |viewer, cx| viewer.leave(window, cx));
            this.viewer = None;
            this.tecla.nueva(Instant::now());
            cx.notify();
        });
        self.viewer = Some((viewer, hears));
        cx.notify();
    }
}

impl Render for Lanzador {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        if std::mem::take(&mut self.estreno) {
            self.entrance.begin(cx.reduce_motion());
        }
        if self.entrance.entering() {
            window.request_animation_frame();
        }
        let todas = FILA + SIGUIENTE * (VIEJAS + 1) as f32;
        self.llegaron = self.llegaron.filter(|llegaron| llegaron.elapsed().as_secs_f32() < todas);
        if self.llegaron.is_some() {
            window.request_animation_frame();
        }
        let entered = self.entrance.entered();
        let pair = Pair::that_fits(window.viewport_size().height, self.tall.get());
        let roomy = pair.is_some();
        let name = pair.map(|Pair { mascot, name, gap, block, glass: (glass_wide, glass_tall) }| {
            // With the finish clean there is nothing behind it: no gradients there either.
            let (mut glass, mut seal) = (None, None);
            if self.finish != Finish::Clean {
                let centered = |top: f32| div().absolute().left_0().right_0().top(px(top)).flex().justify_center();
                if cx.t() == ATLANTIC {
                    glass = Some(centered((block - glass_tall) / 2.).child(chassis::glass(glass_wide, glass_tall)));
                } else {
                    // Centered on the name, which is below the middle of the block, and painted before the mascot.
                    let top = (block + mascot + gap - SEAL) / 2.;
                    seal = Some(centered(top).opacity(0.7).child(smoke::seal(SEAL)));
                }
            }
            let risen = spring::comes_in("start-mascot-rise", self.entrance.entering(), window, cx);
            let mascot = MascotStatus::new("start-mascot", mascot::told(cx), px(mascot)).seen(entered);
            let mascot = div().flex_none().relative().top(px(RISE * (1. - risen))).child(mascot);
            let pair = div().relative().h(px(block)).v_flex().justify_center().items_center().gap(px(gap));
            pair.opacity(entered).children(glass).children(seal).child(mascot).child(brand::wordmark(name, cx))
        });
        let selector = self.selector_abierto(cx);
        self.pon_la_invitacion(window, cx);
        let borde = Some(self.borde.clone());
        div()
            .id("lanzador")
            .key_context("Lanzador")
            .size_full()
            .overflow_y_scroll()
            .on_prepaint({
                let tall = self.tall.clone();
                move |zone, window, _| {
                    if tall.replace(Some(zone.size.height)) != Some(zone.size.height) {
                        window.request_animation_frame();
                    }
                }
            })
            .on_action(cx.listener(|este, PonIa(n): &PonIa, window, cx| este.pon_la_numero(*n, window, cx)))
            .on_drop(cx.listener(Self::suelta))
            .capture_action(cx.listener(|este, _: &MoveUp, window, cx| este.mueve_la_eleccion(-1, window, cx)))
            .capture_action(cx.listener(|este, _: &MoveDown, window, cx| este.mueve_la_eleccion(1, window, cx)))
            .capture_action(cx.listener(Self::intro))
            .capture_action(cx.listener(Self::tabulador))
            .capture_action(cx.listener(Self::takes_a_word))
            .capture_action(cx.listener(|este, _: &Escape, window, cx| este.escapa(window, cx)))
            .on_action(cx.listener(|este, _: &Tidy, _, cx| este.que_lo_ordene(cx)))
            .on_key_up(cx.listener(|este, _, _, _| este.tecla.suelta()))
            .children(self.viewer.as_ref().map(|(viewer, _)| deferred(viewer.clone()).with_priority(2)))
            .child(
                div()
                    .v_flex()
                    .w_full()
                    .max_w(px(680.))
                    .mx_auto()
                    .px_6()
                    .map(|column| if roomy { column.pt(px(32.)) } else { column.pt(relative(0.1)) })
                    .pb_8()
                    .gap_4()
                    .children(name)
                    .child(
                        div()
                            .text_size(rems(1.85))
                            .line_height(rems(2.3))
                            .font_weight(FontWeight::SEMIBOLD)
                            .opacity(entered)
                            .child(t!("start.title").into_owned()),
                    )
                    .child(self.quien(cx))
                    .children(self.asks_for_trust(cx))
                    .child(colgador(borde, self.cuadro(window, cx)))
                    .children(self.tarjeta_de_ordenar(cx))
                    .children(self.las_copias(cx))
                    .children(self.where_it_is(cx))
                    .children(self.aviso(cx))
                    .children(self.seguir(cx)),
            )
            .child(self.sugerencias.clone())
            .children(selector)
    }
}


#[cfg(test)]
mod pruebas {
    use gpui_kit::px;

    use super::{Pair, no_lo_siguen, pon_en_su_sitio};
    use crate::ias::Ia;

    #[test]
    fn el_modelo_de_otra_ia_va_en_el_sitio_de_la_que_se_cambia() {
        let con = |cambia, nueva| {
            let mut elegidas = vec![Ia::Claude, Ia::Codex];
            pon_en_su_sitio(&mut elegidas, cambia, nueva);
            elegidas
        };
        assert_eq!(con(Some(Ia::Claude), Ia::OpenCode), [Ia::OpenCode, Ia::Codex]);
        assert_eq!(con(Some(Ia::Claude), Ia::Claude), [Ia::Claude, Ia::Codex]);
        assert_eq!(con(None, Ia::Grok), [Ia::Claude, Ia::Codex, Ia::Grok]);
        // No hay dos veces la misma.
        assert_eq!(con(Some(Ia::Claude), Ia::Codex), [Ia::Claude, Ia::Codex]);
    }


    #[test]
    fn less_room_never_gives_a_larger_block_over_the_title() {
        let block = |window: u16, panel: u16| {
            Pair::that_fits(px(window.into()), Some(px(panel.into()))).map_or(0., |pair| pair.block)
        };
        for window in (400..1100).step_by(3) {
            for panel in (200..1000).step_by(3) {
                let here = block(window, panel);
                assert!(here <= block(window + 3, panel) && here <= block(window, panel + 3), "{window} by {panel}");
            }
        }
    }

    #[test]
    fn se_dice_quien_no_sigue_lo_que_se_ha_elegido() {
        let dice = |modo, quienes: &[Ia]| no_lo_siguen(modo, quienes).unwrap_or_default();
        let (claude, copilot, antigravity) = (Ia::Claude, Ia::Copilot, Ia::Antigravity);
        assert_eq!(dice("plan", &[claude, copilot]), "You chose \"Plan only\", and Copilot can't do that: it asks first.");
        assert_eq!(dice("plan", &[copilot]), "You chose \"Plan only\", and Copilot can't do that: it asks first.");
        assert_eq!(
            dice("acceptEdits", &[copilot, Ia::Grok, antigravity]),
            "You chose \"Edit without asking\", and Copilot and Grok can't do that: they ask first."
        );
        // Que no pregunten nada vale para todas: contesta kiri.
        assert_eq!(dice("bypassPermissions", &[claude, copilot, antigravity]), "");
        // Antigravity sí sabe planear, y editar sin preguntar.
        assert_eq!(dice("plan", &[claude, antigravity]), "");
        // Lo de siempre no hay que explicarlo, ni un botón que no está.
        assert_eq!(dice("default", &[claude, copilot, antigravity]), "");
        assert_eq!(dice("plan", &[antigravity]), "");
        // "Ask only if risky" is Claude's alone: the others ask first.
        assert_eq!(dice("auto", &[claude]), "");
        assert_eq!(
            dice("auto", &[claude, Ia::Codex]),
            "You chose \"Ask only if risky\", and Codex can't do that: it asks first."
        );
    }
}
