//! Una conversación con una IA: la lleva por dentro y la enseña.

mod a_mitad;
mod al_dia;
mod antes;
mod at_work;
mod away;
mod away_limits;
mod back;
mod cache_readout;
mod conectar;
mod conexiones;
mod copiar;
mod crew;
mod desde_fuera;
mod elegir;
mod en_marcha;
mod enlaces;
mod globo;
mod ha_cambiado;
mod hojas;
mod images;
mod ir;
mod limit;
mod lock;
mod medidor;
mod metrics;
mod movil;
mod nota;
mod own;
mod ordenar;
mod pasos;
pub use pasos::imagen;
mod pago;
mod permiso;
mod piezas;
mod redactar;
mod refresh;
mod rest;
mod retrato;
#[cfg_attr(not(feature = "studio"), path = "no_shot.rs")]
mod shot;
mod suggestion;
mod titulo;
mod twice;
mod vista;
mod volver;

use std::borrow::Cow;
use std::collections::{HashMap, HashSet, VecDeque};
use std::path::PathBuf;
use std::sync::Arc;
use std::time::{Duration, Instant};

use gpui_kit::component::input::{Enter, Escape, IndentInline, InputEvent, MoveDown, MoveToNextWord, MoveUp, TextareaState};
use gpui_kit::component::message_scroller::{MessageScroller, MessageScrollerState};

use gpui_kit::assets::IconName;
use gpui_kit::component::StyledExt as _;
use gpui_kit::*;
use rust_i18n::t;

use crate::agentes::Agentes;
use crate::archivo::Punto;
use crate::ayuda::{Ayuda, Preparador, Tidy};
use crate::cambios::Turnos;
use crate::capas;
use crate::charla::{Charla, Pieza, Toque};
use crate::claves::{Claves, Lleva};
use crate::copias::Copias;
use crate::cuentas::{Cuentas, Paso};
use crate::guardado::{self, Gusto, HiloGuardado};
use crate::handoff::busy::Restoring;
use crate::hilo::Estado;
use crate::historial;
use crate::ias::{Habla, Ia, Instaladas};
use crate::listas::Listas;
use crate::marcar::{Marcado, Zona};
use crate::memory::{self, server::Tools};
use crate::sistema::Despierto;
use crate::modelos::default_label;
use crate::motion;
use crate::motor::acp::Acp;
use crate::motor::claude::{self, Claude, Guard};
use crate::motor::codex::Codex;
use crate::motor::herramienta::{primera_linea, recorta};
use crate::motor::{
    Arranque, Capacidades, FALTA_ENTRAR, Imagen, Lengua, Limite, Motor, Orden, Permiso, Suceso, YA_NO_ESTA,
};
use crate::piezas::{ahora, nombre_de};
use crate::selector::{Cual, Selector};
use crate::sugerencias::ahead::{Sent, Walk};
use crate::sugerencias::typed::Typed;
use crate::sugerencias::{Contexto, Elegido, Sugerencias};
use crate::tema::ConTintes as _;
use crate::volver::learned;

use crate::own_commands::Own;
use medidor::Medidor;
use nota::Nota;
use refresh::Refresh;
use volver::{Volver, juntas};
pub use volver::Aparte;
use permiso::Borrador;
pub use desde_fuera::nombre_del_estado;
pub use rest::looks_every;
pub use hojas::Hoja;
#[cfg(feature = "studio")]
pub use pasos::{DeDonde, open_picture};
pub use pasos::sitio_de;
pub use permiso::Tecla;
pub use crew::DecepticonDockerHost;
pub use pasos::turns::FocusView;

pub use permiso::{Dejar, Permitir};
pub use shot::video_order;
pub use retrato::{AgenteAnterior, AgenteSiguiente, Retrato, Suyo};
pub use redactar::{
    Adjunto, Modo, SIN_PREGUNTAR, a_la_izquierda, boton_de_modo, invita, modo_con, modo_para, modos, modos_de, recupera,
    replace_box,
};

/// Told apart by its words and saved in chats with them: it stays as it is, and `dicho_ya` says it in the person's language.
pub(crate) const FALTA_PROGRAMA: &str = "No está instalado en este ordenador.";
/// With less height than this, what is above the box takes less: what is needed is to read.
const HUECO_BAJO: Pixels = px(360.);
/// Con menos ancho que esto, lo que no es lo principal solo se dice al pasar por encima.
const ESTRECHA: Pixels = px(600.);

fn estrecha(hueco: Option<Bounds<Pixels>>) -> bool {
    hueco.is_some_and(|hueco| hueco.size.width < ESTRECHA)
}

/// What an engine is opened for.
#[derive(Clone, Copy, PartialEq)]
enum Opens {
    /// Where the chat stands: it is the chat's own.
    Resumed,
    /// A new session, with nothing of this one.
    Fresh,
    /// Beside the chat, to ask it something and throw it away: it resumes where the chat stands, leaves nothing on disk
    /// and can use no tool.
    Aside,
}

pub use crew::{Ask, CardState, CrewNote, guards};

/// Lo que la conversación le cuenta al taller.
pub enum AvisoHilo {
    /// Ha cambiado algo de lo que se guarda o se ve en la lista.
    Cambia,
    /// Ha pasado de un estado a otro.
    Estado(Estado),
    Limites(Vec<Limite>),
    /// Que se haga eso con esa IA: instalarla, entrar o ponerla al día. Cómo va se ve aquí mismo.
    Pide(Ia, Paso),
    /// Abrir «Tus IA»: por una, y empezando ya algo con ella.
    Conecta(Option<Ia>, Option<Paso>),
    /// Abrir «Claves y proveedores».
    Claves,
    /// Que se abra ese archivo, y en ese sitio si lo dice.
    Archivo(PathBuf, Option<Punto>),
    /// Que se vea el esquema de sus agentes en el sitio del chat, o a su lado.
    Esquema,
    EsquemaAlLado,
    /// Abrir al lado otro hilo con esa IA y lo que hay escrito aquí.
    SigueCon(Ia, Recado),
    /// El mensaje al que había que ir ya no está.
    NoSale,
    /// Enseñar lo que ha cambiado desde que se le escribió.
    VeCambios,
    /// Abrir al lado otro hilo que sigue desde un mensaje de este.
    Aparte(Box<Aparte>),
    /// Something of the agent crew.
    Crew(CrewNote),
    /// The project's shots, on this one if it says which.
    #[cfg_attr(not(feature = "studio"), allow(dead_code))]
    Studio(Option<String>),
}

#[derive(Clone, Default)]
pub struct Recado {
    pub texto: String,
    pub adjuntos: Vec<Adjunto>,
}

impl Recado {
    fn vacio(&self) -> bool {
        self.texto.trim().is_empty() && self.adjuntos.is_empty()
    }
}

pub struct Conversacion {
    pub hilo: HiloGuardado,
    pub estado: Estado,
    charla: Charla,
    /// El texto con formato de cada respuesta, hecho la primera vez que se ve.
    textos: HashMap<usize, piezas::Escrito>,
    abiertas: HashSet<usize>,
    marcado: Marcado,
    /// Los pasos seguidos que se juntan en una línea, y las imágenes que han salido en ellos.
    tandas: pasos::Tandas,
    /// The turns opened whole in the focus view.
    turns: pasos::turns::Opened,
    miniaturas: pasos::Miniaturas,
    /// How long the steps under way have been going.
    clock: pasos::Clock,
    /// The image open large, if there is one.
    viewer: Option<(Entity<crate::viewer::Viewer>, Subscription)>,
    /// Si en su sitio se ve lo hablado o el esquema de sus agentes.
    hojas: hojas::Hojas,
    lista: Entity<MessageScrollerState>,
    /// El mensaje al que se va desde el buscador.
    ida: ir::Ida,
    /// The room the chat has, known since it is first placed.
    hueco: Option<Bounds<Pixels>>,
    /// The room the time and the way to stop have, left of the buttons of the box.
    hueco_dicho: Option<Pixels>,
    entrada: Entity<TextareaState>,
    /// Lo que dice el cuadro cuando está vacío.
    dice: SharedString,
    adjuntos: Vec<Adjunto>,
    /// Lo que se le ha escrito mientras trabaja y aún no ha leído, y lo que sale cuando acabe.
    de_camino: a_mitad::DeCamino,
    cola: VecDeque<Recado>,
    /// The alarm of `/away` has just closed its AI: what is in line does not go by itself to one with no limits, but with
    /// what the person writes next.
    line_waits: bool,
    /// Lo último que se mandó, para devolverlo si no llegó a nada.
    enviado: Recado,
    nota: Nota,
    /// What has been handed to the agent crew from here.
    crew: crew::Cards,
    /// The next message is a shared start to several chats and must not auto-route away from them.
    skip_auto_route: bool,
    /// The context refresh: when it happens and the wait for the fresh session.
    refresh: Refresh,
    /// The plan's limit, and the wait until it resets.
    limit: limit::Limit,
    /// The count towards closing its AI while it is idle.
    rest: rest::Rest,
    /// `/away`: whether it works on until it is done with nobody in front.
    away: away::AwayMode,
    /// The turn that is on has been stopped by the person: it is not one cut off.
    stopped_by_the_person: bool,
    /// What it has said on its own since the last turn is about to be saved.
    saves_alone: Option<Task<()>>,
    /// Never asleep while it works, also with nobody in front.
    awake: Option<Despierto>,
    /// The next message as Claude suggests it, in grey in the empty box.
    suggestion: suggestion::Suggestion,
    /// The grey that finishes what is being typed.
    typed: Typed,
    /// Where the arrows are in what was sent here.
    walk: Walk,
    motor: Option<Motor>,
    /// Con qué se paga lo que está abierto: si se ha elegido otra cosa, vale desde el próximo mensaje.
    abierta_con: Option<String>,
    /// The folder what is open was locked to, to know whether it is still the one asked for.
    abierta_lock: Option<String>,
    /// The named Claude account what is open runs with: if another is picked, it reopens.
    abierta_account: Option<String>,
    /// Qué claves se le dieron al abrirla, sin decirlas: para saber si ahora son otras.
    claves_dadas: String,
    escucha: Task<()>,
    conexion: conectar::Conexion,
    /// La última vez no ha podido abrirse: no se prueba otra vez a cada letra, sino al mandar.
    se_resiste: bool,
    permisos: VecDeque<Permiso>,
    borrador: Borrador,
    /// Lo que la IA tiene en marcha por detrás, cada cosa con su frase.
    de_fondo: Vec<String>,
    /// The helpers OpenCode has at work, which go on when the turn ends, each by what it does.
    helpers: Vec<String>,
    /// When anything was last heard of its AI, and what looks at that while there are helpers.
    engine_heard: Instant,
    helpers_watch: Option<Task<()>>,
    /// Lo mismo, y sus agentes, con todo lo que se sabe de cada uno.
    agentes: Agentes,
    en_marcha: en_marcha::EnMarcha,
    tecla: Tecla,
    /// A first press of Esc, waiting for the second, and what takes its hint away.
    armed: twice::Armed,
    hint: Task<()>,
    /// La lista que sale al escribir «/» o «@».
    sugerencias: Entity<Sugerencias>,
    /// La lista para cambiar de modelo o de IA, mientras está abierta.
    selector: Option<(Entity<Selector>, Subscription)>,
    medidor: Medidor,
    cache: crate::motor::cache::Readout,
    /// End-of-turn metrics by closing answer piece.
    turn_metrics: metrics::Metrics,
    movil: movil::ConElMovil,
    conexiones: conexiones::Conexiones,
    /// Con cuál dice que está y cuánto dice que piensa: puede no ser lo que se le ha pedido.
    modelo_en_uso: Option<String>,
    esfuerzo_en_uso: Option<String>,
    /// Lo que estaba elegido la última vez que se supo con cuál iba. Ahí se vuelve si dice que no a un cambio.
    antes: Gusto,
    desde: Option<Instant>,
    /// Los segundos del último turno, si ha sido de esperar.
    tardo: Option<u64>,
    cargando: bool,
    /// Ya se ha dicho que no se puede guardar.
    sin_guardar: bool,
    /// Se le está buscando un título.
    titulando: bool,
    /// Lo que ha pasado mientras no había nadie delante, si se ofrece o ya está contado.
    al_dia: al_dia::AlDia,
    /// Cuánto ha cambiado en el último turno.
    ha_cambiado: ha_cambiado::HaCambiado,
    /// Lo escrito, ordenado antes de mandarlo.
    preparador: Entity<Preparador>,
    /// El programa que tiene abierta esta misma conversación. Mientras la tenga, aquí no se escribe:
    /// se mezclarían las dos.
    abierta_en: Option<Cow<'static, str>>,
    de_todos_modos: bool,
    /// Se están llevando sus cambios de una carpeta a otra: hasta que acabe no se manda nada.
    de_mudanza: bool,
    /// The files are going back from this chat.
    restoring: bool,
    /// A message waits because files it would see are going back.
    held: bool,
    /// Lo que se está enseñando de volver atrás.
    volver: Volver,
    /// Quien apunta cómo estaban los archivos. Se pone la primera vez que hace falta.
    apuntador: Option<volver::Apuntador>,
    /// The checkpoints around each turn, to see what commands changed.
    turn_files: volver::TurnFiles,
    /// The shot that is being written or made from here.
    shot_card: shot::OpenCard,
    _oyen: [Subscription; 10],
}

impl EventEmitter<AvisoHilo> for Conversacion {}

impl Focusable for Conversacion {
    fn focus_handle(&self, cx: &App) -> FocusHandle {
        self.entrada.focus_handle(cx)
    }
}

impl Conversacion {
    pub fn nueva(mut hilo: HiloGuardado, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let entrada = cx.new(|cx| TextareaState::new(window, cx).auto_grow(1, 10).submit_on_enter(true));
        recupera(&std::mem::take(&mut hilo.borrador), &entrada, window, cx);
        let oye_entrada = cx.subscribe_in(&entrada, window, |este, _, suceso: &InputEvent, window, cx| {
            match suceso {
                InputEvent::PressEnter { shift: false, secondary } => este.envia(*secondary, window, cx),
                InputEvent::Change => {
                    este.ha_escrito(cx);
                }
                _ => {}
            }
        });
        // Ahí se sabe cómo se llama el modelo con el que va.
        let mira_listas = cx.observe_global::<Listas>(|_, cx| cx.notify());
        let mira_cuentas = cx.observe_global::<Cuentas>(Self::mira_su_cuenta);
        let mira_claves = cx.observe_global::<Claves>(|_, cx| cx.notify());
        let este = cx.weak_entity();
        let contexto = move |cx: &App| este.read_with(cx, |este, cx| este.para_la_lista(cx)).unwrap_or_default();
        let sugerencias = cx.new(|cx| Sugerencias::nueva(&entrada, contexto, cx).por_encima());
        let oye_sugerencias = cx.subscribe_in(&sugerencias, window, |este, _, elegido, window, cx| match elegido {
            Elegido::Modo(modo) => este.pon_modo(modo, cx),
            Elegido::Modelo(valor) => {
                let gusto = este.uso().con_modelo(Some(valor.clone()), &este.sabe(cx));
                este.pon_modelo(&gusto, cx);
            }
            Elegido::Ia(ia) => este.sigue_con(*ia, cx),
            Elegido::Own(own) => este.run_own(own.clone(), cx),
            Elegido::Modelos(pide) => este.abre(Cual::Modelo(este.hilo.ia), pide, window, cx),
            Elegido::Ias(pide) => este.abre(Cual::Otras, pide, window, cx),
        });
        let preparador = cx.new(|_| Preparador::default());
        let oye_preparador = cx.subscribe_in(&preparador, window, Self::oye_al_preparador);
        let mira_preparador = cx.observe(&preparador, |_, _, cx| cx.notify());
        // Al encender o apagar algo de lo que hace kiri, su botón sale o se va.
        let mira_ayuda = cx.observe_global::<Ayuda>(|_, cx| cx.notify());
        let mira_archivos = cx.observe_global::<Restoring>(Self::files_are_back);
        let watches_focus = cx.observe_global::<FocusView>(Self::measure_all);
        back::joins(cx);
        let de_antes = hilo.sesion.is_some() || !hilo.antes.is_empty() || guardado::hay_charla(&guardado::sitio(), hilo.id);
        Listas::recuerda(hilo.ia, &hilo.proyecto, cx);
        let lista = cx.new(|cx| MessageScrollerState::new(0, cx));
        cx.observe(&lista, |_, _, cx| cx.notify()).detach();
        cx.observe_self(Self::crew_settles).detach();
        let mut este = Self {
            estado: if de_antes { Estado::Duerme } else { Estado::Quieta },
            charla: Charla::default(),
            textos: HashMap::new(),
            abiertas: HashSet::new(),
            marcado: Marcado::nuevo(cx, Self::dibuja),
            tandas: pasos::Tandas::default(),
            turns: Default::default(),
            miniaturas: pasos::Miniaturas::default(),
            clock: pasos::Clock::default(),
            viewer: None,
            hojas: hojas::Hojas::default(),
            lista,
            ida: ir::Ida::default(),
            hueco: None,
            hueco_dicho: None,
            entrada,
            dice: "".into(),
            adjuntos: vec![],
            de_camino: a_mitad::DeCamino::default(),
            cola: VecDeque::new(),
            line_waits: false,
            enviado: Recado::default(),
            nota: Nota::default(),
            crew: Default::default(),
            skip_auto_route: false,
            refresh: Refresh::default(),
            limit: Default::default(),
            rest: Default::default(),
            away: away::AwayMode::opened(hilo.id),
            stopped_by_the_person: false,
            saves_alone: None,
            awake: None,
            suggestion: suggestion::Suggestion::default(),
            typed: Typed::default(),
            walk: Walk::default(),
            motor: None,
            abierta_con: None,
            abierta_lock: None,
            abierta_account: None,
            claves_dadas: String::new(),
            escucha: Task::ready(()),
            conexion: conectar::Conexion::default(),
            se_resiste: false,
            permisos: VecDeque::new(),
            borrador: Borrador::default(),
            de_fondo: vec![],
            helpers: vec![],
            engine_heard: Instant::now(),
            helpers_watch: None,
            agentes: Agentes::default(),
            en_marcha: en_marcha::EnMarcha::default(),
            tecla: Tecla::default(),
            armed: twice::Armed::default(),
            hint: Task::ready(()),
            sugerencias,
            selector: None,
            medidor: Medidor::de(hilo.lleno, cx),
            cache: Default::default(),
            turn_metrics: Default::default(),
            movil: movil::ConElMovil::default(),
            conexiones: conexiones::Conexiones::default(),
            modelo_en_uso: None,
            esfuerzo_en_uso: None,
            antes: elegir::lo_elegido(&hilo),
            desde: None,
            tardo: None,
            cargando: false,
            sin_guardar: false,
            titulando: false,
            al_dia: al_dia::AlDia::default(),
            ha_cambiado: ha_cambiado::HaCambiado::default(),
            preparador,
            abierta_en: None,
            de_todos_modos: false,
            de_mudanza: false,
            restoring: false,
            held: false,
            volver: Volver::default(),
            apuntador: None,
            turn_files: Default::default(),
            shot_card: None,
            _oyen: [
                oye_entrada, mira_listas, mira_cuentas, mira_claves, oye_sugerencias, oye_preparador, mira_preparador,
                mira_ayuda, mira_archivos, watches_focus,
            ],
            hilo,
        };
        if de_antes {
            este.trae_lo_de_antes(cx);
            este.la_tiene_otro(cx);
        } else if este.hilo.mudado.is_none() {
            este.empieza_sin_saber_nada(cx);
        }
        este.brings_back_its_card(window, cx);
        este
    }

    /// Mira si otro programa tiene abierta esta conversación.
    fn la_tiene_otro(&mut self, cx: &mut Context<Self>) -> bool {
        if self.motor.is_some() || self.hilo.ia != Ia::Claude || self.de_todos_modos {
            return false;
        }
        let antes = self.abierta_en.clone();
        // Si va a seguir en otra que sale de esta, no se mezcla nada.
        let suya = self.hilo.sesion.as_deref().filter(|_| self.hilo.corte.is_none());
        self.abierta_en = suya.and_then(historial::abierta_en);
        if self.abierta_en != antes {
            cx.notify();
        }
        if antes.is_none() && self.abierta_en.is_some() {
            // Al cerrarla allí, aquí se puede seguir sin tener que tocar nada.
            cx.spawn(async move |este, cx| {
                loop {
                    cx.background_executor().timer(Duration::from_secs(2)).await;
                    if !matches!(este.update(cx, |este, cx| este.la_tiene_otro(cx)), Ok(true)) {
                        return;
                    }
                }
            })
            .detach();
        }
        self.abierta_en.is_some()
    }

    pub(super) fn sigue_de_todos_modos(&mut self, cx: &mut Context<Self>) {
        self.de_todos_modos = true;
        self.abierta_en = None;
        cx.notify();
    }

    pub fn trabaja(&self) -> bool {
        self.desde.is_some()
    }

    /// Si hay algún tiempo corriendo en lo que se ve: el suyo o el de un agente.
    pub fn corre_el_tiempo(&self) -> bool {
        self.trabaja() || self.agentes.trabajando() > 0
    }

    /// Si cerrarla ahora cortaría algo: está en ello, espera una respuesta o tiene cosas de fondo.
    pub fn ocupada(&self) -> bool {
        self.trabaja() || !self.permisos.is_empty() || self.has_behind() || self.restoring
    }

    /// Commands it has left running, or helpers at work: they go on after a turn, and closing it ends them.
    fn has_behind(&self) -> bool {
        !self.de_fondo.is_empty() || !self.helpers.is_empty()
    }

    /// Whether files this chat works with are going back: nothing is sent to its AI meanwhile.
    fn waits_for_files(&self, cx: &App) -> bool {
        Restoring::covers(&self.hilo.proyecto, cx)
    }

    /// Said by another chat that they are: what is written stays in the box.
    fn says_files_are_going_back(&mut self, cx: &mut Context<Self>) -> bool {
        let waits = self.waits_for_files(cx);
        if waits && !self.restoring {
            self.volver = Volver::Dice { que: t!("handoff.back.restoring").into_owned(), mal: false };
            cx.notify();
        }
        waits
    }

    fn files_are_back(&mut self, cx: &mut Context<Self>) {
        if !self.held || self.waits_for_files(cx) || self.trabaja() || self.de_mudanza {
            return;
        }
        self.held = false;
        if let Some(first) = self.cola.pop_front() {
            self.manda(first, cx);
        }
    }

    /// Cómo se ve desde fuera. Con agentes en marcha sigue trabajando, aunque ella haya acabado de hablar.
    pub fn por_fuera(&self) -> Estado {
        match self.estado {
            Estado::Quieta | Estado::Lista if self.agentes.en_corto().is_some() => Estado::Trabaja,
            otro => otro,
        }
    }

    /// Lo mismo en una o dos palabras. De quien tiene agentes, cuántos son.
    pub fn en_corto(&self) -> String {
        let estado = self.por_fuera();
        let suyos = self.agentes.en_corto().filter(|_| estado == Estado::Trabaja);
        suyos.unwrap_or_else(|| estado.palabra().into())
    }

    /// Una línea para la lista: lo que hace o lo último que dijo.
    pub fn resumen(&self) -> String {
        let palabra = self.estado.palabra();
        if let (Some(dicho), Estado::Trabaja) = (self.agentes.dicho(), self.por_fuera())
            && self.agentes.trabajando() > 0
        {
            dicho
        } else if let (Some(de_fondo), Estado::Lista | Estado::Quieta) = (self.dicho_de_fondo(), self.estado) {
            de_fondo
        } else if palabra.is_empty() {
            self.charla.ultima_frase().map(|f| recorta(f, 80)).unwrap_or_default()
        } else {
            palabra.to_string()
        }
    }

    /// «Sigue de fondo: npm run dev».
    fn dicho_de_fondo(&self) -> Option<String> {
        let mut behind = self.de_fondo.iter().chain(&self.helpers);
        let una = behind.next()?;
        Some(match behind.count() {
            0 => t!("chat.background_one", what = recorta(&primera_linea(una), 80)).into_owned(),
            more => t!("chat.background_many", count = more + 1).into_owned(),
        })
    }

    /// Quien mira ya lo ha visto: deja de llamar.
    pub fn vista(&mut self, cx: &mut Context<Self>) {
        if matches!(self.estado, Estado::Lista | Estado::Fallo) {
            self.pasa_a(Estado::Quieta, cx);
        }
    }

    /// The computer does not go to sleep while it works, or its helpers do. Waiting for the person does not count: that
    /// could be all night.
    fn keeps_awake(&mut self) {
        let works = self.por_fuera() == Estado::Trabaja || !self.helpers.is_empty();
        self.awake = works.then(|| self.awake.take().unwrap_or_else(Despierto::nuevo));
    }

    fn pasa_a(&mut self, estado: Estado, cx: &mut Context<Self>) {
        // A turn starts: what was suggested was for before it.
        if estado == Estado::Trabaja {
            self.suggestion.forget();
        }
        if self.estado != estado {
            self.estado = estado;
            cx.emit(AvisoHilo::Estado(estado));
            cx.notify();
        }
        self.keeps_awake();
    }

    // -----------------------------------------------------------------------------------------
    // El motor

    /// Pone en marcha la IA si no lo está. Devuelve si hay con quién hablar.
    fn arranca(&mut self, cx: &mut Context<Self>) -> bool {
        if self.motor.is_some() {
            return true;
        }
        if self.la_tiene_otro(cx) || self.la_estan_cambiando(cx) {
            return false;
        }
        self.se_resiste = !self.la_abre(cx);
        !self.se_resiste
    }

    /// La IA se cierra y ya no se la oye. Con el mensaje siguiente se abre otra vez.
    fn suelta_el_motor(&mut self) {
        self.refuse_what_waits_on_the_lock();
        self.motor = None;
        self.escucha = Task::ready(());
        self.sin_el_movil();
        self.refresh.session_gone();
        // What it had running went with it.
        self.de_fondo.clear();
        self.helpers.clear();
        self.agentes.se_acabo();
        self.keeps_awake();
    }

    fn la_abre(&mut self, cx: &mut Context<Self>) -> bool {
        let (motor, sucesos) = match self.builds_engine(Opens::Resumed, cx) {
            Some(Ok(abierta)) => abierta,
            Some(Err(porque)) => {
                self.nueva_pieza(Pieza::Error(porque), cx);
                return false;
            }
            None => return false,
        };
        self.motor = Some(motor);
        self.rest.new_engine();
        self.abierta_con = self.hilo.clave_de.clone();
        self.abierta_lock = self.hilo.lock.clone();
        self.abierta_account = self.hilo.account.clone();
        self.claves_dadas = Claves::huella(self.hilo.ia, self.hilo.clave_de.as_deref(), cx);
        self.pide_el_movil();
        self.escucha = cx.spawn(async move |este, cx| Self::hear(este, sucesos, cx).await);
        true
    }

    /// Starts its AI's program, with what the chat has chosen. It does not take anything's place: that is for whoever
    /// asked. Nothing, for an AI that only has a terminal, or beside the chat for one that is not Claude.
    fn builds_engine(
        &self,
        opens: Opens,
        cx: &App,
    ) -> Option<Result<(Motor, smol::channel::Receiver<Suceso>), String>> {
        let Some(encontrada) = Instaladas::de(self.hilo.ia, cx) else { return Some(Err(FALTA_PROGRAMA.into())) };
        let (ia, clave_de) = (self.hilo.ia, self.hilo.clave_de.as_deref());
        let Lleva { mut paga, delante, modelo } = match Claves::que_lleva(ia, clave_de, self.hilo.modelo.as_deref(), cx) {
            Ok(lleva) => lleva,
            Err(porque) => return Some(Err(porque)),
        };
        let (retoma, modelo) = (self.hilo.retoma().filter(|_| opens != Opens::Fresh), modelo.as_deref());
        let aside = opens == Opens::Aside;
        if aside && self.hilo.ia != Ia::Claude {
            return None;
        }
        if self.hilo.ia == Ia::KiriAgent {
            let chosen = modelo.unwrap_or_else(|| crate::motor::native::client::default_model());
            let arranque = Arranque {
                programa: PathBuf::from("kiri-agent"),
                argumentos: vec![],
                entorno: vec![],
                paga: Default::default(),
                carpeta: self.hilo.proyecto.clone(),
                account_dir: None,
            };
            return Some(match Motor::arranca_native(&arranque, chosen) {
                Ok((motor, sucesos)) => {
                    if let Some(effort) = self.hilo.esfuerzo.clone() {
                        motor.dice(Orden::Esfuerzo(effort));
                    }
                    motor.dice(Orden::Modo(self.hilo.modo.clone()));
                    Ok((motor, sucesos))
                }
                Err(error) => Err(t!("chat.failed_to_open", error = error).into_owned()),
            });
        }
        let esfuerzo = self.hilo.esfuerzo.as_deref();
        let (proyecto, modo) = (self.hilo.proyecto.to_string_lossy().into_owned(), self.hilo.modo.as_str());
        let mut away_held = false;
        let memory = Tools::new(&self.hilo.proyecto, ia.nombre(), self.hilo.id);
        let (argumentos, lengua): (Vec<String>, Box<dyn Lengua>) = match self.hilo.ia.ficha().habla {
            Habla::Claude => {
                let elegido = retoma.is_some() || modelo.is_some() || esfuerzo.is_some();
                let claude = Claude::nueva(elegido).suggesting(!aside && self.asks_for_suggestions(cx)).in_mode(modo);
                let mut arguments = claude::argumentos(retoma, modelo, esfuerzo, modo);
                arguments.extend(memory.iter().flat_map(Tools::for_claude));
                match aside {
                    true => (learned::aside(arguments), Box::new(claude.guarded(Guard::NoTools))),
                    false => {
                        let guard = self.guard();
                        away_held = matches!(guard, Guard::Away(..));
                        (arguments, Box::new(claude.guarded(guard)))
                    }
                }
            }
            Habla::Codex => {
                let argumentos = delante.into_iter().chain(["app-server".into()]).collect();
                (argumentos, Box::new(Codex::nueva(&proyecto, retoma, modelo.map(Into::into), modo).with_memory(memory)))
            }
            Habla::Native => return None,
            Habla::Comun(argumentos) => {
                let mut acp = Acp::nueva(&proyecto, retoma.map(|retoma| retoma.sesion.into())).with_memory(memory);
                // Of these, only OpenCode can be opened to ask kiri about everything, for `/away`.
                if ia == Ia::OpenCode {
                    let (limits, asks) = self.holds_opencode(&mut paga);
                    // A role that changes nothing is opened the same way: or else it would act without being asked about.
                    let role = self.crew_reads_only();
                    if role && !asks && !away_limits::hold_for_role(&mut paga) {
                        return Some(Err(t!("crew.unguarded").into_owned()));
                    }
                    (acp, away_held) = (acp.held_to(limits, asks), asks);
                    // And then with a process to itself: a shared one was opened with something else.
                    if !role {
                        acp = acp.in_company();
                    }
                }
                (argumentos.iter().map(|a| a.to_string()).collect(), Box::new(acp))
            }
            Habla::SoloTerminal => return None,
        };
        let mut entorno = if self.hilo.ia == Ia::Claude { claude::entorno(Ayuda::puesta(cx).pasos) } else { vec![] };
        // Beside the chat nothing is written down, the copies of files neither. The rest stays: it changes what tools it
        // lists, and with that whether the conversation is read from the cache.
        entorno.retain(|one| !aside || *one != claude::CON_PUNTOS);
        let account_dir = (self.hilo.ia == Ia::Claude)
            .then(|| self.hilo.account.as_deref())
            .flatten()
            .and_then(claude::account_config_dir);
        if account_dir.is_some() {
            // A named account works from its own folder, never with a paid key chosen for the thread.
            paga = Default::default();
        }
        let arranque = Arranque {
            programa: encontrada.programa,
            argumentos,
            entorno,
            paga,
            carpeta: self.hilo.proyecto.clone(),
            account_dir,
        };
        let (mut motor, sucesos) = match Motor::arranca(&arranque, lengua) {
            Ok(motor) => motor,
            Err(error) => {
                let carpeta = &self.hilo.proyecto;
                let porque = if carpeta.is_dir() {
                    t!("chat.failed_to_open", error = error).into_owned()
                } else {
                    t!("chat.folder_gone", folder = carpeta.display()).into_owned()
                };
                return Some(Err(porque));
            }
        };
        motor.away_held = away_held;
        // Claude ya lo lleva en sus argumentos; las demás se lo guardan hasta que están listas.
        if self.hilo.ia != Ia::Claude {
            let modelo = self.hilo.modelo.clone().map(Orden::Modelo);
            let esfuerzo = self.hilo.esfuerzo.clone().map(Orden::Esfuerzo);
            modelo.into_iter().chain(esfuerzo).for_each(|orden| motor.dice(orden));
        }
        // Codex también ha nacido sabiéndolo.
        let se_le_dice = matches!(self.hilo.ia.ficha().habla, Habla::Comun(_)) && redactar::se_le_dice_el_modo(self.hilo.ia);
        if se_le_dice && self.hilo.modo != "default" {
            motor.dice(Orden::Modo(self.hilo.modo.clone()));
        }
        Some(Ok((motor, sucesos)))
    }

    /// Passes on what an open engine says, until it says no more.
    async fn hear(este: WeakEntity<Self>, sucesos: smol::channel::Receiver<Suceso>, cx: &mut AsyncApp) {
        while let Ok(primero) = sucesos.recv().await {
            let mut lote = vec![primero];
            while let Ok(otro) = sucesos.try_recv() {
                lote.push(otro);
            }
            let sigue = este.update(cx, |este, cx| {
                for suceso in lote {
                    este.pasa(suceso, cx);
                }
                // Its agents may have ended without its own state changing.
                este.keeps_awake();
                este.notes_where_it_stands(cx);
                cx.notify();
            });
            if sigue.is_err() {
                return;
            }
            // At the pace of the lines: more is not seen, and each time the chat is made again.
            cx.background_executor().timer(motion::WORKING).await;
        }
    }

    fn pasa(&mut self, suceso: Suceso, cx: &mut Context<Self>) {
        self.away.heard();
        self.engine_heard = Instant::now();
        if rest::stirs(&suceso) {
            self.rest.stirs();
        }
        let suceso = match suceso {
            // Aunque se vaya sin quejarse, lo que se le mandó se queda sin contestar.
            Suceso::Cerrado(None) if self.trabaja() => Suceso::Cerrado(Some(t!("chat.closed_halfway").into_owned())),
            otro => otro,
        };
        // It comes when the turn is over, and changes nothing else: not the state, not the chat, not what is saved.
        if let Suceso::Suggestion(text) = &suceso {
            let working = self.trabaja();
            return self.suggestion.arrives(text, working);
        }
        if suceso == Suceso::DeNuevo {
            self.apunta_de_donde_viene();
        }
        let suceso = self.si_es_de_la_clave(suceso, cx);
        Turnos::hace(self.hilo.id, &suceso, cx);
        self.apunta_lo_que_hace(&suceso, cx);
        images::write_down(&suceso);
        self.clock.hears(&suceso, Instant::now());
        let toque = self.charla.aplica(&suceso);
        if toque != Toque::Nada {
            self.saves_what_it_says_alone(cx);
        }
        self.repinta(toque, cx);
        if let Some((id, toque)) = self.agentes.aplica(&suceso) {
            self.le_ha_pasado(&id, toque, cx);
        }
        match suceso {
            Suceso::Lista(dice) => self.dice_lo_que_sabe(dice, cx),
            Suceso::Sesion(id) => {
                self.cache.session(&id);
                self.ya_esta_dentro(cx);
                if self.hilo.sesion.as_deref() != Some(&id) {
                    self.hilo.esta_en(id);
                    cx.emit(AvisoHilo::Cambia);
                }
            }
            // Its AI may move itself out of asking, as after a plan: a role that changes nothing is put back.
            Suceso::Modo(modo) if self.crew_reads_only() && !matches!(modo.as_str(), "default" | "plan") => {
                if crew::puts_back(self.hilo.ia, &modo, &mut self.crew.put_back) {
                    self.manda_al_motor(Some(Orden::Modo("default".into())), cx);
                }
            }
            Suceso::Modo(modo) if self.hace_caso_al_modo(&modo) => {
                self.hilo.modo = modo;
                self.away_checks_folder(cx);
                cx.emit(AvisoHilo::Cambia);
            }
            Suceso::Modelo(modelo) => {
                self.cache.model(&modelo);
                self.modelo_en_uso = Some(modelo);
            }
            Suceso::Esfuerzo(nivel) => self.esfuerzo_en_uso = nivel,
            Suceso::Rechaza(cambio) => self.ha_dicho_que_no(&cambio, cx),
            Suceso::Limites(limites) => {
                self.limit.hears(&limites);
                cx.emit(AvisoHilo::Limites(limites));
            }
            Suceso::Refused(resets) => self.limit.refuses(resets),
            Suceso::Credits => self.spends_credits(cx),
            Suceso::Lleno(lleno) => self.se_llena(lleno, cx),
            Suceso::Cache(read) => self.cache.request(read),
            Suceso::Output(tokens) => self.turn_metrics.hears_output(tokens),
            Suceso::Texto(chunk) => self.turn_metrics.hears_text(&chunk, Instant::now()),
            Suceso::Pensando(chunk) => self.turn_metrics.hears_text(&chunk, Instant::now()),
            Suceso::Tools(tools) => self.cache.tools(&tools),
            Suceso::DeNuevo => {
                self.cache.forget();
                self.turn_metrics.forget_output();
                self.suggestion.forget();
                self.se_ha_vaciado(cx);
                self.empieza_otro_archivo();
                self.empieza_sin_saber_nada(cx);
            }
            Suceso::Persona { texto, imagenes } => self.ha_escrito_fuera(texto, imagenes, cx),
            Suceso::Movil(como) => self.va_el_movil(como, cx),
            Suceso::Conexiones(dicho) => self.dice_sus_conexiones(dicho, cx),
            Suceso::Permiso(permiso) => self.pide_permiso(permiso, cx),
            Suceso::RanUnasked(what) => self.away_ran_unasked(what, cx),
            Suceso::PermisoRetirado(id) => {
                self.permisos.retain(|permiso| permiso.id != id);
                self.siguiente_permiso(cx);
            }
            // Its list of things to do is no step: it can be the last thing before the answer.
            Suceso::Herramienta { nombre, .. } if nombre != "TodoWrite" => self.maybe_ask_to_stop(cx),
            Suceso::Leido(id) => {
                self.refresh.midway.read(&id);
                self.ha_leido(&id, cx);
            }
            Suceso::Devuelto(id) => self.ha_devuelto(&id, cx),
            Suceso::Empieza => {
                self.refresh.begins();
                self.de_camino.entre_turnos = false;
                self.ya_no_se_deshace(cx);
                self.desde.get_or_insert_with(Instant::now);
                self.pasa_a(self.en_marcha(), cx);
            }
            Suceso::ByItself(tool_open) => {
                self.refresh.goes_on_by_itself(tool_open);
                cx.notify();
            }
            Suceso::DeFondo(cosas) => {
                // Claude says when it goes on because of it. The others may do it after the turn, without a word.
                if self.hilo.ia != Ia::Claude && cosas.len() < self.de_fondo.len() && self.trabaja() {
                    self.refresh.something_ended();
                }
                self.de_fondo = cosas;
                cx.emit(AvisoHilo::Cambia);
            }
            Suceso::Helpers(at_work) => {
                // As with a command: the one that set it going may go on after the turn, without a word.
                if at_work.len() < self.helpers.len() && self.trabaja() {
                    self.refresh.something_ended();
                }
                self.helpers = at_work;
                self.keeps_awake();
                self.watches_the_helpers(cx);
                cx.emit(AvisoHilo::Cambia);
            }
            Suceso::FinTurno { error } => {
                self.cache.turn_ends();
                self.acaba(error, false, cx);
            }
            Suceso::Cerrado(error) => {
                self.se_ha_cerrado(error.as_deref());
                self.motor = None;
                self.refresh.session_gone();
                self.sin_el_movil();
                self.se_resiste = error.is_some();
                if self.ocupada() || error.is_some() {
                    self.acaba(error, true, cx);
                }
            }
            _ => {}
        }
    }

    /// La IA dice con qué modo está. Si se ha pedido que no pregunte nada, eso no lo cambia ella: Claude puede ponerse
    /// a planear por su cuenta y quedarse luego en otro. Las del protocolo común los llaman de otra manera.
    fn hace_caso_al_modo(&self, modo: &str) -> bool {
        let suyo = self.hilo.modo.as_str();
        suyo != modo && suyo != SIN_PREGUNTAR && modos(self.hilo.ia).iter().any(|uno| uno.0 == modo)
    }

    /// Lo que esta IA sabe hacer aquí. Vacío si aún no lo ha dicho nunca.
    fn sabe(&self, cx: &App) -> Arc<Capacidades> {
        let propias = Listas::de(self.hilo.ia, &self.hilo.proyecto, cx).unwrap_or_default();
        Claves::sabe(self.hilo.ia, self.hilo.clave_de.as_deref(), propias, cx)
    }

    /// Lo que la lista de «/» y «@» necesita saber de esta conversación.
    fn para_la_lista(&self, cx: &App) -> Contexto {
        let ia = self.hilo.ia;
        Contexto {
            carpeta: Some(self.hilo.proyecto.clone()),
            con: vec![ia],
            ias: vec![],
            otras: Some(Instaladas::cuales(cx).into_iter().filter(|otra| *otra != ia).collect()),
            modo: self.hilo.modo.clone(),
            modos: modos(ia),
            modelo: Some((ia, self.uso().nombre(&self.sabe(cx)).unwrap_or_else(|| default_label().into_owned()))),
            crew: self.hilo.crew.is_none(),
        }
    }

    /// Con el turno en marcha: trabajando, o esperándote si hay algo que contestar.
    fn en_marcha(&self) -> Estado {
        if self.permisos.is_empty() { Estado::Trabaja } else { Estado::Espera }
    }

    fn acaba(&mut self, error: Option<String>, cerrado: bool, cx: &mut Context<Self>) {
        let closed_halfway = cerrado;
        let stopped = self.stopped_by_the_person;
        let lasted = self.desde.take().map(|desde| desde.elapsed());
        let segundos = lasted.map(|lasted| lasted.as_secs());
        self.tardo = segundos.filter(|segundos| error.is_none() && *segundos >= 5);
        self.hilo.cuando = ahora();
        self.acaba_su_turno(cx);
        let last_answer = self.charla.piezas.iter().rposition(|pieza| matches!(pieza, Pieza::Respuesta { .. }));
        let after_person = self.charla.piezas.iter().rposition(|pieza| matches!(pieza, Pieza::Persona { .. }));
        let closing = last_answer.filter(|ix| after_person.is_none_or(|person| *ix > person));
        if error.is_none() && !cerrado
            && let (Some(duration), Some(ix)) = (lasted, closing)
        {
            self.turn_metrics.finish(ix, duration, self.cache.shown.map(|turn| turn.read));
        } else {
            self.turn_metrics.forget_output();
        }
        let falta_entrar = error.as_deref() == Some(FALTA_ENTRAR);
        let ya_no_esta = error.as_deref() == Some(YA_NO_ESTA);
        if falta_entrar || ya_no_esta {
            // Así no sirve: al volver a mandar, arranca otra vez.
            self.suelta_el_motor();
            self.se_resiste = falta_entrar;
        }
        // Con una clave, lo que no vale es la clave: de la cuenta no se sabe nada.
        if falta_entrar && self.hilo.clave_de.is_none() {
            Cuentas::ha_dicho(self.hilo.ia, false, cx);
        }
        self.nota.acaba_el_turno(error.is_none() && !cerrado, &mut self.hilo);
        // A lock set while it worked holds from here, before anything else is sent.
        let stopping = self.refresh.midway.is_stopping();
        self.lock_takes_hold(cx);
        let ended_well = self.turn_ended(error.is_none() && !cerrado);
        // The session that had been asked has gone with the lock.
        let spent = self.away.spent_credits();
        let refused = spent || self.limit.is_refused();
        self.waits_for_the_limit(error.is_none() && !cerrado && !spent, cx);
        let stopped_for_nothing = stopping && ended_well && !self.refresh.midway.stopped();
        if ya_no_esta {
            // Si era de volver a un punto que ya no encuentra, lo hablado sigue estando en el suyo.
            if self.hilo.corte.is_some() {
                self.hilo.empieza_otra();
            }
            (self.hilo.sesion, self.hilo.lleno) = (None, None);
            // A fresh session that is lost before its first turn takes nothing with it: its note still goes.
            if !self.hilo.note_unread() {
                self.hilo.handoff = Default::default();
                self.empieza_sin_saber_nada(cx);
            }
        }
        // Lo que Claude ha dejado de fondo puede seguir preguntando con el turno ya acabado.
        let cerrado = cerrado || falta_entrar || ya_no_esta;
        if cerrado || self.hilo.ia != Ia::Claude {
            self.permisos.clear();
        }
        if cerrado {
            self.de_fondo.clear();
            self.helpers.clear();
            // Lo que no ha llegado a leer no se pierde: sale cuando se vuelva a abrir.
            for recado in self.de_camino.vuelven_todos().into_iter().rev() {
                self.cola.push_front(recado);
            }
        }
        // Only a turn that has ended whole: with something still on its way to it, it goes on with that.
        if segundos.is_some() && self.de_camino.vacio() {
            let failed = error.is_some() || cerrado;
            self.away_turn_ended(away::Ending { failed, signed_out: falta_entrar, refused }, cx);
        }
        self.remide_las_tandas(cx);
        self.si_no_lo_ha_dicho(cx);
        self.prepara(cx);
        self.guarda(cx);
        self.busca_su_nombre(cx);
        if error.is_none() {
            self.pide_un_titulo(cx);
        }
        cx.emit(AvisoHilo::Cambia);
        if !self.de_camino.vacio() {
            // Sigue ella sola con lo que se le ha escrito mientras tanto.
            self.de_camino.entre_turnos = true;
            (self.desde, self.tardo) = (Some(Instant::now()), None);
            self.pasa_a(self.en_marcha(), cx);
        } else if self.limit.waits() {
            // There is nothing to put right: it carries on by itself.
            self.pasa_a(Estado::Quieta, cx);
        } else if self.away.goes_on() {
            // What went wrong is tried again by itself: nobody has to be called.
            if error.is_none() && !self.cola.is_empty() {
                self.sends_waiting(cx);
            } else if !self.permisos.is_empty() {
                self.pasa_a(Estado::Espera, cx);
            } else {
                self.pasa_a(Estado::Quieta, cx);
            }
        } else if error.is_some() {
            self.pasa_a(self.como_se_queda(), cx);
        } else if self.limit.takes_hold() {
            self.pasa_a(Estado::Lista, cx);
        } else if let Some(recado) = self.cola.pop_front_if(|_| !self.line_waits) {
            self.manda(recado, cx);
        } else if !self.permisos.is_empty() {
            self.pasa_a(Estado::Espera, cx);
        } else if self.agentes.en_corto().is_some() {
            // Aún no ha terminado: cuando acaben sus agentes sigue ella sola.
            self.pasa_a(Estado::Quieta, cx);
        } else if self.refresh.midway.stopped() {
            // Nor has it now: it is about to be told to carry on, and nobody has to be called.
            self.pasa_a(Estado::Quieta, cx);
        } else {
            self.pasa_a(Estado::Lista, cx);
        }
        if stopped_for_nothing && !self.trabaja() && !self.away.goes_on() {
            self.waits_to_be_told(t!("handoff.waits_for_you").into_owned(), cx);
        }
        self.maybe_refresh(cx);
        self.notes_the_turn_over(error.is_none() && !closed_halfway, closed_halfway, cx);
        self.crew_turn_ends(error.is_none() && !closed_halfway && !stopped, stopped, cx);
    }

    /// Lo que no guarda Claude lo guarda kiri. Si no puede, se dice aquí mismo una vez, no en cada turno.
    fn guarda(&mut self, cx: &mut Context<Self>) {
        if self.hilo.ia == Ia::Claude {
            return;
        }
        let (id, piezas) = (self.hilo.id, self.charla.piezas.clone());
        let guarda = cx.background_spawn(async move { guardado::guarda_charla(&guardado::sitio(), id, &piezas) });
        cx.spawn(async move |este, cx| {
            let fallo = guarda.await.err();
            este.update(cx, |este, cx| {
                let ya_dicho = std::mem::replace(&mut este.sin_guardar, fallo.is_some());
                if let (Some(fallo), false) = (fallo, ya_dicho) {
                    let aviso = t!("chat.not_saved", why = fallo).into_owned();
                    este.nueva_pieza(Pieza::Aviso(aviso), cx);
                }
            })
            .ok();
        })
        .detach();
    }

    /// A turn saves the chat when it ends. But an AI goes on without one when a helper or a command it left running ends,
    /// and says nothing when it is done: what it writes then is saved every few seconds. Without this, a chat opened again
    /// showed "not launched yet" of something that had been launched, and paid for, since (December 30, 2026).
    fn saves_what_it_says_alone(&mut self, cx: &mut Context<Self>) {
        const EVERY: Duration = Duration::from_secs(5);
        if self.trabaja() || self.cargando || self.hilo.ia == Ia::Claude || self.saves_alone.is_some() {
            return;
        }
        self.saves_alone = Some(cx.spawn(async move |this, cx| {
            cx.background_executor().timer(EVERY).await;
            this.update(cx, |this, cx| {
                this.saves_alone = None;
                this.guarda(cx);
            })
            .ok();
        }));
    }

    /// On closing kiri, what is not on the disk yet stays too: a turn halfway, what it has just said on its own, and what
    /// could not be saved before.
    pub fn guarda_a_medias(&self) {
        if (self.ocupada() || self.saves_alone.is_some() || self.sin_guardar) && self.hilo.ia != Ia::Claude {
            guardado::guarda_charla(&guardado::sitio(), self.hilo.id, &self.charla.piezas).ok();
        }
    }

    fn nueva_pieza(&mut self, pieza: Pieza, cx: &mut Context<Self>) {
        self.charla.piezas.push(pieza);
        self.repinta(Toque::Nueva(self.charla.piezas.len() - 1), cx);
    }

    fn repinta(&mut self, toque: Toque, cx: &mut Context<Self>) {
        match toque {
            Toque::Nada => {}
            Toque::Nueva(_) => {
                self.lista.update(cx, |lista, cx| {
                    lista.append(1, cx);
                });
                self.remide_las_tandas(cx);
            }
            Toque::Cambia(ix) => {
                if let (Some(texto), Some(Pieza::Respuesta { texto: dicho, .. })) =
                    (self.textos.get_mut(&ix), self.charla.piezas.get(ix))
                {
                    texto.cambia(dicho, cx);
                }
                self.lista.update(cx, |lista, cx| {
                    lista.remeasure_items(ix..ix + 1, cx);
                });
                self.measure_changed_turn(ix, cx);
            }
        }
        cx.notify();
    }

    // -----------------------------------------------------------------------------------------
    // Lo que pide la persona

    /// Manda algo desde fuera (el lanzador), sin pasar por el cuadro de escribir.
    pub fn encarga(&mut self, recado: Recado, cx: &mut Context<Self>) {
        // From the box that starts a chat: each one that opens does its own.
        let alone = |own: &Own| recado.adjuntos.is_empty() || matches!(own, Own::Away(_));
        if let Some(own) = Own::typed(&recado.texto).filter(alone) {
            // What came with it waits in the box, for what they write next.
            self.adjuntos.extend(recado.adjuntos);
            return self.run_own(own, cx);
        }
        if !recado.vacio() {
            let Some(recado) = self.hands_off(recado, cx) else { return };
            self.crew_person_writes();
            self.away_hears(&recado.texto, !recado.adjuntos.is_empty());
            self.manda(recado, cx);
        }
    }

    /// Lo que hay en el cuadro. Con `ya`, si está trabajando lo deja y contesta.
    fn envia(&mut self, ya: bool, window: &mut Window, cx: &mut Context<Self>) {
        let texto = self.entrada.read(cx).value().trim().to_string();
        // kiri's own are done whatever keeps a message from going.
        // `/away` is never a message, not even with images, which stay for what is written next.
        let alone = |own: &Own| self.adjuntos.is_empty() || matches!(own, Own::Away(_));
        if let Some(own) = Own::typed(&texto).filter(alone) {
            // With something else behind it, what was written stays in the box: nothing of it is lost.
            if !matches!(&own, Own::Away(rest) if !rest.is_empty() && rest != "off") {
                self.vacia_el_cuadro(window, cx);
            }
            return self.run_own(own, cx);
        }
        if self.de_mudanza || self.la_tiene_otro(cx) || self.says_files_are_going_back(cx) {
            return;
        }
        if self.takes_for_the_studio(&texto, window, cx) {
            return;
        }
        let recado = Recado { texto, adjuntos: std::mem::take(&mut self.adjuntos) };
        if recado.vacio() {
            if ya {
                self.hurry_by_key(cx);
            }
            return;
        }
        self.vacia_el_cuadro(window, cx);
        // Con algo ya mandado, lo que enseñaba kiri es de antes.
        self.preparador.update(cx, |preparador, cx| preparador.olvida(cx));
        self.olvida_lo_contado(cx);
        self.entrega(recado, ya, cx);
    }

    /// Venga de donde venga: del cuadro o del móvil.
    fn entrega(&mut self, recado: Recado, ya: bool, cx: &mut Context<Self>) {
        // First, so that one handed to a role is offered again too.
        self.remembers_sent(&recado.texto, cx);
        let Some(recado) = self.hands_off(recado, cx) else { return };
        self.crew_person_writes();
        self.crew_wait_over(cx);
        self.the_person_is_here(cx);
        self.refresh.midway.person_writes();
        self.limit.person_writes_chat(&mut self.hilo);
        self.away_hears(&recado.texto, !recado.adjuntos.is_empty());
        // What makes it drop what it is doing changes what is next.
        if ya {
            self.no_carrying_on();
        }
        self.stops_writing(cx);
        self.suggestion.forget();
        let Some(recado) = self.waits_for_the_copy(recado, ya, false, cx) else { return };
        self.delivers(recado, ya, cx);
    }

    /// A message of the person's goes: into the turn that is on, or as the next one.
    fn delivers(&mut self, recado: Recado, ya: bool, cx: &mut Context<Self>) {
        // Lo que se le escriba a mitad lo pagaría lo de antes: si se ha elegido otra cosa, espera a que acabe.
        let unheld = self.locked_otherwise() || self.lacks_away_limits();
        if self.trabaja() && !self.la_estan_cambiando(cx) && !self.paga_de_otra_manera(cx) && !unheld {
            self.nota.crew_goes = false;
            self.le_escribe(recado, ya, cx);
            return self.away_tells_folders(cx);
        }
        // Si algo ha fallado puede quedar cola: lo que se escribió antes sale antes.
        self.cola.push_back(recado);
        if self.trabaja() || self.la_estan_cambiando(cx) {
            cx.notify();
        } else if let Some(primero) = self.cola.pop_front() {
            self.manda(primero, cx);
        }
        self.away_tells_folders(cx);
    }

    /// What the person writes here is offered again the next time they begin the same way.
    fn remembers_sent(&self, text: &str, cx: &mut App) {
        let project = Copias::proyecto_de(&self.hilo.proyecto, cx).to_path_buf();
        Sent::add(&project, text, cx);
    }

    fn vacia_el_cuadro(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.entrada.update(cx, |entrada, cx| entrada.set_value("", window, cx));
    }

    fn manda(&mut self, recado: Recado, cx: &mut Context<Self>) {
        if self.waits_for_files(cx) {
            self.cola.push_front(recado);
            self.held = true;
            return self.pasa_a(self.como_se_queda(), cx);
        }
        // Also what kiri sends: with `/away` on, not before the files are kept.
        let Some(recado) = self.waits_for_the_copy(recado, false, true, cx) else { return };
        self.refresh.is_told();
        self.limit.no_longer();
        self.suelta_si_paga_de_otra_manera(cx);
        self.drop_if_locked_otherwise();
        self.suggestion.forget();
        self.empieza_su_turno(cx);
        // The project's memory says who did what and why: a blind review goes without it.
        if self.hilo.crew.as_ref().is_none_or(|hang| hang.role != crate::crew::Role::Review) {
            self.brings_what_is_known(&recado.texto);
        }
        self.cuenta_un_mensaje(&recado.texto);
        self.hilo.cuando = ahora();
        let toque = self.charla.persona(recado.texto.clone(), recado.adjuntos.len());
        self.keep_sent(toque, &recado.adjuntos);
        self.empieza_a_apuntar(cx);
        self.repinta(toque, cx);
        self.guarda(cx);
        self.lista.update(cx, |lista, cx| lista.scroll_to_end(cx));
        self.enviado = recado.clone();
        self.deja_de_mirar(cx);
        self.agentes.otra_cosa();
        self.en_marcha.otra_cosa();
        self.se_ha_enterado(cx);
        cx.emit(AvisoHilo::Cambia);
        let imagenes: Vec<Imagen> = recado.adjuntos.iter().map(Adjunto::para_mandar).collect();
        let texto = match self.hilo.ia {
            Ia::Claude => claude::con_sus_agentes(&recado.texto, &self.sabe(cx).agentes),
            _ => recado.texto,
        };
        let texto = self.nota.delante_de(&texto, &self.hilo);
        let texto = self.away_in_front(texto);
        if !self.le_manda(Orden::Mensaje { texto, imagenes }, cx) {
            self.away_could_not_send(cx);
        }
    }

    /// In front of the first message of a session, what the project's memory has about it, and that keeping it up is the
    /// AI's own work. Never later: that is where it would cost, and an AI that needs more can look for it.
    fn brings_what_is_known(&mut self, says: &str) {
        let new = Newness {
            resumes: self.hilo.retoma().is_some(),
            note_waits: self.hilo.note_unread(),
            // Claude gives its session with the first message, so one it has is one with something in it.
            opened_early: self.hilo.ia != Ia::Claude && self.hilo.mensajes == 0 && !self.cargando,
            cleared: cleared(&self.charla.piezas),
        };
        if !new.starts_from_nothing() {
            return;
        }
        // After a refresh the message may be just "go on": what was said before it tells what it is about.
        let since = self.charla.piezas.iter().rev().take_while(|piece| **piece != Pieza::DeNuevo);
        let before = since.filter_map(|piece| match piece {
            Pieza::Persona { texto, .. } => Some(texto.as_str()),
            _ => None,
        });
        let said = [says].into_iter().chain(before.take(2)).collect::<Vec<_>>().join("\n");
        let known = memory::in_front(&self.hilo.proyecto, &said, self.hilo.id, self.hilo.mudado.as_deref());
        self.hilo.mudado = juntas([self.hilo.mudado.take(), known]);
    }

    /// Vuelve a intentar lo último que no llegó a nada.
    fn repite(&mut self, cx: &mut Context<Self>) {
        self.the_person_is_here(cx);
        self.limit.person_writes();
        self.away_hears("", false);
        if self.de_mudanza || self.la_tiene_otro(cx) || self.says_files_are_going_back(cx) {
            return;
        }
        let recado = std::mem::take(&mut self.enviado);
        if !recado.vacio() && !self.trabaja() {
            self.manda(recado, cx);
        }
    }

    /// The person stops it: with Stop, with Esc or from the phone. `/away` goes off with that.
    pub fn para(&mut self, cx: &mut Context<Self>) {
        self.stopped_by_the_person = self.trabaja();
        self.away_stopped_by_person(cx);
        self.stops_turn(cx);
    }

    /// Stops the turn that is on. By itself it says nothing of what comes next: a message of theirs that goes now stops it
    /// too, and so does kiri when it spends credits.
    fn stops_turn(&mut self, cx: &mut Context<Self>) {
        if self.trabaja() && self.refuse_what_waits_on_the_lock() {
            self.siguiente_permiso(cx);
        }
        let Some(motor) = self.motor.as_ref().filter(|_| self.trabaja()) else { return };
        // Before stopping it: what it has not read would start another turn.
        if let Some(unread) = self.refresh.midway.cancel() {
            motor.dice(Orden::Retira(unread));
        }
        if self.de_camino.entre_turnos {
            // Aún no ha empezado con lo que se le escribió: no hay nada que parar, solo que no empiece.
            self.de_camino.los_que_van().for_each(|id| motor.dice(Orden::Retira(id)));
            self.cola.extend(self.de_camino.vuelven_todos());
            self.desde = None;
            return self.pasa_a(Estado::Quieta, cx);
        }
        let abierta = motor.abierta();
        motor.dice(Orden::Interrumpir);
        self.refresh.stopped_by_the_person();
        self.apunta_que_no_se_le_deja(cx);
        if !abierta {
            // Aún no atiende, y puede que no llegue a hacerlo nunca: se suelta y el turno se acaba aquí.
            self.suelta_el_motor();
            self.acaba(None, true, cx);
        }
        cx.notify();
    }

    /// A helper whose end is never said is not waited for without end: with nothing at all heard from its AI for long, it
    /// is no longer counted. It stays held, and closing the AI ends it.
    fn watches_the_helpers(&mut self, cx: &mut Context<Self>) {
        if self.helpers.is_empty() || self.helpers_watch.is_some() {
            return;
        }
        self.helpers_watch = Some(cx.spawn(async move |this, cx| {
            loop {
                cx.background_executor().timer(Duration::from_secs(5)).await;
                if !matches!(this.update(cx, |this, cx| this.still_has_helpers(cx)), Ok(true)) {
                    return;
                }
            }
        }));
    }

    /// Whether to go on looking.
    fn still_has_helpers(&mut self, cx: &mut Context<Self>) -> bool {
        if !self.helpers.is_empty() && !crate::handoff::away::helpers_are_lost(self.engine_heard.elapsed()) {
            return true;
        }
        if !self.helpers.is_empty() {
            self.helpers.clear();
            self.rest.gives_up_on_a_helper();
            let said = t!("chat.helper_lost", ai = self.hilo.ia.nombre()).into_owned();
            self.nueva_pieza(Pieza::Aviso(said), cx);
            cx.emit(AvisoHilo::Cambia);
        }
        self.helpers_watch = None;
        false
    }

    fn para_lo_de_fondo(&mut self, cx: &mut Context<Self>) {
        if let Some(motor) = &self.motor {
            motor.dice(Orden::PararFondo);
            cx.notify();
        }
    }

    pub fn pon_modo(&mut self, modo: &str, cx: &mut Context<Self>) {
        // A role that changes nothing never goes without asking: there would be nothing to guard.
        if self.crew_reads_only() && !matches!(modo, "default" | "plan") {
            return;
        }
        if self.hilo.modo == modo {
            return;
        }
        self.hilo.modo = modo.to_string();
        if let Some(motor) = self.motor.as_ref().filter(|_| redactar::se_le_dice_el_modo(self.hilo.ia)) {
            motor.dice(Orden::Modo(modo.to_string()));
        }
        if modo == SIN_PREGUNTAR && !self.permisos.is_empty() {
            self.contesta_lo_pendiente(cx);
        }
        self.away_checks_folder(cx);
        self.away_says_no_limits(cx);
        // Codex lleva el modo en cada mensaje: el que está contestando sigue con el que tenía.
        let despues = t!("chat.mode_next");
        let ya_dicho = matches!(self.charla.piezas.last(), Some(Pieza::Aviso(aviso)) if *aviso == despues);
        if self.hilo.ia == Ia::Codex && self.trabaja() && !ya_dicho {
            self.nueva_pieza(Pieza::Aviso(despues.into_owned()), cx);
        }
        cx.emit(AvisoHilo::Cambia);
        cx.notify();
    }

    pub fn titulo(&self) -> String {
        if self.hilo.titulo.is_empty() {
            t!("chat.new_thread", ai = self.hilo.ia.nombre()).into_owned()
        } else {
            self.hilo.titulo.clone()
        }
    }
}

/// What tells whether the next message is the first its AI reads. In doubt it is not: a note in the middle of a session
/// would be out of place, and an AI can always look things up.
struct Newness {
    resumes: bool,
    /// The one a refresh leaves for the session it opened.
    note_waits: bool,
    /// Its session was opened, but nothing has been said to it.
    opened_early: bool,
    cleared: bool,
}

impl Newness {
    fn starts_from_nothing(&self) -> bool {
        !self.resumes || self.note_waits || self.opened_early || self.cleared
    }
}

/// Whether the last thing was starting again from nothing, as "/clear" does. Of an old chat only its end is there, and
/// it may have no message of the person's: that says nothing.
fn cleared(pieces: &[Pieza]) -> bool {
    let last = pieces.iter().rev().find(|piece| matches!(piece, Pieza::Persona { .. } | Pieza::DeNuevo));
    last == Some(&Pieza::DeNuevo)
}

// ---------------------------------------------------------------------------------------------
// Cambiar de carpeta

impl Conversacion {
    /// Suelta el programa de la IA, que tiene abierta su carpeta, y deja de mandar hasta que se diga dónde sigue.
    /// Solo si no está en nada.
    pub fn empieza_la_mudanza(&mut self, cx: &mut Context<Self>) -> bool {
        // Nor while its files are being kept: the folder is being read.
        if self.ocupada() || self.away.is_taking() || self.waits_for_files(cx) {
            return false;
        }
        // What writes a note has the folder open too.
        self.stops_writing(cx);
        self.suelta_el_motor();
        self.de_mudanza = true;
        cx.notify();
        true
    }

    /// Al final se queda donde estaba.
    pub fn no_se_muda(&mut self, cx: &mut Context<Self>) {
        self.de_mudanza = false;
        cx.notify();
    }

    /// Sigue en otra carpeta con todo lo hablado. `dice` es para la persona, y `nota` para la IA.
    pub fn se_muda(&mut self, carpeta: PathBuf, dice: String, nota: String, cx: &mut Context<Self>) {
        self.de_mudanza = false;
        // Lo contaba de la otra carpeta.
        self.ha_cambiado = ha_cambiado::HaCambiado::default();
        self.away_stopped_by_person(cx);
        self.hilo.proyecto = carpeta;
        self.olvida_lo_apuntado(cx);
        self.hilo.moved(nota);
        self.hilo.remind_of_lock();
        self.nueva_pieza(Pieza::Aviso(dice), cx);
        self.guarda(cx);
        // Quien lo sigue en el móvil no está aquí para volver a abrirlo.
        if self.sigue_en_el_movil() {
            self.arranca(cx);
        }
        cx.emit(AvisoHilo::Cambia);
    }

    /// No se acuerda de nada de antes. Si trabaja en una copia del proyecto, hay que decírselo.
    fn empieza_sin_saber_nada(&mut self, cx: &App) {
        self.hilo.mudado = Copias::de(&self.hilo.proyecto, cx).map(nota::al_empezar_en);
        self.hilo.remind_of_lock();
    }
}


impl Render for Conversacion {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        capas::made(cx.entity_id(), cx);
        self.marcado.empieza();
        let este = cx.entity().downgrade();
        let mide = move |hueco: Bounds<Pixels>, window: &mut Window, cx: &mut App| {
            este.update(cx, |este, cx| este.mide(hueco, window, cx)).ok();
        };
        let hoja = self.la_hoja(cx);
        div()
            .relative()
            .v_flex()
            .size_full()
            .key_context("Conversacion")
            .on_key_down(cx.listener(Self::escribe_desde_fuera))
            .capture_action(cx.listener(|este, key: &MoveUp, window, cx| if !este.is_in_card(window, cx) { este.sube(key, window, cx) }))
            .capture_action(cx.listener(|este, key: &MoveDown, window, cx| if !este.is_in_card(window, cx) { este.baja(key, window, cx) }))
            .capture_action(cx.listener(|este, key: &Enter, window, cx| if !este.is_in_card(window, cx) { este.acepta(key, window, cx) }))
            .capture_action(cx.listener(|este, key: &IndentInline, window, cx| {
                if !este.is_in_card(window, cx) {
                    este.acepta_con_tabulador(key, window, cx);
                }
            }))
            .capture_action(cx.listener(|este, key: &MoveToNextWord, window, cx| {
                if !este.is_in_card(window, cx) {
                    este.takes_a_word(key, window, cx);
                }
            }))
            .capture_action(cx.listener(|este, key: &Escape, window, cx| match este.is_in_card(window, cx) {
                true => este.leaves_card(window, cx),
                false => este.escapa(key, window, cx),
            }))
            .on_action(cx.listener(Self::new_shot))
            .on_action(cx.listener(|este, _: &Tidy, window, cx| if !este.is_in_card(window, cx) { este.que_lo_ordene(cx) }))
            .capture_key_up(cx.listener(|este, _, _, _| este.tecla.suelta()))
            .on_action(cx.listener(|este, key: &Permitir, window, cx| if !este.is_in_card(window, cx) { este.permitir(key, window, cx) }))
            .on_action(cx.listener(|este, _: &Dejar, window, cx| match este.is_in_card(window, cx) {
                true => este.leaves_card(window, cx),
                false => este.deja(window, cx),
            }))
            .on_action(cx.listener(|este, _: &AgenteAnterior, _, cx| este.mira_al_otro(false, cx)))
            .on_action(cx.listener(|este, _: &AgenteSiguiente, _, cx| este.mira_al_otro(true, cx)))
            .child(canvas(mide, |_, _, _, _| {}).absolute().size_full())
            .children(self.cabecera_del_que_se_mira(cx))
            .child(hoja)
            .child(self.pie(window, cx))
            .child(self.sugerencias.clone())
            .children(self.selector_abierto(cx))
            .children(self.globo_abierto(cx))
            .children(self.movil_abierto(cx))
            .children(self.marcado.aviso(cx))
            .children(self.viewer.as_ref().map(|(viewer, _)| deferred(viewer.clone()).with_priority(2)))
    }
}

impl Conversacion {
    /// Lo que mide el hueco se sabe al colocarlo: si pasa a ser bajo o estrecho, se nota en la pasada siguiente.
    fn mide(&mut self, hueco: Bounds<Pixels>, window: &mut Window, cx: &mut Context<Self>) {
        let antes = self.es_bajo();
        self.hueco = Some(hueco);
        if self.es_bajo() != antes || self.invitacion(window, cx) != self.dice {
            cx.on_next_frame(window, |_, _, cx| cx.notify());
        }
    }

    fn es_bajo(&self) -> bool {
        self.hueco.is_some_and(|hueco| hueco.size.height < HUECO_BAJO)
    }

    /// Lo hablado, o lo de un agente, que se puede marcar y copiar.
    fn lo_hablado(&mut self, cx: &mut Context<Self>) -> AnyElement {
        let hablado = self.marcado.zona(Zona::Lista).size_full().child(self.hablado(cx));
        self.se_copia(hablado, cx).into_any_element()
    }

    fn hablado(&mut self, cx: &mut Context<Self>) -> AnyElement {
        if self.la_charla().piezas.is_empty() && !self.cargando && self.se_ve_lo_hablado() {
            return self.sin_empezar(cx).into_any_element();
        }
        let este = cx.entity().downgrade();
        MessageScroller::new(("charla", self.la_lista().entity_id()), self.la_lista().clone(), move |ix, window, cx| {
            este.update(cx, |este, cx| este.fila(ix, window, cx)).unwrap_or_else(|_| Empty.into_any_element())
        })
        .with_row_style(StyleRefinement::default().px_4().pb_0())
        .with_jump_button_label(t!("chat.to_the_end"))
        .with_bottom_fade(cx.t().base())
        .into_any_element()
    }

    fn sin_empezar(&self, cx: &App) -> impl IntoElement {
        let t = cx.t();
        let ia = self.hilo.ia.nombre();
        let (donde, puede) = match Copias::de(&self.hilo.proyecto, cx) {
            Some(copia) => (t!("chat.in_copy", ai = ia, folder = nombre_de(&copia.proyecto)), t!("copies.one_apart")),
            None => (t!("chat.in_folder", ai = ia, folder = nombre_de(&self.hilo.proyecto)), t!("chat.can_change")),
        };
        let puede = self.only_changes().unwrap_or(puede);
        div()
            .v_flex()
            .size_full()
            .items_center()
            .justify_center()
            .gap_2()
            .child(
                div()
                    .font_weight(FontWeight::SEMIBOLD)
                    .child(donde),
            )
            .child(
                div()
                    .text_sm()
                    .text_color(t.ink_muted())
                    .child(puede),
            )
    }

    fn icono_de_adjunto() -> IconName {
        IconName::Image
    }
}

#[cfg(test)]
mod tests {
    use super::{Newness, cleared};
    use crate::charla::Pieza;

    #[test]
    fn what_is_known_goes_only_where_a_session_starts() {
        let going = || Newness { resumes: true, note_waits: false, opened_early: false, cleared: false };
        assert!(!going().starts_from_nothing());
        assert!(Newness { resumes: false, ..going() }.starts_from_nothing());
        assert!(Newness { note_waits: true, ..going() }.starts_from_nothing());
        assert!(Newness { opened_early: true, ..going() }.starts_from_nothing());
        assert!(Newness { cleared: true, ..going() }.starts_from_nothing());
    }

    #[test]
    fn an_old_chat_with_no_message_of_the_persons_in_sight_has_not_been_cleared() {
        let said = |text: &str| Pieza::Persona { texto: text.into(), imagenes: 0, cuando: None, numero: None, kept: vec![] };
        let answer = || Pieza::Respuesta { texto: "Done.".into(), acabada: true };
        assert!(!cleared(&[]) && !cleared(&[answer(), Pieza::Aviso("broken".into())]));
        assert!(cleared(&[said("a"), answer(), said("/clear"), Pieza::DeNuevo]));
        assert!(!cleared(&[said("/clear"), Pieza::DeNuevo, said("b"), answer()]));
    }
}
