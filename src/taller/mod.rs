//! El taller: la ventana entera. Sabe qué hilos hay, dónde está cada cosa en la mesa y qué se
//! guarda de una vez para otra.

mod after_restart;
mod archivos;
mod at_work;
mod ayuda;
mod barra;
mod carry;
mod choose;
mod comparar;
mod copias;
mod crew;
mod crew_panel;
mod cuentas;
mod discord;
mod esquema;
mod huecos;
mod lateral;
mod lo_dicho;
mod movil;
mod pestanas;
mod preguntar;
mod rail;
mod principio;
mod rastreo;
mod repetidas;
mod rest;
mod revisar;
#[cfg_attr(not(feature = "studio"), path = "no_studio.rs")]
mod studio;
mod text_size;
mod tray;
mod tu_sistema;
mod updates;

use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::sync::Arc;
use std::time::Duration;

use gpui_kit::component::dialog::DialogButtonProps;
use gpui_kit::component::input::InputState;
use gpui_kit::component::notification::Notification;
use gpui_kit::component::resizable::{ResizableState, h_resizable, resizable_panel};
use gpui_kit::component::{StyledExt as _, WindowExt as _};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;
use rust_i18n::t;

use crate::arbol::{Arbol, Renglon};
use crate::archivo::{Archivo, AvisoArchivo, Punto};
use crate::ayuda::{Ayuda, PanelAyuda};
use crate::cambios::{AvisoCambios, Cambios, Revision};
use crate::chassis;
use crate::claves::Claves;
use crate::capas;
use crate::conversacion::{Aparte, AvisoHilo, Conversacion, DecepticonDockerHost, FocusView, Hoja, Recado, modo_para, modos};
use crate::copias::{Copia, Copias};
use crate::cuentas::Panel;
use crate::dicho::Leido;
use crate::discord::Discord;
use crate::esquema::Esquema;
use crate::gasto;
use crate::guardado::{self, Cuaderno, Finish, Gusto, HiloGuardado, HuecoGuardado, Memoria, Tema};
use crate::hilo::Estado;
use crate::historial::Vieja;
use crate::ias::{Ia, Instaladas};
use crate::lanzador::{AvisoLanzador, Lanzador};
use crate::handoff::at_work::Book;
use crate::handoff::when::Setting;
use crate::lleno::Tope;
use crate::mesa::{Donde, Mesa, reparte};
use crate::motion;
use crate::motor::Limite;
use crate::paleta::{AvisoPaleta, Eleccion, Paleta};
use crate::pestanas::{Juntos, Pestanas};
use crate::piezas::ahora;
use crate::rastreo::Rastreo;
use crate::repo::{self, Foto};
use crate::selector::Selector;
use crate::tema::{self, ConTintes as _, Tintes};
use crate::studio::{SeeStudio, Studio, SwitchGateway};
use crate::terminal::{AvisoTerminal, Terminal};
use crate::tu_sistema::PanelSistema;
use crate::ventana::Ventana;
use archivos::Lista;
use comparar::Comparar;
use copias::EnMarcha;
use pestanas::{PestanaAnterior, PestanaSiguiente, Tira};
use repetidas::Repetidas;
pub use updates::CameBack;

actions!(
    kiri,
    [
        AlPrincipio,
        Escapa,
        HiloNuevo,
        TerminalNuevo,
        AbrePaleta,
        BuscaArchivo,
        BuscaEnTodos,
        CierraHueco,
        MuestraLateral,
        VeCambios,
        VeEsquema,
        Siguiente,
        Anterior,
        AlQueEspera,
        LetraMas,
        LetraMenos,
        TextNormal,
        MueveDerecha,
        MueveIzquierda,
    ]
);

/// Ir al hueco número tal, contando desde la izquierda.
#[derive(Clone, PartialEq, Action)]
#[action(namespace = kiri, no_json)]
pub struct Hueco(pub usize);

pub fn teclas() -> Vec<KeyBinding> {
    let mut teclas = vec![
        KeyBinding::new("alt-home", AlPrincipio, None),
        KeyBinding::new("escape", Escapa, Some("kiri")),
        KeyBinding::new("ctrl-k", AbrePaleta, None),
        KeyBinding::new("ctrl-shift-p", AbrePaleta, None),
        KeyBinding::new("ctrl-p", BuscaArchivo, None),
        KeyBinding::new("ctrl-shift-f", BuscaEnTodos, None),
        KeyBinding::new("ctrl-n", HiloNuevo, None),
        KeyBinding::new("ctrl-shift-n", HiloNuevo, None),
        KeyBinding::new("ctrl-shift-t", TerminalNuevo, None),
        KeyBinding::new("ctrl-w", CierraHueco, None),
        KeyBinding::new("ctrl-shift-w", CierraHueco, None),
        KeyBinding::new("ctrl-b", MuestraLateral, None),
        KeyBinding::new("ctrl-shift-b", MuestraLateral, None),
        KeyBinding::new("ctrl-shift-g", VeCambios, None),
        KeyBinding::new("ctrl-shift-e", VeEsquema, None),
        #[cfg(feature = "studio")]
        KeyBinding::new("ctrl-shift-m", SeeStudio, None),
        KeyBinding::new("ctrl-tab", Siguiente, None),
        KeyBinding::new("ctrl-shift-tab", Anterior, None),
        KeyBinding::new("ctrl-j", AlQueEspera, None),
        KeyBinding::new("ctrl-shift-j", AlQueEspera, None),
        KeyBinding::new("ctrl-+", LetraMas, None),
        KeyBinding::new("ctrl-=", LetraMas, None),
        KeyBinding::new("ctrl--", LetraMenos, None),
        KeyBinding::new("ctrl-0", TextNormal, None),
        KeyBinding::new("ctrl-alt-right", MueveDerecha, None),
        KeyBinding::new("ctrl-alt-left", MueveIzquierda, None),
        KeyBinding::new("ctrl-s", crate::archivo::Guardar, Some("Archivo")),
    ];
    teclas.extend(archivos::teclas());
    teclas.extend(pestanas::teclas());
    const NUMEROS: [&str; 9] = ["ctrl-1", "ctrl-2", "ctrl-3", "ctrl-4", "ctrl-5", "ctrl-6", "ctrl-7", "ctrl-8", "ctrl-9"];
    teclas.extend(NUMEROS.iter().enumerate().map(|(n, tecla)| KeyBinding::new(tecla, Hueco(n), None)));
    // Dentro de un terminal estas son del programa; con mayúsculas siguen siendo de kiri.
    teclas.extend(
        ["ctrl-p", "ctrl-n", "ctrl-w", "ctrl-b", "ctrl-j"]
            .map(|tecla| KeyBinding::new(tecla, NoAction {}, Some("Terminal"))),
    );
    teclas
}

enum Vivo {
    Charla(Entity<Conversacion>),
    Terminal { ventana: Entity<Terminal>, estado: Estado },
}

#[derive(Clone)]
enum Puesto {
    Lanzador(Entity<Lanzador>),
    Hilo(u64),
    Archivos(Pestanas<Entity<Archivo>>, Tira),
    Cambios(PathBuf, Entity<Cambios>),
    /// The shots of that project.
    #[cfg_attr(not(feature = "studio"), allow(dead_code))]
    Studio(PathBuf, Entity<Studio>),
    /// Los agentes de ese hilo.
    Esquema(u64, Entity<Esquema>),
    /// Asking which chat goes there. It holds where the keyboard goes in it.
    Choose(FocusHandle),
}

impl Puesto {
    fn es_el_lanzador(&self) -> bool {
        matches!(self, Self::Lanzador(_))
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Vista {
    Hilos,
    Archivos,
    Buscar,
}

pub struct Taller {
    /// The handoffs of the agent crew under way, and those that wait to start, each with who asked.
    crew_pending: HashMap<u64, crew::Pending>,
    crew_waiting: Vec<(u64, crate::conversacion::Ask)>,
    /// "Agent crew", while it is open.
    crew_panel: Option<crew_panel::CrewPanel>,
    memoria: Memoria,
    cuaderno: Cuaderno,
    vivos: HashMap<u64, Vivo>,
    mesa: Mesa<Puesto>,
    /// Los hilos por los que se ha pasado; el último, al final.
    mirados: Vec<u64>,
    /// Es siempre el mismo, en la mesa o encima de ella: lo que se deja a medio escribir no se pierde de vista.
    lanzador: Option<Entity<Lanzador>>,
    repetidas: Repetidas<Option<WeakFocusHandle>>,
    cuerpo: Entity<ResizableState>,
    anchos: Entity<ResizableState>,
    /// Si no caben todas las columnas, la mesa corre de lado; y corre sola hasta la que se acaba de elegir.
    corre: ScrollHandle,
    a_la_vista: bool,
    altos: HashMap<u64, Entity<ResizableState>>,
    /// The panels just added to the table, until they are first drawn: those come in moving.
    coming: HashSet<u64>,
    vista: Vista,
    arbol: Arbol,
    archivos: Arc<Vec<String>>,
    abiertas: HashSet<String>,
    renglones: Rc<Vec<Renglon>>,
    lista: Lista,
    foto: Option<Foto>,
    /// La copia del proyecto en la que trabaja el hilo que se mira: sus archivos y sus cambios son los de ella.
    en_copia: Option<Copia>,
    /// Las copias que se comparan, encima de la mesa.
    comparando: Option<Comparar>,
    /// Lo que se está haciendo con las copias: hasta que acabe no se empieza otra cosa con ellas.
    moviendo: Option<EnMarcha>,
    plegados: HashSet<PathBuf>,
    enteros: HashSet<PathBuf>,
    renombra: Option<(u64, Entity<InputState>, Subscription)>,
    paleta: Option<(Entity<Paleta>, Subscription)>,
    /// "Text size", while it is open.
    text_size: Option<text_size::TextSize>,
    /// The "Agents" window, over everything.
    tus_ias: Option<(Entity<Panel>, Subscription)>,
    /// «kiri te ayuda», igual.
    ayuda: Option<(Entity<PanelAyuda>, Subscription)>,
    /// «Tu sistema», igual.
    tu_sistema: Option<(Entity<PanelSistema>, Subscription)>,
    /// kiri en el móvil: apagado, si no se dice otra cosa.
    movil: movil::ConElMovil,
    /// Los títulos de los chats que ya había, mientras se ponen.
    titula: Task<()>,
    rastreo: Option<(Entity<Rastreo>, Subscription)>,
    /// Lo que el buscador ya ha leído de las conversaciones.
    leido: Arc<Leido>,
    /// La lista de las carpetas, la que cuelga de la barra.
    carpetas: Option<(Entity<Selector>, Subscription)>,
    /// Usage windows per AI and named account: two accounts of Claude never share a bar.
    limites: HashMap<(Ia, Option<String>), Vec<Limite>>,
    /// El detalle de lo gastado, mientras está abierto.
    gasto: Option<(Entity<gasto::Detalle>, Subscription)>,
    /// Sin número de aplicación, nadie.
    discord: Option<Discord>,
    /// Hay un reloj en marcha contando los segundos.
    late: bool,
    mirando: bool,
    /// Ha cambiado algo mientras se miraba: hay que volver a mirar.
    mirar_luego: bool,
    hay_que_guardar: bool,
    activa: bool,
    foco: FocusHandle,
    suscripciones: Vec<Subscription>,
    /// The window out of sight, with everything going on.
    tray: tray::InTray,
    /// Where what is carried with the mouse would land, if it is over a panel.
    landing: Option<carry::Landing>,
    /// A new version of kiri: looked for, offered, downloaded.
    updater: updates::Updater,
}

/// Si la ventana es la que tiene delante la persona. En las pruebas va fuera de la pantalla, y el guion puede decir que sí.
fn esta_delante(window: &Window) -> bool {
    window.is_window_active() || (cfg!(feature = "manejo") && std::env::var_os("KIRI_DELANTE").is_some())
}

impl Taller {
    pub fn nuevo(
        cuaderno: Cuaderno,
        mut memoria: Memoria,
        abre: Vec<PathBuf>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        // Whatever is new in the window itself can be seen in its panes too: then they are all made again.
        let itself = cx.entity();
        cx.observe(&itself, |_, _, cx| capas::all_again(cx)).detach();
        // Un terminal suelto no se puede retomar: lo que tenía dentro se fue con él.
        memoria.hilos.retain(|hilo| hilo.ia != Ia::Terminal);
        // Un kiri de antes no sabe de copias, y las apunta como una carpeta más.
        memoria.proyectos.retain(|proyecto| proyecto.is_dir() && Copias::de(proyecto, cx).is_none());
        memoria.proyecto = memoria.proyecto.map(|proyecto| Copias::proyecto_de(&proyecto, cx).to_path_buf());
        for carpeta in abre.into_iter().filter(|carpeta| carpeta.is_dir()) {
            if !memoria.proyectos.contains(&carpeta) {
                memoria.proyectos.push(carpeta.clone());
            }
            memoria.proyecto = Some(carpeta);
        }
        if memoria.proyecto.as_ref().is_none_or(|proyecto| !memoria.proyectos.contains(proyecto)) {
            memoria.proyecto = memoria.proyectos.first().cloned();
        }
        #[cfg(feature = "studio")]
        crate::studio::allows_gateway(memoria.studio_gateway);
        cx.set_global(memoria.avisa_al);
        cx.set_global(memoria.refresh);
        cx.set_global(FocusView(memoria.focus_view));
        cx.set_global(DecepticonDockerHost(memoria.decepticon_docker_host));
        cx.set_global(memoria.ayuda.clone());
        Claves::abre(&memoria.proveedores, cx);
        let mesa = std::mem::take(&mut memoria.mesa);
        let mut este = Self {
            memoria,
            cuaderno,
            vivos: HashMap::new(),
            mesa: Mesa::default(),
            mirados: vec![],
            lanzador: None,
            repetidas: Repetidas::default(),
            cuerpo: cx.new(|_| ResizableState::default()),
            anchos: cx.new(|_| ResizableState::default()),
            corre: ScrollHandle::new(),
            a_la_vista: true,
            altos: HashMap::new(),
            coming: HashSet::new(),
            vista: Vista::Hilos,
            arbol: Arbol::default(),
            archivos: Arc::default(),
            abiertas: HashSet::new(),
            renglones: Rc::default(),
            lista: Lista::nueva(cx),
            foto: None,
            en_copia: None,
            comparando: None,
            moviendo: None,
            plegados: HashSet::new(),
            enteros: HashSet::new(),
            renombra: None,
            paleta: None,
            text_size: None,
            tus_ias: None,
            ayuda: None,
            crew_pending: Default::default(),
            crew_waiting: vec![],
            crew_panel: None,
            tu_sistema: None,
            movil: movil::ConElMovil::default(),
            titula: Task::ready(()),
            rastreo: None,
            leido: Arc::new(Leido::en(&guardado::sitio())),
            carpetas: None,
            limites: HashMap::new(),
            gasto: None,
            discord: Discord::abre(),
            late: false,
            mirando: false,
            mirar_luego: false,
            hay_que_guardar: false,
            activa: esta_delante(window),
            foco: cx.focus_handle(),
            suscripciones: vec![],
            tray: Default::default(),
            landing: None,
            updater: Default::default(),
        };
        este.pon_tema(window, cx);
        este.wakes_the_shots(cx);
        cx.observe(&este.cuerpo, |_, _, cx| cx.notify()).detach();
        cx.observe(&este.anchos, |_, _, cx| cx.notify()).detach();
        este.repone_la_mesa(mesa, window, cx);
        este.suscripciones = vec![
            Self::vigila_las_repetidas(cx),
            Self::esc_lets_go(cx),
            cx.observe_window_activation(window, Self::ventana_activa),
            cx.observe_window_bounds(window, |este, window, cx| {
                este.memoria.ventana = Some(Ventana::de(window.window_bounds()));
                este.guarda(cx);
            }),
            cx.observe_window_appearance(window, |este, window, cx| este.pon_tema(window, cx)),
            cx.observe_global::<Instaladas>(|_, cx| cx.notify()),
            cx.observe_global::<Tope>(|este, cx| {
                este.memoria.avisa_al = Tope::puesto(cx);
                este.guarda(cx);
            }),
            cx.observe_global::<Setting>(|este, cx| {
                este.memoria.refresh = Setting::get(cx);
                este.guarda(cx);
            }),
            cx.observe_global::<FocusView>(|este, cx| {
                este.memoria.focus_view = FocusView::is_on(cx);
                este.guarda(cx);
            }),
            cx.observe_global::<Claves>(|este, cx| {
                este.memoria.proveedores = Claves::apuntados(cx);
                este.guarda(cx);
            }),
            cx.observe_global::<Ayuda>(|este, cx| {
                este.memoria.ayuda = Ayuda::puesta(cx);
                este.guarda(cx);
            }),
            cx.on_app_quit(|este, cx| {
                este.se_despide(cx);
                if let Some(desk) = cx.try_global::<crate::tray::WindowsDesk>() {
                    desk.gone();
                }
                async {}
            }),
        ];
        let taller = cx.entity().downgrade();
        window.on_window_should_close(cx, move |window, cx| {
            taller.update(cx, |este, cx| este.puede_cerrarse(window, cx)).unwrap_or(true)
        });
        cx.on_system_notification_response({
            let taller = cx.entity().downgrade();
            let ventana = window.window_handle();
            move |respuesta, cx| {
                ventana
                    .update(cx, |_, window, cx| {
                        taller.update(cx, |este, cx| este.opens_from_a_notice(&respuesta.tag, window, cx)).ok();
                    })
                    .ok();
            }
        });
        este.listens_to_the_tray(window, cx);
        este.mira_las_ias(cx);
        este.mira_las_cuentas(cx);
        este.repasa_las_copias(window, cx);
        este.reads_what_was_sent(cx);
        este.refresca(window, cx);
        este.cuenta(cx);
        este.cuenta_en_discord(cx);
        este.watches_idle_chats(cx);
        if let Some(aviso) = cx.default_global::<Copias>().aviso() {
            este.avisa(Notification::error(aviso).autohide(false), cx);
        }
        if let Some(aviso) = cx.default_global::<Revision>().aviso() {
            este.avisa(Notification::error(aviso).autohide(false), cx);
        }
        // With the chats on the table back. What was asked for goes first: those it names get nothing else.
        let named = este.picks_up_after_restart(window, cx);
        este.picks_up_what_was_cut(&named, window, cx);
        este.starts_updating(window, cx);
        // What kiri opens with is simply there: nothing moves.
        este.coming.clear();
        este
    }

    fn repone_la_mesa(&mut self, mesa: Vec<Vec<HuecoGuardado>>, window: &mut Window, cx: &mut Context<Self>) {
        for columna in mesa {
            let mut donde = Donde::AlLado;
            for hueco in columna {
                let puesto = match hueco {
                    HuecoGuardado::Hilo(id) if self.guardado(id).is_some() => {
                        self.despierta(id, window, cx);
                        Puesto::Hilo(id)
                    }
                    HuecoGuardado::Archivo(ruta) => {
                        let juntos = Juntos::con(&ruta, &self.memoria.pestanas, Path::is_file);
                        let puesto = juntos.and_then(|juntos| self.repone_las_pestanas(juntos, window, cx));
                        let Some(puesto) = puesto else { continue };
                        puesto
                    }
                    HuecoGuardado::Cambios(proyecto) if proyecto.is_dir() => {
                        Puesto::Cambios(proyecto.clone(), self.nuevos_cambios(proyecto, window, cx))
                    }
                    HuecoGuardado::Studio(proyecto) if proyecto.is_dir() => {
                        let Some(puesto) = self.saved_studio(proyecto, window, cx) else { continue };
                        puesto
                    }
                    _ => continue,
                };
                self.mesa.pone(puesto, donde);
                donde = Donde::Debajo;
            }
        }
        if self.mesa.cuantos() == 0 {
            let lanzador = self.el_lanzador(window, cx);
            self.mesa.pone(Puesto::Lanzador(lanzador), Donde::Aqui);
        }
        let primero = self.mesa.huecos().next().map(|hueco| hueco.id);
        if let Some(id) = primero {
            self.enfoca(id, window, cx);
        }
    }

    // -----------------------------------------------------------------------------------------
    // Lo que se guarda

    fn guardado(&self, id: u64) -> Option<&HiloGuardado> {
        self.memoria.hilos.iter().find(|hilo| hilo.id == id)
    }

    fn guardado_mut(&mut self, id: u64) -> Option<&mut HiloGuardado> {
        self.memoria.hilos.iter_mut().find(|hilo| hilo.id == id)
    }

    /// Toggles the opt-in defensive localhost-only Docker bridge for `decepticon mcp serve`.
    pub(super) fn toggle_decepticon_docker_host(&mut self, cx: &mut Context<Self>) {
        self.memoria.decepticon_docker_host = !self.memoria.decepticon_docker_host;
        cx.set_global(DecepticonDockerHost(self.memoria.decepticon_docker_host));
        self.guarda(cx);
    }

    /// Whether the studio may buy from the unofficial provider.
    fn switches_gateway(&mut self, _: &SwitchGateway, window: &mut Window, cx: &mut Context<Self>) {
        self.memoria.studio_gateway = !self.memoria.studio_gateway;
        #[cfg(feature = "studio")]
        crate::studio::allows_gateway(self.memoria.studio_gateway);
        self.guarda(cx);
        window.refresh();
    }

    /// Se escribe un momento después, para no hacerlo en cada letra.
    fn guarda(&mut self, cx: &mut Context<Self>) {
        cx.notify();
        if std::mem::replace(&mut self.hay_que_guardar, true) {
            return;
        }
        cx.spawn(async move |este, cx| {
            cx.background_executor().timer(Duration::from_millis(600)).await;
            este.update(cx, |este, cx| este.escribe(cx)).ok();
        })
        .detach();
    }

    /// Devuelve si hay algo que contar: entonces la ventana no se puede cerrar aún, porque no se vería.
    fn escribe(&mut self, cx: &mut Context<Self>) -> bool {
        self.hay_que_guardar = false;
        self.memoria.mesa = self
            .mesa
            .columnas()
            .iter()
            .map(|columna| columna.huecos.iter().filter_map(|hueco| para_guardar(&hueco.cosa, cx)).collect::<Vec<_>>())
            .filter(|columna| !columna.is_empty())
            .collect();
        self.keeps_unshown_studios(cx);
        let pestanas = self.los_archivos().map(|(_, pestanas)| pestanas);
        self.memoria.pestanas =
            pestanas.filter_map(|suyas| Juntos::de(suyas, |archivo| archivo.read(cx).ruta.clone())).collect();
        // Lo que se deja a medio escribir está ahí al volver a abrir kiri.
        for hilo in &mut self.memoria.hilos {
            if let Some(Vivo::Charla(charla)) = self.vivos.get(&hilo.id) {
                hilo.borrador = charla.read(cx).escrito(cx);
            }
        }
        if let Some(lanzador) = &self.lanzador {
            self.memoria.borrador = lanzador.read(cx).escrito(cx);
        }
        self.cuaderno.guarda(&self.memoria);
        self.cuenta_en_discord(cx);
        self.cuenta(cx)
    }

    /// Antes de cerrarse guarda todo, también lo que esté a medias.
    fn se_despide(&mut self, cx: &mut Context<Self>) -> bool {
        for vivo in self.vivos.values() {
            if let Vivo::Charla(charla) = vivo {
                charla.read(cx).guarda_a_medias();
            }
        }
        self.escribe(cx)
    }

    /// Enseña lo que le haya pasado a la memoria: que estaba rota, que no se deja leer o escribir.
    fn cuenta(&mut self, cx: &mut Context<Self>) -> bool {
        let Some(aviso) = self.cuaderno.aviso() else { return false };
        self.avisa(Notification::error(aviso).autohide(false), cx);
        true
    }

    /// Un momento después: mientras se abre o se cierra, la ventana no tiene dónde ponerlo.
    fn avisa(&self, aviso: Notification, cx: &mut Context<Self>) {
        let este = cx.entity_id();
        cx.defer(move |cx| {
            cx.with_window(este, |window, cx| window.push_notification(aviso, cx));
        });
    }

    // -----------------------------------------------------------------------------------------
    // Los hilos

    /// Lo pone en marcha si aún no lo está: crea su conversación o abre su terminal.
    fn despierta(&mut self, id: u64, window: &mut Window, cx: &mut Context<Self>) -> bool {
        if self.vivos.contains_key(&id) {
            return true;
        }
        let Some(hilo) = self.guardado(id).cloned() else { return false };
        if hilo.ia.conversa() {
            let charla = cx.new(|cx| Conversacion::nueva(hilo, window, cx));
            cx.observe(&charla, |_, charla, cx| capas::chat_changed(charla.entity_id(), cx)).detach();
            cx.subscribe_in(&charla, window, move |este, charla, aviso, window, cx| {
                este.oye_la_charla(id, charla, aviso, window, cx);
            })
            .detach();
            self.vivos.insert(id, Vivo::Charla(charla));
            return true;
        }
        match Terminal::abre(hilo.proyecto, cx) {
            Ok(ventana) => {
                cx.subscribe_in(&ventana, window, move |este, _, aviso: &AvisoTerminal, window, cx| {
                    este.oye_el_terminal(id, aviso, window, cx);
                })
                .detach();
                self.vivos.insert(id, Vivo::Terminal { ventana, estado: Estado::Quieta });
                true
            }
            Err(error) => {
                self.avisa(Notification::error(t!("panel.no_terminal", error = error)), cx);
                false
            }
        }
    }

    fn oye_la_charla(
        &mut self,
        id: u64,
        charla: &Entity<Conversacion>,
        aviso: &AvisoHilo,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        match aviso {
            AvisoHilo::Cambia => {
                let nuevo = charla.read(cx).hilo.clone();
                if let Some(hilo) = self.guardado_mut(id) {
                    *hilo = nuevo;
                }
                self.guarda(cx);
                self.watches_away(id, charla, window, cx);
            }
            AvisoHilo::Estado(estado) => {
                self.ha_cambiado(id, *estado, window, cx);
                if !charla.read(cx).trabaja() {
                    self.refresca(window, cx);
                }
                self.crew_hears(id, *estado, window, cx);
            }
            AvisoHilo::Limites(limites) => {
                let hilo = &charla.read(cx).hilo;
                let key = (hilo.ia, hilo.account.clone());
                // Cada mensaje trae solo las ventanas que ha tocado.
                let sabidos = self.limites.entry(key).or_default();
                for nuevo in limites {
                    match sabidos.iter_mut().find(|limite| limite.nombre == nuevo.nombre) {
                        Some(limite) => *limite = nuevo.clone(),
                        None => sabidos.push(nuevo.clone()),
                    }
                }
                cx.notify();
            }
            AvisoHilo::Pide(ia, paso) => self.da_el_paso(*ia, *paso, cx),
            AvisoHilo::Conecta(ia, paso) => self.abre_tus_ias(*ia, *paso, window, cx),
            AvisoHilo::Claves => self.abre_las_claves(window, cx),
            AvisoHilo::Archivo(ruta, punto) => self.abre_archivo(ruta.clone(), *punto, window, cx),
            AvisoHilo::Esquema => self.ve_la_hoja(id, Hoja::Esquema, window, cx),
            AvisoHilo::EsquemaAlLado => self.abre_el_esquema(id, window, cx),
            AvisoHilo::SigueCon(ia, recado) => self.sigue_con(*ia, recado, id, window, cx),
            AvisoHilo::Aparte(aparte) => self.sigue_aparte(aparte, id, window, cx),
            AvisoHilo::NoSale => {
                self.avisa(Notification::warning(t!("panel.message_gone")), cx);
            }
            AvisoHilo::VeCambios => self.ensena_lo_ultimo(id, window, cx),
            AvisoHilo::Crew(note) => self.crew_note(id, note, window, cx),
            AvisoHilo::Studio(shot) => self.studio_from_a_chat(id, shot.as_deref(), window, cx),
        }
    }

    fn oye_el_terminal(&mut self, id: u64, aviso: &AvisoTerminal, window: &mut Window, cx: &mut Context<Self>) {
        let nuevo = match aviso {
            AvisoTerminal::Llama if !self.se_mira(id) => Estado::Espera,
            AvisoTerminal::Acaba => {
                self.mira_las_ias(cx);
                Estado::Lista
            }
            AvisoTerminal::Titulo => return cx.notify(),
            _ => return,
        };
        if let Some(Vivo::Terminal { estado, .. }) = self.vivos.get_mut(&id)
            && *estado != nuevo
        {
            *estado = nuevo;
            self.ha_cambiado(id, nuevo, window, cx);
        }
    }

    /// Si se está viendo: su hueco es el que tienes delante, o el esquema de sus agentes, y la ventana también lo está.
    fn se_mira(&self, id: u64) -> bool {
        let delante = self.mesa.delante().map(|hueco| &hueco.cosa);
        self.activa && matches!(delante, Some(Puesto::Hilo(otro) | Puesto::Esquema(otro, _)) if *otro == id)
    }

    fn ha_cambiado(&mut self, id: u64, estado: Estado, window: &mut Window, cx: &mut Context<Self>) {
        self.que_lata(cx);
        self.cuenta_en_discord(cx);
        cx.notify();
        self.tells_the_tray(cx);
        if !estado.te_llama() {
            return;
        }
        if self.se_mira(id) {
            if estado == Estado::Lista {
                self.vista(id, cx);
            }
            return;
        }
        if !self.activa {
            self.calls(id, estado.palabra().into_owned(), window, cx);
        }
    }

    /// Se pone delante de uno que no estaba mirando. Si mientras tanto ha acabado algo largo, puede pedir que se lo cuenten.
    fn vuelve_a_ver(&mut self, id: u64, cx: &mut Context<Self>) {
        if let Some(Vivo::Charla(charla)) = self.vivos.get(&id) {
            charla.clone().update(cx, |charla, cx| charla.vuelven(cx));
        }
        self.vista(id, cx);
    }

    fn vista(&mut self, id: u64, cx: &mut Context<Self>) {
        match self.vivos.get_mut(&id) {
            Some(Vivo::Charla(charla)) => charla.clone().update(cx, |charla, cx| charla.vista(cx)),
            Some(Vivo::Terminal { estado, ventana }) if !ventana.read(cx).acabado => *estado = Estado::Quieta,
            _ => {}
        }
    }

    fn estado(&self, id: u64, cx: &App) -> Estado {
        match self.vivos.get(&id) {
            Some(Vivo::Charla(charla)) => charla.read(cx).por_fuera(),
            Some(Vivo::Terminal { estado, .. }) => *estado,
            None => Estado::Duerme,
        }
    }

    /// Cómo va, en una o dos palabras. Vacío si no hay nada que decir.
    fn palabra(&self, id: u64, cx: &App) -> String {
        let said: String = match self.vivos.get(&id) {
            Some(Vivo::Charla(charla)) => charla.read(cx).en_corto(),
            _ => self.estado(id, cx).palabra().into(),
        };
        // One that was cut off and waits to be told says so, also one that is not on the table.
        if said.is_empty() && cx.try_global::<Book>().is_some_and(|book| book.offer(id).is_some()) {
            return t!("status.cut_off").into_owned();
        }
        said
    }

    fn titulo(&self, id: u64, cx: &App) -> String {
        let Some(hilo) = self.guardado(id) else { return String::new() };
        match self.vivos.get(&id) {
            _ if hilo.titulo_a_mano => hilo.titulo.clone(),
            Some(Vivo::Charla(charla)) => charla.read(cx).titulo(),
            Some(Vivo::Terminal { ventana, .. }) if hilo.titulo.is_empty() => {
                let suyo = ventana.read(cx).titulo.trim().to_string();
                // PowerShell se presenta con su ruta entera, que no dice nada.
                if suyo.is_empty() || suyo.to_lowercase().ends_with(".exe") { hilo.ia.nombre().into() } else { suyo }
            }
            _ if hilo.titulo.is_empty() => hilo.ia.nombre().into(),
            _ => hilo.titulo.clone(),
        }
    }

    /// Los que esperan algo, el que más tiempo lleva primero.
    fn esperan(&self, cx: &App) -> Vec<u64> {
        let mut ids: Vec<(u64, u64)> = self
            .memoria
            .hilos
            .iter()
            .filter(|hilo| self.estado(hilo.id, cx) == Estado::Espera)
            .map(|hilo| (hilo.cuando, hilo.id))
            .collect();
        ids.sort_unstable();
        ids.into_iter().map(|(_, id)| id).collect()
    }

    /// Si ese hilo tiene algo a medias: de esto dependen las preguntas al quitarlo y al cerrar. El reloj de
    /// abajo mira otra cosa, si está contestando.
    fn ocupado(&self, id: u64, cx: &App) -> bool {
        matches!(self.vivos.get(&id), Some(Vivo::Charla(charla)) if charla.read(cx).is_under_way())
    }

    /// El programa que sigue en marcha en ese hilo, si es una terminal.
    fn en_marcha(&self, id: u64, cx: &App) -> Option<String> {
        match self.vivos.get(&id)? {
            Vivo::Terminal { ventana, .. } => ventana.read(cx).en_marcha(),
            Vivo::Charla(_) => None,
        }
    }

    fn trabajando(&self, cx: &App) -> usize {
        self.vivos
            .values()
            .filter(|vivo| matches!(vivo, Vivo::Charla(charla) if charla.read(cx).corre_el_tiempo()))
            .count()
    }

    /// El reloj de los segundos. Solo anda mientras hay algo trabajando.
    fn que_lata(&mut self, cx: &mut Context<Self>) {
        if self.late || self.trabajando(cx) == 0 {
            return;
        }
        self.late = true;
        cx.spawn(async move |este, cx| {
            let mut segundos = 0u32;
            loop {
                cx.background_executor().timer(Duration::from_secs(1)).await;
                segundos = segundos.wrapping_add(1);
                let sigue = este.update(cx, |este, cx| {
                    este.late = este.trabajando(cx) > 0;
                    // Mientras trabajan cambian archivos: se mira cada pocos segundos. Not with the window out of sight.
                    if segundos.is_multiple_of(5) && !este.tray.hidden() {
                        este.mira_el_proyecto(cx);
                        este.repasa_lo_comparado(cx);
                    }
                    cx.notify();
                    este.late
                });
                if !matches!(sigue, Ok(true)) {
                    return;
                }
            }
        })
        .detach();
    }

    /// Uno que no tenga nadie, tampoco una charla guardada de un hilo que ya no está en la lista.
    fn numero_nuevo(&mut self) -> u64 {
        self.memoria.last_thread = self.memoria.next_thread(self.cuaderno.ultima_charla());
        self.memoria.last_thread
    }

    fn apunta(&mut self, gusto: Gusto, proyecto: PathBuf, modo: String) -> u64 {
        let id = self.numero_nuevo();
        let modo = modo_para(gusto.ia, &modo).into();
        // The project's own default Claude account, if one was chosen: kept in kiri's settings, not in the repo.
        let account = (gusto.ia == Ia::Claude).then(|| self.memoria.project_account(&proyecto)).flatten();
        self.memoria.hilos.push(HiloGuardado {
            id,
            ia: gusto.ia,
            proyecto,
            sesion: None,
            titulo: String::new(),
            titulo_a_mano: false,
            mensajes: 0,
            titulado: None,
            modelo: gusto.modelo,
            esfuerzo: gusto.esfuerzo,
            clave_de: gusto.clave_de,
            modo,
            cuando: ahora(),
            borrador: String::new(),
            antes: vec![],
            corte: None,
            vueltas: vec![],
            lleno: None,
            mudado: None,
            handoff: Default::default(),
            shown_from: None,
            lock: None,
            crew: None,
            crew_results: vec![],
            route: None,
            unread: false,
            account,
            limit_resume: None,
            limit_resume_sent: false,
        });
        id
    }

    fn quita_hilo(&mut self, id: u64, window: &mut Window, cx: &mut Context<Self>) {
        let (titulo, detalle, hazlo) = if self.ocupado(id, cx) {
            (
                t!("dialog.thread_busy_title", name = self.titulo(id, cx)),
                t!("dialog.thread_busy"),
                t!("dialog.thread_busy_ok"),
            )
        } else if let Some(programa) = self.en_marcha(id, cx) {
            (t!("dialog.terminal_busy_title", name = programa), t!("dialog.terminal_busy"), t!("dialog.terminal_busy_ok"))
        } else if self.guardado(id).is_some_and(|hilo| hilo.ia.conversa() && Copias::de(&hilo.proyecto, cx).is_some()) {
            (t!("dialog.in_copy_title", name = self.titulo(id, cx)), t!("dialog.in_copy"), t!("dialog.in_copy_ok"))
        } else {
            return self.quita_de_verdad(id, window, cx);
        };
        let este = cx.entity().downgrade();
        pregunta(titulo.into(), detalle, hazlo, window, cx, move |window, cx| {
            este.update(cx, |este, cx| este.quita_de_verdad(id, window, cx)).ok();
        });
    }

    fn quita_de_verdad(&mut self, id: u64, window: &mut Window, cx: &mut Context<Self>) {
        self.vivos.remove(&id);
        self.crew_forgets(id, cx);
        self.memoria.forget_thread(id);
        if cx.has_global::<Book>() {
            cx.update_global::<Book, _>(|book, _| book.forget(id));
        }
        // Con él se va también el esquema de sus agentes.
        for hueco in [self.hueco_del_esquema(id), self.hueco_de(id)].into_iter().flatten() {
            self.quita_hueco(hueco, window, cx);
        }
        self.guarda(cx);
    }

    // -----------------------------------------------------------------------------------------
    // La mesa

    fn hueco_de(&self, id: u64) -> Option<u64> {
        self.mesa.busca(|puesto| matches!(puesto, Puesto::Hilo(otro) if *otro == id))
    }

    /// A chat that is closed, or has another put in its place, stops writing its note: nothing is to go back unseen.
    fn left_the_table(&mut self, gone: Option<Puesto>, cx: &mut Context<Self>) {
        let Some(Puesto::Hilo(id)) = gone else { return };
        if self.hueco_de(id).is_none()
            && let Some(Vivo::Charla(chat)) = self.vivos.get(&id)
        {
            chat.clone().update(cx, |chat, cx| chat.stops_writing(cx));
        }
    }

    fn pone(&mut self, puesto: Puesto, donde: Donde, window: &mut Window, cx: &mut Context<Self>) -> u64 {
        let antes = self.mesa.columnas().len();
        let (id, replaced) = self.mesa.pone(puesto, donde);
        // One that takes the place of another is not added: it is simply there.
        if replaced.is_none() {
            self.coming.insert(id);
        }
        self.left_the_table(replaced, cx);
        if self.mesa.columnas().len() != antes {
            self.iguala(cx);
        }
        self.enfoca(id, window, cx);
        self.guarda(cx);
        id
    }

    /// Al cambiar el número de columnas se reparten a partes iguales.
    fn iguala(&mut self, cx: &mut Context<Self>) {
        self.anchos = cx.new(|_| ResizableState::default());
        self.a_la_vista = true;
        let quedan: HashSet<u64> = self.mesa.columnas().iter().map(|columna| columna.id).collect();
        self.altos.retain(|id, _| quedan.contains(id));
    }

    /// Donde se escribe en cada cosa.
    fn foco_de(&self, puesto: &Puesto, cx: &App) -> FocusHandle {
        match puesto {
            Puesto::Lanzador(lanzador) => lanzador.focus_handle(cx),
            Puesto::Archivos(pestanas, _) => pestanas.activa().focus_handle(cx),
            Puesto::Cambios(_, cambios) => cambios.focus_handle(cx),
            Puesto::Studio(_, studio) => studio.focus_handle(cx),
            Puesto::Esquema(_, esquema) => esquema.focus_handle(cx),
            Puesto::Choose(first) => first.clone(),
            Puesto::Hilo(id) => match self.vivos.get(id) {
                Some(Vivo::Charla(charla)) => charla.focus_handle(cx),
                Some(Vivo::Terminal { ventana, .. }) => ventana.focus_handle(cx),
                None => self.foco.clone(),
            },
        }
    }

    /// Pulsar donde no hay nada no deja al teclado sin dueño: Esc sigue parando a la IA y lo que se escriba cae
    /// en el cuadro.
    fn recoge_el_teclado(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        // Lo que se ha pulsado ya se lo ha quedado.
        if window.default_prevented() {
            return;
        }
        let foco = match (self.foco_de_encima(cx), self.mesa.activo()) {
            (Some(foco), _) => foco,
            (_, Some(hueco)) => self.foco_de(&hueco.cosa, cx),
            _ => return,
        };
        window.prevent_default();
        window.focus(&foco, cx);
    }

    fn enfoca(&mut self, hueco: u64, window: &mut Window, cx: &mut Context<Self>) {
        self.mesa.activa(hueco);
        let Some(puesto) = self.mesa.delante().map(|hueco| hueco.cosa.clone()) else { return };
        let foco = self.foco_de(&puesto, cx);
        window.focus(&foco, cx);
        self.a_la_vista = true;
        self.ha_mirado(&puesto, window, cx);
        cx.notify();
    }

    /// Lo que cambia al pasar a otro hueco, sea con el ratón o con el teclado.
    fn ha_mirado(&mut self, puesto: &Puesto, window: &mut Window, cx: &mut Context<Self>) {
        let proyecto = match puesto {
            Puesto::Hilo(id) => {
                self.mirados.retain(|otro| otro != id);
                self.mirados.push(*id);
                if self.activa {
                    self.vuelve_a_ver(*id, cx);
                }
                self.guardado(*id).map(|hilo| hilo.proyecto.clone())
            }
            Puesto::Lanzador(lanzador) => lanzador.read(cx).proyecto.clone(),
            _ => None,
        };
        let cambia = proyecto.is_some_and(|proyecto| self.mira_proyecto(proyecto, window, cx));
        // Si en el lanzador ya hay algo escrito, se queda en la carpeta que se eligió para eso.
        if cambia && !self.lanzador.as_ref().is_some_and(|lanzador| lanzador.read(cx).a_medias(cx)) {
            self.dice_la_carpeta(cx);
        }
    }

    fn activa_hueco(&mut self, hueco: u64, window: &mut Window, cx: &mut Context<Self>) {
        if self.mesa.activa(hueco)
            && let Some(puesto) = self.mesa.activo().map(|hueco| hueco.cosa.clone())
        {
            self.ha_mirado(&puesto, window, cx);
            cx.notify();
        }
    }

    /// Dónde va algo que no ha dicho dónde: encima de un lanzador, de otro hilo o del que está
    /// eligiendo; al lado de lo demás.
    fn sitio_para_un_hilo(&self) -> Donde {
        match self.mesa.activo().map(|hueco| &hueco.cosa) {
            Some(Puesto::Lanzador(_) | Puesto::Hilo(_) | Puesto::Choose(_)) => Donde::Aqui,
            _ => Donde::AlLado,
        }
    }

    fn abre_hilo(&mut self, id: u64, al_lado: bool, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(hueco) = self.hueco_de(id) {
            return self.enfoca(hueco, window, cx);
        }
        if self.despierta(id, window, cx) {
            // The panel that is asking is filled, however the chat was asked for.
            let donde = if al_lado && !self.choosing() { Donde::AlLado } else { self.sitio_para_un_hilo() };
            self.pone(Puesto::Hilo(id), donde, window, cx);
        }
    }

    fn quita_hueco(&mut self, hueco: u64, window: &mut Window, cx: &mut Context<Self>) {
        let antes = self.mesa.columnas().len();
        let closed = self.mesa.quita(hueco);
        self.left_the_table(closed, cx);
        if self.mesa.cuantos() == 0 {
            let lanzador = self.el_lanzador(window, cx);
            self.mesa.pone(Puesto::Lanzador(lanzador), Donde::Aqui);
        }
        if self.mesa.columnas().len() != antes {
            self.iguala(cx);
        }
        if self.mesa.tapada() {
            // Se ha quitado desde la lista: aquí se sigue en el principio, si debajo queda algo más.
            let comparando = self.comparando.is_some();
            self.mesa.tapa(|puesto| !comparando && puesto.es_el_lanzador());
        }
        self.vuelve(window, cx);
        self.guarda(cx);
    }

    // -----------------------------------------------------------------------------------------
    // Empezar cosas

    fn el_lanzador(&mut self, window: &mut Window, cx: &mut Context<Self>) -> Entity<Lanzador> {
        if let Some(lanzador) = &self.lanzador {
            return lanzador.clone();
        }
        let (preferidas, modo) = (self.memoria.preferidas.clone(), self.memoria.modo.clone());
        let (gustos, borrador) = (self.memoria.gustos.clone(), self.memoria.borrador.clone());
        let lanzador = cx.new(|cx| Lanzador::nuevo(preferidas, gustos, modo, &borrador, window, cx));
        let (proyecto, proyectos) = (self.memoria.proyecto.clone(), self.memoria.proyectos.clone());
        lanzador.update(cx, |lanzador, cx| {
            lanzador.finish = self.memoria.finish();
            lanzador.copias.sin_ellas = self.memoria.sin_copias;
            lanzador.copias.con_claves = self.memoria.con_claves.clone();
            lanzador.pon_proyecto(proyecto, proyectos, cx);
        });
        cx.subscribe_in(&lanzador, window, Self::oye_al_lanzador).detach();
        self.lanzador = Some(lanzador.clone());
        lanzador
    }

    fn oye_al_lanzador(
        &mut self,
        lanzador: &Entity<Lanzador>,
        aviso: &AvisoLanzador,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        // Lo que se abre desde el lanzador va en su sitio, si tiene uno en la mesa.
        let abre = matches!(aviso, AvisoLanzador::Empieza { .. } | AvisoLanzador::Sigue(_));
        if let Some(hueco) = self.mesa.busca(Puesto::es_el_lanzador).filter(|_| abre) {
            self.mesa.activa(hueco);
        }
        match aviso {
            AvisoLanzador::Empieza { ias, recado, en_copias } => {
                let proyecto = lanzador.read(cx).proyecto.clone();
                if let Some(proyecto) = proyecto {
                    let modo = lanzador.read(cx).modo.clone();
                    if *en_copias {
                        return self.empieza_en_copias(ias.clone(), recado.clone(), proyecto, modo, window, cx);
                    }
                    let ias = ias.iter().map(|gusto| (gusto.clone(), proyecto.clone())).collect();
                    self.empieza(ias, recado, modo, window, cx);
                }
            }
            AvisoLanzador::Sigue(vieja) => self.sigue(vieja, window, cx),
            AvisoLanzador::Proyecto(proyecto) => self.pasa_a_proyecto(proyecto.clone(), window, cx),
            AvisoLanzador::OtraCarpeta => self.elige_carpeta(window, cx),
            AvisoLanzador::Conecta(ia, paso) => self.abre_tus_ias(*ia, *paso, window, cx),
            AvisoLanzador::Claves => self.abre_las_claves(window, cx),
            AvisoLanzador::Video(prompt) => self.writes_shot_saying(prompt, window, cx),
            AvisoLanzador::Gustos => {
                let lanzador = lanzador.read(cx);
                self.memoria.preferidas = lanzador.elegidas.clone();
                self.memoria.gustos = lanzador.gustos_para_guardar();
                self.memoria.modo = lanzador.modo.clone();
                self.memoria.sin_copias = lanzador.copias.sin_ellas;
                self.memoria.con_claves = lanzador.copias.con_claves.clone();
                self.guarda(cx);
                // Un chat nuevo desde los comentarios iría con lo que se acaba de elegir: que lo diga ya.
                let abiertos = self.mesa.huecos().filter_map(|hueco| match &hueco.cosa {
                    Puesto::Cambios(_, cambios) => Some(cambios.clone()),
                    _ => None,
                });
                for cambios in abiertos.collect::<Vec<_>>() {
                    self.dice_los_chats(&cambios, cx);
                }
            }
        }
    }

    /// Un hilo por cada IA elegida, a la vez y uno al lado del otro. Cada una, en la carpeta que se le da.
    fn empieza(
        &mut self,
        ias: Vec<(Gusto, PathBuf)>,
        recado: &Recado,
        modo: String,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let lateral = if self.memoria.lateral { SIDE_BAR + f32::from(chassis::GAP) } else { 0. };
        let ancho = f32::from(window.viewport_size().width) - lateral - f32::from(chassis::GAP);
        // Lo que ya hay en la mesa también ocupa, menos lo que deja su sitio.
        let primer_sitio = self.sitio_para_un_hilo();
        let ocupadas = self.mesa.columnas().len() - usize::from(primer_sitio == Donde::Aqui);
        let caben = ((ancho / (ANCHO_COMODO + f32::from(chassis::GAP))) as usize).saturating_sub(ocupadas);
        let several = ias.len() > 1;
        let reparto = reparte(ias.len(), caben);
        let mut quedan = ias.into_iter();
        let mut primero = None;
        for (columna, cuantos) in reparto.into_iter().enumerate() {
            for (fila, (gusto, carpeta)) in quedan.by_ref().take(cuantos).enumerate() {
                let id = self.apunta(gusto, carpeta, modo.clone());
                if !self.despierta(id, window, cx) {
                    self.memoria.hilos.retain(|hilo| hilo.id != id);
                    continue;
                }
                let donde = match (columna, fila) {
                    _ if primero.is_none() => primer_sitio,
                    (_, 0) => Donde::AlLado,
                    _ => Donde::Debajo,
                };
                let hueco = self.pone(Puesto::Hilo(id), donde, window, cx);
                let first = primero.is_none();
                primero.get_or_insert(hueco);
                let chat = self.vivos.get(&id).filter(|_| crate::crew::typed::reaches(&recado.texto, first));
                if let Some(Vivo::Charla(charla)) = chat {
                    charla.clone().update(cx, |charla, cx| {
                        if several {
                            charla.skip_auto_route_once();
                        }
                        charla.encarga(recado.clone(), cx);
                    });
                }
            }
        }
        if let Some(hueco) = primero {
            self.enfoca(hueco, window, cx);
        }
    }

    /// Otro hilo al lado, con otra IA, en la misma carpeta y con lo que se estaba escribiendo, sin mandarlo.
    fn sigue_con(&mut self, ia: Ia, recado: &Recado, desde: u64, window: &mut Window, cx: &mut Context<Self>) {
        let Some(hilo) = self.guardado(desde) else { return };
        let modo = if modos(hilo.ia).is_empty() { &self.memoria.modo } else { &hilo.modo };
        let (proyecto, modo) = (hilo.proyecto.clone(), modo.clone());
        let lock = hilo.lock.clone();
        let id = self.apunta(Gusto::de(ia, &self.memoria.gustos), proyecto, modo);
        // A thread that comes out of a locked one is locked too. With an AI that cannot be, it says so.
        if let Some(new) = self.memoria.hilos.iter_mut().find(|hilo| hilo.id == id) {
            new.lock = lock;
        }
        self.pone_al_lado(id, desde, recado, window, cx);
    }

    fn pone_al_lado(&mut self, id: u64, desde: u64, recado: &Recado, window: &mut Window, cx: &mut Context<Self>) {
        if !self.despierta(id, window, cx) {
            return self.memoria.hilos.retain(|hilo| hilo.id != id);
        }
        if let Some(hueco) = self.hueco_de(desde) {
            self.mesa.activa(hueco);
        }
        self.pone(Puesto::Hilo(id), Donde::AlLado, window, cx);
        if let Some(Vivo::Charla(charla)) = self.vivos.get(&id) {
            charla.clone().update(cx, |charla, cx| charla.deja_escrito(recado.clone(), window, cx));
        }
    }

    /// Otro hilo al lado que sigue desde un mensaje de ese, con el mensaje en el cuadro y sin mandarlo.
    fn sigue_aparte(&mut self, aparte: &Aparte, desde: u64, window: &mut Window, cx: &mut Context<Self>) {
        let id = self.numero_nuevo();
        if let Some(hablado) = &aparte.hablado
            && let Err(error) = crate::guardado::guarda_charla(&crate::guardado::sitio(), id, hablado)
        {
            return self.avisa(Notification::error(t!("panel.no_new_thread", error = error)), cx);
        }
        self.memoria.hilos.push(HiloGuardado { id, ..aparte.hilo.clone() });
        self.pone_al_lado(id, desde, &aparte.recado, window, cx);
    }

    /// Retoma una conversación que Claude ya tenía guardada.
    fn sigue(&mut self, vieja: &Vieja, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(proyecto) = self.memoria.proyecto.clone() {
            self.sigue_en(proyecto, vieja, window, cx);
        }
    }

    /// Lo mismo, si es de esa carpeta. Devuelve el hilo que es.
    fn sigue_en(&mut self, proyecto: PathBuf, vieja: &Vieja, window: &mut Window, cx: &mut Context<Self>) -> u64 {
        let ya = self.memoria.hilos.iter().find(|hilo| hilo.sesion.as_deref() == Some(&vieja.id)).map(|hilo| hilo.id);
        if let Some(id) = ya {
            self.abre_hilo(id, false, window, cx);
            return id;
        }
        let id = self.apunta(Gusto::de_serie(Ia::Claude), proyecto, self.memoria.modo.clone());
        if let Some(hilo) = self.guardado_mut(id) {
            hilo.sesion = Some(vieja.id.clone());
            hilo.titulo = vieja.titulo.clone();
            hilo.cuando = vieja.cuando.duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_secs());
        }
        self.abre_hilo(id, false, window, cx);
        id
    }

    fn abre_terminal(&mut self, carpeta: PathBuf, donde: Donde, window: &mut Window, cx: &mut Context<Self>) {
        let donde = if self.choosing() { Donde::Aqui } else { donde };
        let id = self.apunta(Gusto::de_serie(Ia::Terminal), carpeta, self.memoria.modo.clone());
        if self.despierta(id, window, cx) {
            self.pone(Puesto::Hilo(id), donde, window, cx);
        } else {
            self.memoria.hilos.retain(|hilo| hilo.id != id);
        }
    }

    fn mira_las_ias(&mut self, cx: &mut Context<Self>) {
        let mira = cx.background_spawn(async { Instaladas::mira() });
        cx.spawn(async move |este, cx| {
            let hay = mira.await;
            este.update(cx, |_, cx| cx.set_global(hay)).ok();
        })
        .detach();
    }

    // -----------------------------------------------------------------------------------------
    // El proyecto y sus archivos

    /// La persona ha elegido esa carpeta: también es la de lo que vaya a empezar.
    fn pasa_a_proyecto(&mut self, proyecto: PathBuf, window: &mut Window, cx: &mut Context<Self>) {
        self.mira_proyecto(proyecto, window, cx);
        self.dice_la_carpeta(cx);
    }

    /// Enseña esa carpeta y sus archivos. Si es una copia, el proyecto sigue siendo el suyo. Devuelve si era otro.
    fn mira_proyecto(&mut self, carpeta: PathBuf, window: &mut Window, cx: &mut Context<Self>) -> bool {
        let copia = Copias::de(&carpeta, cx).cloned();
        let proyecto = copia.as_ref().map_or(carpeta, |copia| copia.proyecto.clone());
        let otra_copia = self.en_copia.as_ref().map(|copia| &copia.raiz) != copia.as_ref().map(|copia| &copia.raiz);
        self.en_copia = copia;
        if self.memoria.proyecto.as_ref() == Some(&proyecto) {
            if otra_copia {
                // Son casi los mismos archivos: el árbol se queda abierto por donde estaba.
                self.foto = None;
                self.arbol = Arbol::default();
                self.lista.olvida();
                self.refresca(window, cx);
            }
            return false;
        }
        if !self.memoria.proyectos.contains(&proyecto) {
            self.memoria.proyectos.push(proyecto.clone());
        }
        self.memoria.proyecto = Some(proyecto);
        self.foto = None;
        self.archivos = Arc::default();
        self.arbol = Arbol::default();
        self.abiertas.clear();
        self.lista.olvida();
        self.pinta_el_arbol();
        self.refresca(window, cx);
        self.guarda(cx);
        true
    }

    /// El lanzador trabaja en la misma carpeta que se ve arriba.
    fn dice_la_carpeta(&self, cx: &mut Context<Self>) {
        if let Some(lanzador) = &self.lanzador {
            let (proyecto, proyectos) = (self.memoria.proyecto.clone(), self.memoria.proyectos.clone());
            lanzador.update(cx, |lanzador, cx| lanzador.pon_proyecto(proyecto, proyectos, cx));
        }
    }

    fn elige_carpeta(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        // En las pruebas nadie puede manejar esa ventana de Windows, y saldría en la pantalla de quien esté trabajando.
        if cfg!(feature = "manejo") {
            return;
        }
        let pide = cx.prompt_for_paths(PathPromptOptions {
            files: false,
            directories: true,
            multiple: false,
            prompt: Some(t!("sidebar.work_here").into_owned().into()),
        });
        cx.spawn_in(window, async move |este, cx| {
            if let Ok(Ok(Some(rutas))) = pide.await
                && let Some(ruta) = rutas.into_iter().next()
            {
                este.update_in(cx, |este, window, cx| este.pasa_a_proyecto(ruta, window, cx)).ok();
            }
        })
        .detach();
    }

    /// Quita una carpeta de la lista. Sus archivos ni se tocan.
    fn olvida_proyecto(&mut self, proyecto: &Path, window: &mut Window, cx: &mut Context<Self>) {
        let suyo = |hilo: &&HiloGuardado| Copias::proyecto_de(&hilo.proyecto, cx) == proyecto;
        let suyos: Vec<u64> = self.memoria.hilos.iter().filter(suyo).map(|h| h.id).collect();
        for id in suyos {
            self.quita_de_verdad(id, window, cx);
        }
        self.memoria.proyectos.retain(|otro| otro != proyecto);
        if self.memoria.proyecto.as_deref() == Some(proyecto) {
            self.memoria.proyecto = None;
            self.en_copia = None;
            self.foto = None;
            self.archivos = Arc::default();
            self.arbol = Arbol::default();
            self.lista.olvida();
            self.pinta_el_arbol();
            if let Some(otro) = self.memoria.proyectos.first().cloned() {
                self.pasa_a_proyecto(otro, window, cx);
            }
        }
        self.dice_la_carpeta(cx);
        self.guarda(cx);
    }

    /// Vuelve a mirar el disco: lo que ha cambiado, los archivos abiertos y las conversaciones.
    fn refresca(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        // Si ya se estaba mirando, eso puede haber salido antes del último cambio.
        self.mirar_luego |= self.mirando;
        self.mira_el_proyecto(cx);
        self.repasa_lo_comparado(cx);
        let puestos: Vec<Puesto> = self.mesa.huecos().map(|hueco| hueco.cosa.clone()).collect();
        for puesto in puestos {
            match puesto {
                Puesto::Archivos(pestanas, _) => pestanas
                    .cosas()
                    .for_each(|archivo| archivo.update(cx, |archivo, cx| archivo.repasa(window, cx))),
                Puesto::Cambios(_, cambios) => {
                    self.dice_los_chats(&cambios, cx);
                    cambios.update(cx, |cambios, cx| cambios.repasa(cx));
                }
                Puesto::Lanzador(_) | Puesto::Hilo(_) | Puesto::Esquema(..) | Puesto::Studio(..) | Puesto::Choose(_) => {}
            }
        }
        if let Some(lanzador) = &self.lanzador {
            lanzador.update(cx, |lanzador, cx| lanzador.lee_viejas(cx));
        }
    }

    fn mira_el_proyecto(&mut self, cx: &mut Context<Self>) {
        let Some(carpeta) = self.donde_se_mira() else { return };
        if !self.arbol.leido() {
            self.lee_el_arbol(cx);
        }
        if std::mem::replace(&mut self.mirando, true) {
            return;
        }
        let mira = cx.background_spawn({
            let (carpeta, copia) = (carpeta.clone(), self.en_copia.clone());
            async move {
                let foto = match copia {
                    Some(copia) => crate::copias::mira(&copia).map(|comparada| comparada.foto),
                    None => repo::mira(&carpeta),
                };
                (foto.ok(), repo::archivos(&carpeta))
            }
        });
        cx.spawn(async move |este, cx| {
            let (foto, archivos) = mira.await;
            este.update(cx, |este, cx| {
                este.mirando = false;
                if este.donde_se_mira() != Some(carpeta) {
                    // Se ha cambiado de carpeta mientras tanto.
                    return este.mira_el_proyecto(cx);
                }
                if std::mem::take(&mut este.mirar_luego) {
                    este.mira_el_proyecto(cx);
                }
                if *este.archivos != archivos {
                    este.archivos = Arc::new(archivos);
                    if let Some((paleta, _)) = &este.paleta {
                        let archivos = este.archivos.clone();
                        paleta.update(cx, |paleta, cx| paleta.pon_archivos(archivos, cx));
                    }
                }
                este.dice_donde_buscar(cx);
                este.foto = foto;
                este.lee_el_arbol(cx);
                cx.notify();
            })
            .ok();
        })
        .detach();
    }

    fn pinta_el_arbol(&mut self) {
        self.renglones = Rc::new(self.arbol.visibles(&self.abiertas, self.lista.donde_se_crea()));
    }

    fn nuevo_archivo(&mut self, ruta: PathBuf, window: &mut Window, cx: &mut Context<Self>) -> Entity<Archivo> {
        let archivo = cx.new(|cx| Archivo::nuevo(ruta, window, cx));
        cx.subscribe_in(&archivo, window, |este, archivo, aviso, window, cx| match aviso {
            AvisoArchivo::Cambia => {
                este.se_queda(archivo);
                cx.notify();
            }
            AvisoArchivo::Pregunta { guardado } => este.pregunta_por(archivo, *guardado, window, cx),
            AvisoArchivo::Guardado => {
                este.mira_el_proyecto(cx);
                for puesto in este.mesa.huecos().map(|hueco| hueco.cosa.clone()).collect::<Vec<_>>() {
                    if let Puesto::Cambios(_, cambios) = puesto {
                        cambios.update(cx, |cambios, cx| cambios.repasa(cx));
                    }
                }
            }
        })
        .detach();
        archivo
    }

    /// De paso, en el panel de los archivos: el siguiente que se abra así ocupa su sitio.
    fn abre_archivo(&mut self, ruta: PathBuf, punto: Option<Punto>, window: &mut Window, cx: &mut Context<Self>) {
        self.abre_archivo_en(ruta, punto, false, true, window, cx);
    }

    /// Con `punto`, además va hasta ahí.
    fn abre_archivo_en(
        &mut self,
        ruta: PathBuf,
        punto: Option<Punto>,
        al_lado: bool,
        de_paso: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.se_ve_en_la_lista(&ruta, cx);
        let archivo = if let Some(archivo) = self.abierto(&ruta, cx) {
            if !de_paso {
                self.se_queda(&archivo);
            }
            self.ve_al_archivo(&archivo, al_lado, window, cx);
            archivo
        } else {
            let archivo = self.nuevo_archivo(ruta, window, cx);
            match self.panel_de_archivos().filter(|_| !al_lado) {
                Some(hueco) => self.abre_en_pestana(hueco, archivo.clone(), de_paso, window, cx),
                None => {
                    let en_el_principio = matches!(self.mesa.activo().map(|h| &h.cosa), Some(Puesto::Lanzador(_)));
                    let donde = if en_el_principio { Donde::Aqui } else { Donde::AlLado };
                    let pestanas = Pestanas::con(archivo.clone(), de_paso);
                    self.pone(Puesto::Archivos(pestanas, Tira::default()), donde, window, cx);
                }
            }
            archivo
        };
        if let Some(punto) = punto {
            archivo.update(cx, |archivo, cx| archivo.ve_a(punto, window, cx));
        }
    }

    /// La ventana de cambios de esa carpeta, puesta delante. Si no está, se abre al lado.
    fn los_cambios_de(&mut self, proyecto: PathBuf, window: &mut Window, cx: &mut Context<Self>) -> Entity<Cambios> {
        let ya = self.mesa.huecos().find_map(|hueco| match &hueco.cosa {
            Puesto::Cambios(otro, cambios) if *otro == proyecto => Some((hueco.id, cambios.clone())),
            _ => None,
        });
        if let Some((hueco, cambios)) = ya {
            self.enfoca(hueco, window, cx);
            return cambios;
        }
        let cambios = self.nuevos_cambios(proyecto.clone(), window, cx);
        self.pone(Puesto::Cambios(proyecto, cambios.clone()), Donde::AlLado, window, cx);
        cambios
    }

    fn nuevos_cambios(&mut self, proyecto: PathBuf, window: &mut Window, cx: &mut Context<Self>) -> Entity<Cambios> {
        let cambios = cx.new(|cx| Cambios::nuevo(proyecto, window, cx));
        cx.subscribe_in(&cambios, window, |este, cambios, aviso, window, cx| match aviso {
            AvisoCambios::Archivo(ruta) => este.abre_archivo(ruta.clone(), None, window, cx),
            // También los abiertos: sus marcas del margen son contra lo último guardado.
            AvisoCambios::Guardado => este.refresca(window, cx),
            // Eso es para comparar, y aquí solo hay una lista.
            AvisoCambios::Abierto(..) => {}
            AvisoCambios::QueChats => este.dice_los_chats(cambios, cx),
            AvisoCambios::Manda { hilo, recado, numeros } => este.manda_lo_comentado(cambios, *hilo, recado, numeros, window, cx),
        })
        .detach();
        self.dice_los_chats(&cambios, cx);
        cambios
    }

    // -----------------------------------------------------------------------------------------
    // La ventana

    fn ventana_activa(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.activa = !self.tray.hidden() && esta_delante(window);
        motion::in_front(self.activa);
        if !self.activa {
            return;
        }
        self.is_back_in_front(cx);
        if let Some(Puesto::Hilo(id)) = self.mesa.delante().map(|hueco| hueco.cosa.clone()) {
            self.vuelve_a_ver(id, cx);
            cx.dismiss_system_notification(&id.to_string()).detach();
        }
        self.mira_las_ias(cx);
        self.refresca(window, cx);
    }

    fn pon_tema(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let oscuro = matches!(window.appearance(), WindowAppearance::Dark | WindowAppearance::VibrantDark);
        tema::pon(Tintes::de(self.memoria.tema, oscuro), self.memoria.letra, cx);
    }

    fn cambia_tema(&mut self, tema: Tema, window: &mut Window, cx: &mut Context<Self>) {
        self.memoria.tema = tema;
        self.pon_tema(window, cx);
        self.guarda(cx);
    }

    fn sets_finish(&mut self, finish: Finish, cx: &mut Context<Self>) {
        self.memoria.finish = Some(finish);
        if let Some(lanzador) = &self.lanzador {
            lanzador.update(cx, |lanzador, cx| {
                lanzador.finish = finish;
                cx.notify();
            });
        }
        self.guarda(cx);
        cx.notify();
    }

    fn lo_que_se_corta(&self, cx: &App) -> Option<String> {
        let (hilos, terminales) = self.a_medias(|_| true, cx);
        let archivos = self.sin_guardar_donde(|_| true, cx);
        let en_los_hilos = self.vivos.values().map(|vivo| match vivo {
            Vivo::Charla(charla) => charla.read(cx).imagenes(),
            Vivo::Terminal { .. } => 0,
        });
        let al_empezar = self.lanzador.as_ref().map_or(0, |lanzador| lanzador.read(cx).imagenes());
        let lo_demas = que_se_corta(&hilos, &archivos, en_los_hilos.sum::<usize>() + al_empezar, &terminales);
        let las_copias = self.moviendo.as_ref().map(|algo| algo.si_se_cierra.clone());
        las_copias.into_iter().chain(lo_demas).chain(self.other_work(cx)).reduce(|una, otra| format!("{una}\n{otra}"))
    }

    /// Los hilos con algo a medias y los programas que siguen en las terminales.
    fn a_medias(&self, cuales: impl Fn(&HiloGuardado) -> bool, cx: &App) -> (Vec<String>, Vec<String>) {
        let ids: Vec<u64> = self.memoria.hilos.iter().filter(|hilo| cuales(hilo)).map(|hilo| hilo.id).collect();
        let hilos = ids.iter().filter(|id| self.ocupado(**id, cx)).map(|id| self.titulo(*id, cx)).collect();
        (hilos, ids.iter().filter_map(|id| self.en_marcha(*id, cx)).collect())
    }

    // -----------------------------------------------------------------------------------------
    // Las órdenes

    fn al_hilo_nuevo(&mut self, _: &HiloNuevo, window: &mut Window, cx: &mut Context<Self>) {
        self.hilo_nuevo(window, cx);
    }

    fn hilo_nuevo(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.mesa.tapada() {
            // En el principio ya se está donde se empieza uno; comparando, se va a él.
            return self.al_principio(&AlPrincipio, window, cx);
        }
        let asking = self.chooser().filter(|_| self.choosing());
        if let Some(hueco) = self.mesa.busca(Puesto::es_el_lanzador) {
            // There is only one launcher: it stays where it is, and the panel that was asking goes.
            if let Some(asking) = asking {
                self.quita_hueco(asking, window, cx);
            }
            return self.enfoca(hueco, window, cx);
        }
        let lanzador = self.el_lanzador(window, cx);
        // It comes in with its panel, so that the light of the crow, painted on top of everything, fades in with it.
        lanzador.update(cx, |lanzador, cx| lanzador.entra(cx));
        let donde = if asking.is_some() { Donde::Aqui } else { Donde::AlLado };
        self.pone(Puesto::Lanzador(lanzador), donde, window, cx);
    }

    fn al_terminal_nuevo(&mut self, _: &TerminalNuevo, window: &mut Window, cx: &mut Context<Self>) {
        let carpeta = self.donde_se_mira().or_else(crate::ias::casa).unwrap_or_default();
        self.abre_terminal(carpeta, Donde::Debajo, window, cx);
    }

    fn al_ver_cambios(&mut self, _: &VeCambios, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(Copia { encargo, raiz, .. }) = self.en_copia.clone() {
            return self.compara(encargo, Some(&raiz), window, cx);
        }
        if let Some(proyecto) = self.memoria.proyecto.clone() {
            self.los_cambios_de(proyecto, window, cx);
        }
    }

    fn al_cerrar_hueco(&mut self, _: &CierraHueco, window: &mut Window, cx: &mut Context<Self>) {
        if self.mesa.tapada() {
            // Lo que se tiene delante es el principio: lo de debajo no se ve, y no se toca.
            self.deja_el_principio(window, cx);
        } else if let Some(id) = self.mesa.activo().map(|hueco| hueco.id) {
            self.cierra_lo_que_se_ve(id, window, cx);
        }
    }

    fn al_lateral(&mut self, _: &MuestraLateral, window: &mut Window, cx: &mut Context<Self>) {
        self.memoria.lateral = !self.memoria.lateral;
        self.suelta_la_lista(window, cx);
        self.guarda(cx);
    }

    fn al_siguiente(&mut self, _: &Siguiente, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(hueco) = self.mesa.vecino(1) {
            self.enfoca(hueco, window, cx);
        }
    }

    fn al_anterior(&mut self, _: &Anterior, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(hueco) = self.mesa.vecino(-1) {
            self.enfoca(hueco, window, cx);
        }
    }

    fn al_hueco(&mut self, Hueco(cual): &Hueco, window: &mut Window, cx: &mut Context<Self>) {
        let hueco = self.mesa.huecos().nth(*cual).map(|hueco| hueco.id);
        if let Some(hueco) = hueco {
            self.enfoca(hueco, window, cx);
        }
    }

    fn al_que_espera(&mut self, _: &AlQueEspera, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(id) = self.esperan(cx).into_iter().find(|id| !self.se_mira(*id)) {
            self.abre_hilo(id, false, window, cx);
        }
    }

    fn al_mover(&mut self, a_la_derecha: bool, cx: &mut Context<Self>) {
        let antes = self.mesa.columnas().len();
        if let Some(id) = self.mesa.activo().map(|hueco| hueco.id)
            && self.mesa.mueve(id, a_la_derecha)
        {
            if self.mesa.columnas().len() != antes {
                self.iguala(cx);
            }
            self.a_la_vista = true;
            self.guarda(cx);
        }
    }

    fn abre_paleta(&mut self, solo_archivos: bool, window: &mut Window, cx: &mut Context<Self>) {
        if self.paleta.take().is_some() {
            return self.vuelve(window, cx);
        }
        self.close_text_size(window, cx);
        let grupos = self.grupos_de_la_paleta(cx);
        let archivos = self.archivos.clone();
        let dicho = self.donde_buscar(cx);
        let paleta = cx.new(|cx| Paleta::nueva(grupos, archivos, solo_archivos, dicho, window, cx));
        let oye = cx.subscribe_in(&paleta, window, |este, _, aviso, window, cx| {
            este.paleta = None;
            if !matches!(aviso, AvisoPaleta::Cierra) {
                // Lo elegido se hace en el taller: con la ventana delante no se vería.
                este.tu_sistema = None;
            }
            este.vuelve(window, cx);
            match aviso {
                AvisoPaleta::Elige(eleccion) => este.elegido(eleccion.clone(), window, cx),
                AvisoPaleta::VeA(hallado) => este.abre_lo_dicho(hallado, window, cx),
                AvisoPaleta::Cierra => {}
            }
        });
        self.paleta = Some((paleta, oye));
        cx.notify();
    }

    /// Devuelve el foco a lo que se tiene delante.
    fn vuelve(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if let Some((panel, _)) = &self.tu_sistema {
            window.focus(&panel.focus_handle(cx), cx);
        } else if let Some(panel) = &self.text_size {
            window.focus(&panel.focus, cx);
        } else if let Some(foco) = self.foco_de_encima(cx) {
            window.focus(&foco, cx);
        } else if let Some(id) = self.mesa.activo().map(|hueco| hueco.id) {
            self.enfoca(id, window, cx);
        }
        cx.notify();
    }

    fn elegido(&mut self, eleccion: Eleccion, window: &mut Window, cx: &mut Context<Self>) {
        use crate::paleta::Mando;
        match eleccion {
            Eleccion::Hilo(id) => self.abre_hilo(id, false, window, cx),
            Eleccion::Proyecto(proyecto) => self.pasa_a_proyecto(proyecto, window, cx),
            Eleccion::Archivo(ruta, punto) => {
                if let Some(carpeta) = self.donde_se_mira() {
                    self.abre_archivo(carpeta.join(ruta), punto, window, cx);
                }
            }
            Eleccion::Comparar(encargo) => self.compara(encargo, None, window, cx),
            Eleccion::Mando(mando) => match mando {
                Mando::Principio => self.al_principio(&AlPrincipio, window, cx),
                Mando::HiloNuevo => self.hilo_nuevo(window, cx),
                Mando::TerminalNuevo => self.al_terminal_nuevo(&TerminalNuevo, window, cx),
                Mando::Buscar => self.al_buscar_en_todos(&BuscaEnTodos, window, cx),
                Mando::Cambios => self.al_ver_cambios(&VeCambios, window, cx),
                Mando::Studio => self.sees_studio(&SeeStudio, window, cx),
                Mando::Esquema => self.al_ver_esquema(&VeEsquema, window, cx),
                Mando::OtraCarpeta => self.elige_carpeta(window, cx),
                Mando::TusIas => self.abre_tus_ias(None, None, window, cx),
                Mando::Claves => self.abre_las_claves(window, cx),
                Mando::Ayuda => self.abre_la_ayuda(window, cx),
                Mando::Crew => self.open_crew(window, cx),
                Mando::FocusView => FocusView::switch(cx),
                Mando::TuSistema => self.abre_tu_sistema(window, cx),
                Mando::Movil => self.abre_el_movil(window, cx),
                Mando::Lateral => self.al_lateral(&MuestraLateral, window, cx),
                Mando::ThemeAtlantic => self.cambia_tema(Tema::Atlantic, window, cx),
                Mando::TemaNegro => self.cambia_tema(Tema::Negro, window, cx),
                Mando::TemaBlanco => self.cambia_tema(Tema::Blanco, window, cx),
                Mando::TemaSistema => self.cambia_tema(Tema::Sistema, window, cx),
                Mando::FinishSilk => self.sets_finish(Finish::Silk, cx),
                Mando::FinishGrain => self.sets_finish(Finish::Grain, cx),
                Mando::FinishClean => self.sets_finish(Finish::Clean, cx),
                Mando::TextSize => self.open_text_size(window, cx),
                Mando::CierraHueco => self.al_cerrar_hueco(&CierraHueco, window, cx),
                Mando::Split => self.split(window, cx),
                Mando::UpdateNow => self.acts_on_update(window, cx),
                Mando::LookForUpdates => self.looks_for_updates(true, window, cx),
                Mando::Updates(mode) => self.sets_updates(mode, window, cx),
            },
        }
    }

}

fn para_guardar(puesto: &Puesto, cx: &App) -> Option<HuecoGuardado> {
    match puesto {
            Puesto::Hilo(id) => Some(HuecoGuardado::Hilo(*id)),
            Puesto::Archivos(pestanas, _) => Some(HuecoGuardado::Archivo(pestanas.activa().read(cx).ruta.clone())),
            Puesto::Cambios(proyecto, _) => Some(HuecoGuardado::Cambios(proyecto.clone())),
            Puesto::Studio(proyecto, _) => Some(HuecoGuardado::Studio(proyecto.clone())),
            // Lo que enseña no sigue ahí al volver a abrir kiri.
            Puesto::Lanzador(_) | Puesto::Esquema(..) | Puesto::Choose(_) => None,
    }
}

/// Lo estrecha que puede quedar una columna sin que moleste leer en ella.
const ANCHO_COMODO: f32 = 440.;
/// How wide the side bar's plate is to begin with, and as narrow and as wide as it can be made.
const SIDE_BAR: f32 = 270.;
const SIDE_BAR_RANGE: (f32, f32) = (210., 460.);

/// Lo que se corta si se cierra kiri, con su nombre y cada cosa en su línea. `None`: no se corta nada.
fn que_se_corta(hilos: &[String], archivos: &[String], imagenes: usize, terminales: &[String]) -> Option<String> {
    let names = |varios: &[String]| enumera(varios);
    let mut frases = vec![];
    match hilos {
        [] => {}
        [uno] => frases.push(t!("dialog.cut.one_thread", name = uno)),
        varios => frases.push(t!("dialog.cut.threads", count = varios.len(), names = names(varios))),
    }
    match archivos {
        [] => {}
        [uno] => frases.push(t!("dialog.cut.one_file", name = uno)),
        varios => frases.push(t!("dialog.cut.files", count = varios.len(), names = names(varios))),
    }
    match imagenes {
        0 => {}
        1 => frases.push(t!("dialog.cut.one_image")),
        varias => frases.push(t!("dialog.cut.images", count = varias)),
    }
    match terminales {
        [] => {}
        [uno] => frases.push(t!("dialog.cut.one_terminal", name = uno)),
        varios => frases.push(t!("dialog.cut.terminals", count = varios.len(), names = names(varios))),
    }
    (!frases.is_empty()).then(|| frases.join("\n"))
}

/// "a", "b" and "c", quoted. Each name once, and of a long list only the first ones.
pub fn enumera(nombres: &[String]) -> String {
    let locale = &crate::i18n::current();
    let mut distintos: Vec<String> = vec![];
    for nombre in nombres.iter().map(|nombre| t!("list.quoted", locale = locale, name = nombre).into_owned()) {
        if !distintos.contains(&nombre) {
            distintos.push(nombre);
        }
    }
    if distintos.len() > 4 {
        let sobran = distintos.split_off(3).len();
        distintos.push(t!("list.more", locale = locale, count = sobran).into_owned());
    }
    crate::i18n::and(&distintos, locale).into_owned()
}

/// Una pregunta antes de algo que no tiene vuelta atrás.
fn pregunta(
    titulo: String,
    detalle: impl Into<SharedString>,
    hazlo: impl Into<SharedString>,
    window: &mut Window,
    cx: &mut App,
    al_aceptar: impl Fn(&mut Window, &mut App) + 'static,
) {
    let (detalle, hazlo, al_aceptar) = (detalle.into(), hazlo.into(), Rc::new(al_aceptar));
    window.open_alert_dialog(cx, move |dialogo, _, _| {
        let al_aceptar = al_aceptar.clone();
        dialogo
            .title(titulo.clone())
            .description(detalle.clone())
            .button_props(
                DialogButtonProps::default().ok_text(hazlo.clone()).cancel_text(t!("dialog.keep")).show_cancel(true),
            )
            .on_ok(move |_, window, cx| {
                al_aceptar(window, cx);
                true
            })
    });
}

impl Render for Taller {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        capas::empieza(cx);
        let t = cx.t();
        // The card of an update, where there is one: under the last column of the table, or under what is there instead.
        let mut shelf = self.update_shelf(window, cx);
        let delante = match (&self.comparando, self.lanzador.clone()) {
            (Some(comparar), _) if self.mesa.tapada() => self.pinta_lo_comparado(comparar, window, cx),
            (_, Some(lanzador)) if self.mesa.tapada() => self.pinta_el_principio(lanzador, cx),
            _ => self.pinta_la_mesa(&mut shelf, window, cx),
        };
        let delante = match shelf {
            Some(shelf) => {
                let above = div().flex_1().min_h_0().child(delante);
                div().v_flex().size_full().child(above).child(shelf).into_any_element()
            }
            None => delante,
        };
        // The panel of the side bar holds its plate and the room around it.
        let lateral = self.memoria.lateral.then(|| {
            let plate = chassis::plate(self.lateral(cx), t.line(), &t);
            div().size_full().p(chassis::HALF_GAP).child(plate).into_any_element()
        });
        let gap = f32::from(chassis::GAP);
        div()
            .v_flex()
            .relative()
            .size_full()
            .text_color(t.ink())
            .key_context("kiri")
            .track_focus(&self.foco)
            .on_mouse_down(MouseButton::Left, cx.listener(|este, _, window, cx| este.recoge_el_teclado(window, cx)))
            .capture_key_up(cx.listener(|este, suceso: &KeyUpEvent, _, _| este.repetidas.suelta(&suceso.keystroke)))
            .on_action(cx.listener(Self::al_principio))
            .on_action(cx.listener(Self::al_escapar))
            .on_action(cx.listener(Self::al_hilo_nuevo))
            .on_action(cx.listener(Self::al_terminal_nuevo))
            .on_action(cx.listener(Self::al_ver_cambios))
            .on_action(cx.listener(Self::al_ver_esquema))
            .on_action(cx.listener(Self::sees_studio))
            .on_action(cx.listener(Self::switches_gateway))
            .on_action(cx.listener(Self::writes_shot))
            .on_action(cx.listener(Self::al_cerrar_hueco))
            .on_action(cx.listener(Self::al_lateral))
            .on_action(cx.listener(Self::al_buscar_en_todos))
            .on_action(cx.listener(Self::al_siguiente))
            .on_action(cx.listener(Self::al_anterior))
            .on_action(cx.listener(Self::al_hueco))
            .on_action(cx.listener(Self::al_que_espera))
            .on_action(cx.listener(|este, _: &PestanaSiguiente, window, cx| este.a_la_vecina(1, window, cx)))
            .on_action(cx.listener(|este, _: &PestanaAnterior, window, cx| este.a_la_vecina(-1, window, cx)))
            .on_action(cx.listener(|este, _: &AbrePaleta, window, cx| este.abre_paleta(false, window, cx)))
            .on_action(cx.listener(|este, _: &BuscaArchivo, window, cx| este.abre_paleta(true, window, cx)))
            .on_action(cx.listener(|este, _: &LetraMas, window, cx| este.text_size_to(este.memoria.letra + 1., window, cx)))
            .on_action(cx.listener(|este, _: &LetraMenos, window, cx| este.text_size_to(este.memoria.letra - 1., window, cx)))
            .on_action(cx.listener(|este, _: &TextNormal, window, cx| este.text_size_to(text_size::NORMAL, window, cx)))
            .on_action(cx.listener(|este, _: &MueveDerecha, _, cx| este.al_mover(true, cx)))
            .on_action(cx.listener(|este, _: &MueveIzquierda, _, cx| este.al_mover(false, cx)))
            // Behind all of it: it is seen around the plates and through the title bar.
            .child(chassis::chassis(self.memoria.finish()))
            .child(self.barra(window, cx))
            // Half a gap here and half in each panel: a whole one around the plates and between them, and the middle of
            // each is where it is taken hold of. Above, the title bar has room of its own. The status rail goes under it.
            .child(
                div().flex_1().min_h_0().px(chassis::HALF_GAP).pb(chassis::HALF_GAP).child(
                    h_resizable("cuerpo")
                        .with_handle_appearance(chassis::handle())
                        .with_state(&self.cuerpo)
                        .when_some(lateral, |cuerpo, lateral| {
                            let range = px(SIDE_BAR_RANGE.0 + gap)..px(SIDE_BAR_RANGE.1 + gap);
                            let side = resizable_panel().size(px(SIDE_BAR + gap)).size_range(range).fixed();
                            cuerpo.child(side.child(lateral))
                        })
                        .child(resizable_panel().child(delante)),
                ),
            )
            .child(self.rail(window, cx))
            .children(self.las_carpetas_abiertas(cx))
            .children(self.el_gasto_abierto(cx))
            .children(self.text_size_panel(cx))
            .children(self.landing_tint(cx))
            // Por delante también de lo que se mueve. El buscador, delante de «Tu sistema».
            .children(self.tu_sistema.as_ref().map(|(panel, _)| deferred(panel.clone()).with_priority(1)))
            .children(self.paleta.as_ref().map(|(paleta, _)| deferred(paleta.clone()).with_priority(1)))
            .children(self.ayuda.as_ref().map(|(panel, _)| deferred(panel.clone()).with_priority(1)))
            .children(self.el_panel_del_movil())
            .children(self.crew_panel_shown(cx).map(|panel| deferred(panel).with_priority(1)))
            .children(self.crew_list_shown(cx))
            // Also opened from the writing help: over it.
            .children(self.tus_ias.as_ref().map(|(panel, _)| deferred(panel.clone()).with_priority(1)))
    }
}

#[cfg(test)]
mod pruebas {
    use super::que_se_corta;

    fn corta(hilos: &[&str], archivos: &[&str], terminales: &[&str]) -> Option<String> {
        let [hilos, archivos, terminales] =
            [hilos, archivos, terminales].map(|unos| unos.iter().map(ToString::to_string).collect::<Vec<_>>());
        que_se_corta(&hilos, &archivos, 0, &terminales)
    }

    #[test]
    fn las_imagenes_sin_mandar_no_se_guardan_y_se_dice() {
        let corta = |imagenes| que_se_corta(&[], &[], imagenes, &[]);
        assert_eq!(corta(0), None);
        assert_eq!(corta(1).as_deref(), Some("There's an image you haven't sent: it gets lost."));
        assert_eq!(corta(3).as_deref(), Some("There are 3 images you haven't sent: they get lost."));
    }

    #[test]
    fn sin_nada_a_medias_se_cierra_sin_preguntar() {
        assert_eq!(corta(&[], &[], &[]), None);
    }

    #[test]
    fn la_pregunta_nombra_lo_que_se_corta() {
        for (que, frase) in [
            (corta(&["Menú"], &[], &[]), "\"Menú\" is halfway through: it stops where it is."),
            (corta(&["Menú", "Pie"], &[], &[]), "2 threads are halfway through (\"Menú\" and \"Pie\"): they stop where they are."),
            (corta(&[], &["a.md"], &[]), "\"a.md\" has unsaved changes: they get lost."),
            (
                corta(&[], &["a.md", "b.md", "c.md"], &[]),
                "3 files have unsaved changes (\"a.md\", \"b.md\" and \"c.md\"): they get lost.",
            ),
            (corta(&[], &[], &["npm"]), "\"npm\" is still running in the terminal: it gets cut off."),
            (corta(&[], &[], &["npm", "node"]), "Something is still running in 2 terminals (\"npm\" and \"node\"): it gets cut off."),
        ] {
            assert_eq!(que.as_deref(), Some(frase));
        }
    }

    #[test]
    fn cada_cosa_va_en_su_linea() {
        assert_eq!(
            corta(&["Menú"], &["a.md"], &["npm"]).unwrap().lines().collect::<Vec<_>>(),
            [
                "\"Menú\" is halfway through: it stops where it is.",
                "\"a.md\" has unsaved changes: they get lost.",
                "\"npm\" is still running in the terminal: it gets cut off.",
            ]
        );
    }

    #[test]
    fn no_se_repite_un_nombre_ni_se_hace_una_lista_larguisima() {
        // Lo mismo encargado a dos IA a la vez: dos hilos con el mismo nombre.
        assert_eq!(
            corta(&["Menú", "Menú"], &[], &[]).as_deref(),
            Some("2 threads are halfway through (\"Menú\"): they stop where they are.")
        );
        let muchos = corta(&[], &["a", "b", "c", "d", "e", "f"], &[]).unwrap();
        assert_eq!(muchos, "6 files have unsaved changes (\"a\", \"b\", \"c\" and 3 more): they get lost.");
        let justos = corta(&[], &["a", "b", "c", "d"], &[]).unwrap();
        assert_eq!(justos, "4 files have unsaved changes (\"a\", \"b\", \"c\" and \"d\"): they get lost.");
    }
}
