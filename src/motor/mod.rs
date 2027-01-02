//! Los motores: cómo se habla con una IA que deja llevar la conversación desde fuera.
//!
//! Un motor es un programa aparte (el de cada marca, con la cuenta de cada persona) que lee y
//! escribe una línea de JSON por mensaje. Aquí se traduce lo de cada uno a los mismos `Suceso`,
//! para que la pantalla de la conversación no sepa con cuál está hablando.

pub mod acp;
pub(crate) mod asks_first;
pub mod cache;
pub mod claude;
pub mod codex;
pub mod conexiones;
pub mod en_llano;
pub mod harness;
pub mod herramienta;
pub mod permisos_claude;
pub mod shared;
pub use shared::Program;
pub mod told;
#[allow(dead_code)]
pub mod trim;

/// The pure-Rust direct HTTP/SSE engine, with no external CLI process or Node.js.
#[allow(dead_code)]
pub mod native;

use crate::kept::Picture;
use std::collections::VecDeque;
use std::io::{BufRead, BufReader, Read, Write};
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex, mpsc};
use std::time::Duration;

use rust_i18n::t;
use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::claves::Entorno;
use crate::handoff::Line;
use crate::ias::Ia;
use crate::lleno::Lleno;
use crate::sistema::{self, Atadura};

/// Lo que dice un motor cuando no se ha entrado con la cuenta. La pantalla le pone un botón.
pub const FALTA_ENTRAR: &str = "Falta entrar con tu cuenta.";

/// Lo que dice un motor cuando la conversación que tenía que retomar ya no está. Se sigue empezando otra.
pub const YA_NO_ESTA: &str = "Esta conversación ya no está en el ordenador. Lo que mandes ahora empieza otra, sin lo de antes.";

/// What an AI gets back when it asked for permission and didn't get it. The reason may follow.
pub const DICHO_QUE_NO: &str = "The person said no.";
/// What older Kiris sent: saved chats still carry it.
pub const DICHO_QUE_NO_BEFORE: &str = "La persona ha dicho que no.";

/// El modo en el que a los permisos que pida la IA contesta kiri. La palabra es la de Claude Code.
pub const SIN_PREGUNTAR: &str = "bypassPermissions";

/// Claude's mode that works without stopping but asks before deleting or pushing. The word is Claude Code's, and only
/// Claude has it: see `claude.rs`.
pub const ONLY_IF_RISKY: &str = "auto";

/// Lo que se le escribe a Claude para que se olvide de lo hablado.
pub const VACIA: &str = "/clear";

/// Así se le pide a Claude, y a las que hablan la lengua común, que resuma lo anterior.
const RESUME: &str = "/compact";

/// Lo que se espera a que una IA conteste a un cambio de modelo. Después, el mensaje que iba detrás sale igual: mejor
/// que conteste otro que quedarse sin respuesta.
const PACIENCIA: Duration = Duration::from_secs(10);

/// Lo que llega de una IA, ya en común para todas.
#[derive(Debug, Clone, PartialEq)]
pub enum Suceso {
    /// Está lista y dice qué sabe hacer.
    Lista(Capacidades),
    /// El identificador con el que se puede retomar la conversación.
    Sesion(String),
    /// Un trozo de texto de la respuesta.
    Texto(String),
    /// Se ha acabado el bloque de texto: lo siguiente va aparte.
    FinTexto,
    /// Un trozo de lo que va pensando. Puede llegar vacío: solo dice que piensa.
    Pensando(String),
    Herramienta {
        id: String,
        nombre: String,
        entrada: Value,
    },
    Resultado {
        id: String,
        texto: String,
        error: bool,
    },
    /// The images the tool of that step answered with.
    Pictures {
        id: String,
        pictures: Vec<Picture>,
    },
    /// Le pasa algo a lo que ha puesto en marcha aparte: un agente, o una orden que deja de fondo. `id` es el del paso
    /// con el que lo encargó.
    Aparte {
        id: String,
        que: Aparte,
    },
    Permiso(Permiso),
    /// La pregunta ya no hace falta (se ha cancelado).
    PermisoRetirado(String),
    /// Se pone a trabajar, aunque nadie le haya escrito: al acabar algo de fondo, sigue ella sola.
    Empieza,
    /// It is doing something without having been written to, and will not say when it finishes. Whether a tool is open.
    ByItself(bool),
    /// Lo que tiene en marcha por detrás, cada cosa con su frase. Vacío cuando ya no queda nada.
    DeFondo(Vec<String>),
    /// The helpers it has at work, each by what it does. They go on when the turn ends. Empty when there are none left.
    Helpers(Vec<String>),
    /// Ha leído lo que se le escribió mientras trabajaba.
    Leido(String),
    /// Eso no lo ha leído, ni lo va a leer.
    Devuelto(String),
    FinTurno {
        error: Option<String>,
    },
    Limites(Vec<Limite>),
    /// The plan's limit has refused what it was doing, and when it resets, if it is said. The turn ends right after.
    Refused(Option<i64>),
    /// What it does now is no longer paid by the plan, but with usage credits.
    Credits,
    /// Cuánto lleva lleno el chat.
    Lleno(Lleno),
    /// What one request read, and how much of it from the cache.
    Cache(cache::Read),
    /// How many tokens one request wrote out, when the AI reports it.
    Output(u64),
    /// The names of the tools and connections it has this turn, in its order.
    Tools(Vec<String>),
    /// Ha empezado de nuevo: de lo anterior ya no se acuerda.
    DeNuevo,
    /// kiri changed the session behind the chat here. No engine says it: it is read back with what was said.
    Refreshed(Line),
    Modelo(String),
    /// Cuánto piensa antes de contestar. `None` es que con ese modelo no se elige.
    Esfuerzo(Option<String>),
    Modo(String),
    /// Dice que no a ponerse así: sigue con lo que llevaba.
    Rechaza(Box<Suceso>),
    Aviso(String),
    /// It was opened to ask kiri about everything and ran that without asking: it cannot be held.
    RanUnasked(String),
    /// Algo que la persona ha escrito en este chat desde otro sitio.
    Persona {
        texto: String,
        imagenes: usize,
    },
    /// El número con el que la IA reconoce lo último que ha dicho la persona.
    Numero(String),
    /// What the person might say next. It comes once the turn is over, and only the box shows it.
    Suggestion(String),
    /// Ha resumido lo anterior para hacer sitio. Si se sabe, en qué se ha quedado.
    Resumido(String),
    /// Cómo va lo de seguir el chat en el móvil.
    Movil(Movil),
    /// Cómo van sus conexiones, o por qué no ha podido con una.
    Conexiones(Result<Vec<conexiones::EnVivo>, String>),
    /// El programa se ha cerrado. Si ha sido con error, qué ha dicho.
    Cerrado(Option<String>),
}

/// Lo que le pasa a algo que una IA ha puesto en marcha aparte.
#[derive(Debug, Clone, PartialEq)]
pub enum Aparte {
    Empieza(Encargo),
    /// Hace algo, contado igual que lo que hace ella.
    Hace(Box<Suceso>),
    Modelo(String),
    /// Las fichas que lleva gastadas.
    Gasta(u64),
    /// Dónde se va escribiendo lo que dice una orden.
    Escribe(PathBuf),
    Acaba {
        como: Final,
        dice: String,
    },
}

#[derive(Debug, Clone, PartialEq)]
pub struct Encargo {
    /// Qué hace, en una frase corta.
    pub tarea: String,
    /// De qué clase es el agente. `None` es una orden.
    pub tipo: Option<String>,
    /// Todo lo que se le ha pedido.
    pub encargo: String,
    /// Con qué se le nombra para pararlo.
    pub para: Option<String>,
    /// Sigue aunque ella acabe.
    pub de_fondo: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Final {
    Bien,
    Mal,
    Parado,
}

/// Seguir un chat en el móvil, con la app de su IA.
#[derive(Debug, Clone, Default, PartialEq)]
pub enum Movil {
    #[default]
    Apagado,
    Conecta,
    /// Se sigue en esta dirección.
    Puesto(String),
    /// Se ha ido la conexión. Vuelve ella sola en cuanto puede.
    Cortado,
    Falla(String),
}

/// La conversación con la que sigue una IA. Con «hasta», en otra nueva que solo recuerda hasta ahí, sin tocar esa.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Retoma<'a> {
    pub sesion: &'a str,
    pub hasta: Option<&'a str>,
}

/// Lo que una IA sabe hacer en una carpeta. Se guarda, para tenerlo antes de empezar (`listas.rs`).
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Capacidades {
    pub modelos: Vec<Modelo>,
    pub ordenes: Vec<OrdenDeIa>,
    pub agentes: Vec<Agente>,
    pub de_siempre: Option<DeSiempre>,
    /// Si, tal como está puesta, se paga por uso con una clave y no con la cuenta de la persona. `None` si no lo ha dicho.
    pub cobra: Option<bool>,
}

/// Con qué modelo va y cuánto piensa cuando no se le elige nada.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct DeSiempre {
    pub modelo: String,
    pub esfuerzo: Option<String>,
}

impl Capacidades {
    /// Unas IA dicen primero los modelos y después las órdenes: lo vacío no borra lo que ya se sabía.
    pub fn junta(&mut self, nuevas: Self) {
        fn pon<T>(sabe: &mut Vec<T>, dice: Vec<T>) {
            if !dice.is_empty() {
                *sabe = dice;
            }
        }
        let mut modelos = nuevas.modelos;
        for sin_abrir in modelos.iter_mut().filter(|modelo| modelo.sin_abrir) {
            // Lo que dijo cuando estuvo puesto sigue siendo verdad.
            if let Some(ya) = self.modelos.iter().find(|ya| ya.valor == sin_abrir.valor && !ya.sin_abrir) {
                (sin_abrir.esfuerzos, sin_abrir.sin_abrir) = (ya.esfuerzos.clone(), false);
            }
        }
        pon(&mut self.modelos, modelos);
        pon(&mut self.ordenes, nuevas.ordenes);
        pon(&mut self.agentes, nuevas.agentes);
        self.de_siempre = nuevas.de_siempre.or(self.de_siempre.take());
        self.cobra = nuevas.cobra.or(self.cobra);
    }
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct Modelo {
    pub valor: String,
    pub nombre: String,
    pub detalle: String,
    /// Cuánto puede pensar, con sus palabras y de menos a más. Vacío si no se le puede decir.
    pub esfuerzos: Vec<String>,
    /// De los de antes, que ella misma aparta de su lista corta.
    pub antiguo: bool,
    /// No se sabe cuánto puede pensar: su IA solo lo dice del que está puesto.
    #[serde(default)]
    pub sin_abrir: bool,
}

/// Una de las que se escriben con «/».
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct OrdenDeIa {
    /// Sin la barra.
    pub nombre: String,
    pub detalle: String,
    /// Lo que se le escribe detrás, si pide algo.
    pub pide: String,
    /// Otros nombres con los que también se la llama.
    pub otros: Vec<String>,
    pub de: DeQuien,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum DeQuien {
    /// Está en la carpeta del proyecto.
    Proyecto,
    /// La ha puesto la persona, y vale para todos sus proyectos.
    Tuya,
    /// La trae la IA.
    #[default]
    Ia,
}

/// Un ayudante con nombre, al que se le puede encargar algo.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct Agente {
    pub nombre: String,
    pub detalle: String,
}

/// Una respuesta de las que da a elegir una IA que pregunta.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Opcion {
    pub valor: String,
    pub nombre: String,
    pub detalle: String,
}

/// Cuánto se ha gastado de una de las ventanas del plan.
#[derive(Debug, Clone, PartialEq)]
pub struct Limite {
    pub nombre: &'static str,
    /// De 0 a 1.
    pub usado: f32,
    /// Segundos desde 1970 en que se renueva.
    pub renueva: i64,
    /// Cuántos segundos dura entera.
    pub dura: u64,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Permiso {
    pub id: String,
    /// El paso para el que lo pide, con el nombre con el que lo ha anunciado.
    pub paso: Option<String>,
    pub herramienta: String,
    /// Lo que quiere hacer, tal cual: es lo que se enseña.
    pub entrada: Value,
    pub opciones: Vec<OpcionPermiso>,
    pub clase: ClasePermiso,
    /// El agente que lo pide, con el nombre que le da el motor. Si es la propia IA, no va.
    pub de: Option<String>,
    /// Lo que hay que saber antes de decir que sí, en frases.
    pub avisos: Vec<String>,
    /// De las que conviene pensarse: no se dice que sí con un toque cualquiera.
    pub delicado: bool,
    /// The person has to answer this one, also in "Never ask": a folder lock is asking.
    pub held: bool,
    /// Lo que el motor necesita para contestar. No es cosa de la pantalla.
    pub para_contestar: Value,
}

#[derive(Debug, Clone, PartialEq)]
pub enum ClasePermiso {
    /// ¿Le dejo hacer esto?
    Accion,
    /// La IA pregunta algo con respuestas para elegir.
    Preguntas(Vec<Pregunta>),
    /// Enseña su plan antes de empezar.
    Plan(String),
}

#[derive(Debug, Clone, PartialEq)]
pub struct Pregunta {
    pub texto: String,
    pub opciones: Vec<Opcion>,
    pub varias: bool,
}

#[derive(Debug, Clone, PartialEq)]
pub struct OpcionPermiso {
    pub id: String,
    pub nombre: String,
    /// Todo lo que concede, si en el botón no cabe.
    pub detalle: String,
    pub clase: ClaseOpcion,
}

impl OpcionPermiso {
    pub fn nueva(id: &str, nombre: &str, clase: ClaseOpcion) -> Self {
        Self { id: id.into(), nombre: nombre.into(), detalle: String::new(), clase }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ClaseOpcion {
    Permitir,
    PermitirSiempre,
    Negar,
    NegarSiempre,
}

/// Lo que se le pide a una IA desde la pantalla.
#[derive(Debug, Clone)]
pub enum Orden {
    Mensaje {
        texto: String,
        imagenes: Vec<Imagen>,
    },
    /// Algo que se le escribe mientras trabaja, con el número que le pone kiri. Lo lee sin parar, en cuanto acaba el
    /// paso en el que está. Con `ya`, deja lo que hace.
    AMitad {
        id: String,
        texto: String,
        imagenes: Vec<Imagen>,
        ya: bool,
    },
    /// Que no lea uno de esos, si aún está a tiempo.
    Retira(String),
    Responder {
        permiso: Permiso,
        respuesta: Respuesta,
    },
    Interrumpir,
    /// Parar lo que tiene de fondo.
    PararFondo,
    /// Parar solo eso de lo que tiene en marcha aparte.
    ParaUno(String),
    /// Que resuma lo anterior y siga: así hace sitio.
    Resume,
    Modelo(String),
    Esfuerzo(String),
    Modo(String),
    /// Que se pueda seguir en el móvil, con ese nombre en su lista, o que deje de poderse.
    Movil(Option<String>),
    /// Cómo van sus conexiones, o algo con una de ellas.
    Conexiones(conexiones::Pide),
}

#[derive(Debug, Clone)]
pub enum Respuesta {
    /// Una de las opciones que daba.
    Opcion(String),
    /// Las respuestas a sus preguntas, en el mismo orden.
    Respuestas(Vec<String>),
    /// Que no, y por qué.
    No(String),
    /// kiri's own no, for a role of the crew: the sentence is the whole of it, and not something the person said.
    Refused(String),
}

#[derive(Debug, Clone, PartialEq)]
pub struct Imagen {
    pub tipo: String,
    pub base64: String,
}

/// Si lee lo que se le escribe mientras trabaja. En el protocolo común, hasta que no acaba un mensaje no hay otro.
pub fn lee_a_mitad(ia: Ia) -> bool {
    matches!(ia, Ia::Claude | Ia::Codex)
}

/// Si, además, se le puede retirar o decir que lo lea ya.
pub fn suelta_lo_escrito(ia: Ia) -> bool {
    ia == Ia::Claude
}

/// La lengua de un motor: traduce en las dos direcciones. No toca procesos ni pantalla, así que se
/// prueba con líneas guardadas.
pub trait Lengua: Send {
    /// Lo primero que hay que decirle al arrancar.
    fn saludo(&mut self) -> Vec<Value>;
    /// Una línea suya: qué ha pasado y qué hay que contestarle ya.
    fn oye(&mut self, linea: &Value) -> (Vec<Suceso>, Vec<Value>);
    /// Algo que pide la persona.
    fn dice(&mut self, orden: Orden) -> Vec<Value>;
    /// Si ya atiende a lo que se le pide. Mientras se abre no puede parar nada.
    fn abierta(&self) -> bool;
    /// Whether another one opened later takes this conversation up where it is left.
    fn resumes(&self) -> bool {
        true
    }
    /// What it says of itself if the program it talks to may serve other chats too.
    fn shares(&self) -> Option<shared::Wants> {
        None
    }
    /// Lo que se le deja para contestar, si lo que se le pida ahora va a esperar a que lo haga.
    fn paciencia(&self) -> Option<Duration> {
        None
    }
    /// No ha contestado a tiempo: lo que esperaba sale igual.
    fn se_cansa(&mut self) -> (Vec<Suceso>, Vec<Value>) {
        (vec![], vec![])
    }
}

/// What closing an engine gave back.
#[derive(Clone, Debug, PartialEq)]
pub struct Held {
    pub bytes: u64,
    /// It is the whole of a shared program, and this one: not to be counted while another like it runs.
    pub program: Option<Program>,
}

/// Cómo se arranca un motor.
#[derive(Debug, Clone)]
pub struct Arranque {
    pub programa: PathBuf,
    pub argumentos: Vec<String>,
    /// Lo que se le pone en su entorno.
    pub entorno: Vec<(&'static str, &'static str)>,
    /// Lo que cambia según con qué se paga. Las claves van aquí, que no se dejan imprimir.
    pub paga: Entorno,
    pub carpeta: PathBuf,
    /// Named Claude account folder (`CLAUDE_CONFIG_DIR`), when the thread uses one instead of `~/.claude`.
    pub account_dir: Option<PathBuf>,
}

/// Un motor en marcha. Al soltarlo se le cierra la entrada y acaba él solo.
pub struct Motor {
    lengua: Arc<Mutex<Box<dyn Lengua>>>,
    /// `None` es «ya está»: el hilo que oye también guarda una punta de este canal, así que soltar
    /// esta no basta para que se cierre.
    salida: mpsc::Sender<Option<Value>>,
    runs: Runs,
    /// Present for the in-process Kiri Agent engine, which has no external program.
    native: Option<Arc<Mutex<native::KiriAgent>>>,
    /// When the first thing its AI ran was heard of, as `sistema::now_as_windows` counts. Zero until then.
    first_tool: Arc<AtomicU64>,
    /// It was opened with the hook that refuses things for `/away`. A hook can only be put on opening.
    pub away_held: bool,
}

/// Where the program of an engine is.
enum Runs {
    /// A process of its own.
    Own {
        hijo: Arc<Mutex<Child>>,
        /// Él y todo lo que haya abierto.
        atadura: Arc<Atadura>,
        /// The number of the program that was opened.
        pid: u32,
    },
    /// One it may share with other chats (`shared.rs`).
    Shared(shared::Seat),
    /// The pure-Rust engine runs inside this process.
    Native,
}

impl Motor {
    pub fn arranca(
        arranque: &Arranque,
        lengua: Box<dyn Lengua>,
    ) -> anyhow::Result<(Self, smol::channel::Receiver<Suceso>)> {
        // Any AI runs git, and what the project brings with it, on opening.
        anyhow::ensure!(crate::trust::asks(&arranque.carpeta).is_empty(), "{}", rust_i18n::t!("trust.blocked"));
        if let Some((seat, hears)) = lengua.shares().and_then(|wants| shared::sit(arranque, wants)) {
            return Self::sits(seat, hears, lengua);
        }
        let (mut hijo, atadura) = sistema::abre_atado(&mut order(arranque))?;
        let entrada = hijo.stdin.take().expect("entrada pedida");
        let salida_hijo = hijo.stdout.take().expect("salida pedida");
        let last_words = last_words(hijo.stderr.take().expect("errores pedidos"))?;

        let pid = hijo.id();
        let hijo = Arc::new(Mutex::new(hijo));
        // Débil: si se suelta el motor, el hilo de escribir tiene que acabar aunque este siga oyendo.
        let ends = Arc::downgrade(&hijo);
        let lines = lineas(salida_hijo).filter_map(|linea| serde_json::from_str::<Value>(&linea).ok());
        let ended = move || {
            let words = last_words();
            Some(why_closed(ends.upgrade().as_deref(), words))
        };
        Self::listens(lengua, entrada, lines, ended, Runs::Own { hijo, atadura: Arc::new(atadura), pid })
    }

    /// Starts the pure-Rust Kiri Agent engine in this process, with no external CLI.
    pub fn arranca_native(arranque: &Arranque, model: &str) -> anyhow::Result<(Self, smol::channel::Receiver<Suceso>)> {
        anyhow::ensure!(crate::trust::asks(&arranque.carpeta).is_empty(), "{}", rust_i18n::t!("trust.blocked"));
        let config = native::AgentConfig::for_model(&arranque.carpeta, model);
        let (agent, sucesos) = native::KiriAgent::start(config);
        let (salida, _unused) = mpsc::channel();
        Ok((
            Self {
                lengua: Arc::new(Mutex::new(Box::new(NativeIdle))),
                salida,
                runs: Runs::Native,
                native: Some(Arc::new(Mutex::new(agent))),
                first_tool: Arc::new(AtomicU64::new(0)),
                away_held: false,
            },
            sucesos,
        ))
    }

    /// The same, for one that has its place in a program others may be in.
    fn sits(
        seat: shared::Seat,
        hears: mpsc::Receiver<shared::Heard>,
        lengua: Box<dyn Lengua>,
    ) -> anyhow::Result<(Self, smol::channel::Receiver<Suceso>)> {
        let ended = Arc::new(Mutex::new(None));
        let lines = std::iter::from_fn({
            let ended = ended.clone();
            move || match hears.recv() {
                Ok(shared::Heard::Line(line)) => Some(line),
                Ok(shared::Heard::Ended(why)) => {
                    *ended.lock().unwrap() = Some(why);
                    None
                }
                // The chat has left: there is nothing to tell it.
                Err(_) => None,
            }
        });
        let says = seat.says();
        Self::listens(lengua, says, lines, move || ended.lock().unwrap().take(), Runs::Shared(seat))
    }

    /// Carries lines both ways. `ended` says, once there are no more, whether to tell that the program has closed, and
    /// with what error.
    fn listens(
        lengua: Box<dyn Lengua>,
        entrada: impl Write + Send + 'static,
        lines: impl Iterator<Item = Value> + Send + 'static,
        ended: impl FnOnce() -> Option<Option<String>> + Send + 'static,
        runs: Runs,
    ) -> anyhow::Result<(Self, smol::channel::Receiver<Suceso>)> {
        let first_tool = Arc::new(AtomicU64::new(0));
        let lengua = Arc::new(Mutex::new(lengua));
        let (a_escribir, por_escribir) = mpsc::channel::<Option<Value>>();
        let (avisa, sucesos) = smol::channel::unbounded();

        std::thread::Builder::new().name("motor-escribe".into()).spawn({
            // Débil: el canal tiene que acabarse cuando acabe quien oye.
            let (lengua, avisa) = (lengua.clone(), avisa.downgrade());
            let avisa = move |suceso| {
                if let Some(avisa) = avisa.upgrade() {
                    avisa.send_blocking(suceso).ok();
                }
            };
            move || escribe(entrada, por_escribir, &lengua, avisa)
        })?;

        for valor in lengua.lock().unwrap().saludo() {
            a_escribir.send(Some(valor)).ok();
        }

        std::thread::Builder::new().name("motor-oye".into()).spawn({
            let (lengua, first_tool) = (lengua.clone(), first_tool.clone());
            let a_escribir = a_escribir.clone();
            move || {
                let mut contesta = Some(a_escribir);
                let mut breaker = trim::LoopBreaker::default();
                let mut pending: std::collections::HashMap<String, (String, String)> = std::collections::HashMap::new();
                for valor in lines {
                    // Sin soltarla: lo que pida la persona a la vez tiene que salir detrás.
                    let mut lengua = lengua.lock().unwrap();
                    let (mut nuevos, mut respuestas) = lengua.oye(&valor);
                    let mut hints = Vec::new();
                    for suceso in &nuevos {
                        match suceso {
                            Suceso::Herramienta { id, nombre, entrada } => {
                                pending.insert(id.clone(), (nombre.clone(), entrada.to_string()));
                            }
                            Suceso::Resultado { id, error, .. } => {
                                if let Some((nombre, entrada)) = pending.remove(id)
                                    && let Some(hint) = breaker.observe(&nombre, &entrada, *error)
                                {
                                    hints.push(hint);
                                }
                            }
                            _ => {}
                        }
                    }
                    for hint in hints {
                        respuestas.extend(lengua.dice(Orden::Mensaje { texto: hint.clone(), imagenes: vec![] }));
                        nuevos.push(Suceso::Aviso(hint));
                    }
                    // Here, as soon as it is heard, and before anything is answered: the screen may hear of it late.
                    if nuevos.iter().any(runs_something) {
                        first_tool.compare_exchange(0, sistema::now_as_windows(), Ordering::SeqCst, Ordering::SeqCst).ok();
                    }
                    for respuesta in respuestas {
                        if let Some(contesta) = &contesta {
                            contesta.send(Some(respuesta)).ok();
                        }
                    }
                    drop(lengua);
                    for suceso in nuevos {
                        if avisa.send_blocking(suceso).is_err() {
                            contesta = None;
                            break;
                        }
                    }
                    if contesta.is_none() {
                        return;
                    }
                }
                if let Some(error) = ended() {
                    avisa.send_blocking(Suceso::Cerrado(error)).ok();
                }
            }
        })?;

        Ok((Self { lengua, salida: a_escribir, runs, native: None, first_tool, away_held: false }, sucesos))
    }

    pub fn dice(&self, orden: Orden) {
        if let Some(native) = &self.native {
            native.lock().unwrap_or_else(|broken| broken.into_inner()).dice(orden);
            return;
        }
        for valor in self.lengua.lock().unwrap().dice(orden) {
            self.salida.send(Some(valor)).ok();
        }
    }

    pub fn abierta(&self) -> bool {
        self.native.is_some() || self.lengua.lock().unwrap().abierta()
    }

    pub fn resumes(&self) -> bool {
        self.native.is_some() || self.lengua.lock().unwrap().resumes()
    }

    /// When the first thing its AI ran was announced, if anything: nothing it runs is older than that.
    pub fn first_tool(&self) -> Option<u64> {
        match &self.runs {
            Runs::Own { .. } => self.own_first_tool(),
            Runs::Shared(seat) => seat.first_tool(self.own_first_tool()),
            Runs::Native => None,
        }
    }

    fn own_first_tool(&self) -> Option<u64> {
        Some(self.first_tool.load(Ordering::SeqCst)).filter(|at| *at != 0)
    }

    /// What is running of it: what closing it may end. `None` if Windows does not say.
    pub fn running(&self) -> Option<Vec<sistema::Running>> {
        match &self.runs {
            Runs::Own { atadura, pid, .. } => sistema::running(atadura, *pid),
            Runs::Shared(seat) => seat.running(self.own_first_tool()),
            Runs::Native => Some(vec![]),
        }
    }

    /// The memory that closing it gives back: the private working set of every process that ends with it, added up. It
    /// is what Task Manager calls "Memory"; what they share with other programs is left out. A chat alone in its program
    /// ends the whole of it; one of several in a shared program ends only what that program closes for it
    /// (`Seat::ends`). `None` if Windows does not say, or nothing ends.
    pub fn holds(&self) -> Option<Held> {
        let (ending, program) = match &self.runs {
            Runs::Own { .. } => (self.running()?, None),
            Runs::Shared(seat) => seat.ends()?,
            Runs::Native => return Some(Held { bytes: 0, program: None }),
        };
        let bytes = sistema::private_memory(ending.iter().map(|one| one.pid))?;
        Some(Held { bytes, program })
    }

    /// The shared program its AI runs in, if it runs in one.
    pub fn program(&self) -> Option<Program> {
        match &self.runs {
            Runs::Own { .. } => None,
            Runs::Shared(seat) => seat.program(),
            Runs::Native => None,
        }
    }

    /// The number of its program.
    #[cfg(test)]
    fn pid(&self) -> u32 {
        match &self.runs {
            Runs::Own { pid, .. } => *pid,
            Runs::Shared(seat) => seat.pid(),
            Runs::Native => 0,
        }
    }
}

/// A placeholder language for an engine that speaks through its own channel instead of a subprocess.
struct NativeIdle;

impl Lengua for NativeIdle {
    fn saludo(&mut self) -> Vec<Value> {
        vec![]
    }

    fn oye(&mut self, _: &Value) -> (Vec<Suceso>, Vec<Value>) {
        (vec![], vec![])
    }

    fn dice(&mut self, _: Orden) -> Vec<Value> {
        vec![]
    }

    fn abierta(&self) -> bool {
        true
    }
}

/// Whether this is its AI running something: from then on, among the programs of the engine there may be some of its own.
fn runs_something(event: &Suceso) -> bool {
    match event {
        Suceso::Herramienta { .. } | Suceso::Resultado { .. } | Suceso::Permiso(_) => true,
        Suceso::ByItself(_) | Suceso::RanUnasked(_) => true,
        Suceso::DeFondo(all) | Suceso::Helpers(all) => !all.is_empty(),
        Suceso::Aparte { que: Aparte::Empieza(_) | Aparte::Escribe(_), .. } => true,
        Suceso::Aparte { que: Aparte::Hace(event), .. } => runs_something(event),
        _ => false,
    }
}

impl Drop for Motor {
    fn drop(&mut self) {
        // The in-process engine is stopped by dropping its handle, which interrupts it.
        if matches!(self.runs, Runs::Native) {
            self.native.take();
            return;
        }
        // Quedarse sin entrada es su forma de saber que ha acabado. Si no se va por su pie, se le cierra.
        self.salida.send(None).ok();
        let (hijo, atadura) = match &self.runs {
            Runs::Own { hijo, atadura, .. } => (hijo.clone(), atadura.clone()),
            // Its program goes on while others are in it.
            Runs::Shared(seat) => return seat.leaves(self.own_first_tool()),
            Runs::Native => return,
        };
        std::thread::spawn(move || {
            for _ in 0..20 {
                std::thread::sleep(std::time::Duration::from_millis(100));
                match hijo.try_lock().map(|mut hijo| hijo.try_wait()) {
                    Ok(Ok(Some(_))) => return,
                    _ => continue,
                }
            }
            // Muchas IA se abren a través de otros programas: cerrar solo el primero las dejaría en marcha.
            atadura.corta();
        });
    }
}

/// The program of an engine as a process of its own is opened: in the folder of its project, with its environment.
fn order(arranque: &Arranque) -> Command {
    let mut orden = orden_sin_ventana(&arranque.programa);
    let harness = harness::HarnessConfig::from_saved();
    let mut argumentos = arranque.argumentos.clone();
    harness.augment_args(&arranque.programa, &mut argumentos);
    orden
        .args(&argumentos)
        .envs(arranque.entorno.iter().copied())
        .current_dir(&arranque.carpeta)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    harness.apply_env(&mut orden, &arranque.programa, &arranque.entorno);
    // In a copy of the project, a port of its own for what it starts there.
    orden.envs(crate::copias::port::env(&arranque.carpeta));
    if let Some(dir) = &arranque.account_dir {
        // A named account is always its own folder and never a paid key from the environment.
        for key in ["ANTHROPIC_API_KEY", "ANTHROPIC_AUTH_TOKEN", "ANTHROPIC_BASE_URL"] {
            orden.env_remove(key);
        }
        orden.env("CLAUDE_CONFIG_DIR", dir);
    }
    arranque.paga.viste(&mut orden);
    orden
}

/// Listens to what a program writes to its errors. What it gives back waits for their end and returns the last lines,
/// which say why it has closed.
fn last_words(errores: impl Read + Send + 'static) -> std::io::Result<impl FnOnce() -> String + Send> {
    let last = Arc::new(Mutex::new(VecDeque::<String>::new()));
    let listens = std::thread::Builder::new().name("motor-errores".into()).spawn({
        let last = last.clone();
        move || {
            for line in lineas(errores) {
                let mut last = last.lock().unwrap();
                if last.len() == 12 {
                    last.pop_front();
                }
                last.push_back(line);
            }
        }
    })?;
    Ok(move || {
        listens.join().ok();
        last.lock().unwrap().iter().cloned().collect::<Vec<_>>().join("\n")
    })
}

/// What to say of a program that has ended: nothing, if it ended well.
fn why_closed(child: Option<&Mutex<Child>>, said: String) -> Option<String> {
    let well = child.and_then(|child| child.lock().unwrap().wait().ok()).is_none_or(|status| status.success());
    (!well).then(|| if said.trim().is_empty() { t!("engine.closed_silently").into_owned() } else { said })
}

/// Le escribe a la IA lo que va saliendo, hasta que se suelta el motor. Lleva también el reloj de lo que se le deja
/// para contestar a un cambio.
fn escribe(
    mut entrada: impl Write,
    por_escribir: mpsc::Receiver<Option<Value>>,
    lengua: &Mutex<Box<dyn Lengua>>,
    avisa: impl Fn(Suceso),
) {
    loop {
        let paciencia = lengua.lock().unwrap().paciencia();
        let salen = match por_escribir.recv_timeout(paciencia.unwrap_or(Duration::MAX)) {
            Ok(Some(valor)) => vec![valor],
            // Contestó a tiempo y no había nada más que mandarle.
            Err(mpsc::RecvTimeoutError::Timeout) if lengua.lock().unwrap().paciencia().is_none() => continue,
            Err(mpsc::RecvTimeoutError::Timeout) => {
                let (sucesos, salen) = lengua.lock().unwrap().se_cansa();
                sucesos.into_iter().for_each(&avisa);
                salen
            }
            Ok(None) | Err(mpsc::RecvTimeoutError::Disconnected) => return,
        };
        for valor in salen {
            let linea = format!("{valor}\n");
            if entrada.write_all(linea.as_bytes()).is_err() || entrada.flush().is_err() {
                return;
            }
        }
    }
}

fn lineas(lee: impl Read) -> impl Iterator<Item = String> {
    // Sin exigir UTF-8 perfecto: una línea rara no puede tirar la conversación entera.
    let mut lee = BufReader::with_capacity(1 << 16, lee);
    std::iter::from_fn(move || {
        let mut bruto = Vec::new();
        match lee.read_until(b'\n', &mut bruto) {
            Ok(0) | Err(_) => None,
            Ok(_) => Some(String::from_utf8_lossy(&bruto).trim_end().to_string()),
        }
    })
}

/// Un programa que no abre una ventana negra y que no cree que está dentro de otra IA.
pub fn orden_sin_ventana(programa: &Path) -> Command {
    let mut orden = Command::new(programa);
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt as _;
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        orden.creation_flags(CREATE_NO_WINDOW);
    }
    for (nombre, _) in std::env::vars() {
        if es_de_otra_sesion(&nombre) {
            orden.env_remove(nombre);
        }
    }
    orden
}

/// Claude Code no arranca bien si ve que ya está dentro de otro Claude Code.
pub fn es_de_otra_sesion(nombre: &str) -> bool {
    nombre == "CLAUDECODE" || nombre.starts_with("CLAUDE_CODE_") || nombre == "CLAUDE_PID"
}

pub(crate) fn texto<'a>(valor: &'a Value, clave: &str) -> &'a str {
    valor.get(clave).and_then(Value::as_str).unwrap_or_default()
}

/// Las que haya en una lista de textos.
pub fn textos(valor: &Value) -> Vec<String> {
    valor.as_array().into_iter().flatten().filter_map(Value::as_str).map(String::from).collect()
}

/// The warning when something falls outside the project's folder.
fn fuera() -> String {
    t!("permission.warn.outside").into_owned()
}

/// Si una ruta cae fuera de la carpeta del proyecto. Solo mira cómo está escrita, sin ir al disco.
fn cae_fuera(ruta: &str, carpeta: &str) -> bool {
    fn partes(ruta: &str) -> Vec<String> {
        let mut partes: Vec<String> = vec![];
        for parte in ruta.trim_start_matches(r"\\?\").split(['/', '\\']) {
            match parte {
                "" | "." => {}
                ".." => drop(partes.pop()),
                _ => partes.push(parte.to_lowercase()),
            }
        }
        partes
    }
    let suelta = !Path::new(ruta).is_absolute() && !ruta.starts_with(['/', '\\', '~']);
    let entera = if suelta { format!("{carpeta}/{ruta}") } else { ruta.to_string() };
    !partes(&entera).starts_with(&partes(carpeta))
}

/// The images of a step, if there were any.
pub fn with_images(id: &str, images: impl IntoIterator<Item = Picture>) -> Option<Suceso> {
    let pictures: Vec<Picture> = images.into_iter().take(crate::kept::AT_ONCE).collect();
    (!pictures.is_empty()).then(|| Suceso::Pictures { id: id.into(), pictures })
}

#[cfg(test)]
mod pruebas {
    use super::*;

    /// La de un programa que ni escucha ni cuenta nada.
    struct Muda;

    impl Lengua for Muda {
        fn abierta(&self) -> bool {
            false
        }
        fn saludo(&mut self) -> Vec<Value> {
            vec![]
        }
        fn oye(&mut self, _: &Value) -> (Vec<Suceso>, Vec<Value>) {
            (vec![], vec![])
        }
        fn dice(&mut self, _: Orden) -> Vec<Value> {
            vec![]
        }
    }

    #[test]
    fn soltar_un_motor_que_no_se_va_cierra_tambien_lo_que_hay_detras() {
        // Not the temporary folder itself: other tests leave projects in it, and kiri minds what is in the one it opens.
        let folder = std::env::temp_dir().join(format!("kiri-engine-{}", std::process::id()));
        std::fs::create_dir_all(&folder).unwrap();
        // A ninguno le importa quedarse sin entrada.
        let arranque = Arranque {
            programa: "cmd".into(),
            // Como las que vienen con npm: uno que abre a otro que abre al de verdad.
            argumentos: ["/c", "cmd", "/c", "ping", "-n", "60", "127.0.0.1"].map(String::from).to_vec(),
            entorno: vec![],
            paga: Default::default(),
            carpeta: folder,
            account_dir: None,
        };
        let (motor, _sucesos) = Motor::arranca(&arranque, Box::new(Muda)).unwrap();
        let suyo = motor.pid();
        let hasta_que = |se_cumple: &dyn Fn() -> bool| {
            (0..100).any(|_| se_cumple() || { std::thread::sleep(Duration::from_millis(50)); false })
        };
        let detras = || {
            let suyos = sistema::hijos(suyo).into_iter().flat_map(|hijo| sistema::hijos(hijo.pid));
            suyos.into_iter().find(|nieto| nieto.programa.eq_ignore_ascii_case("ping.exe"))
        };
        assert!(hasta_que(&|| detras().is_some()));
        let detras = detras().unwrap().pid;
        drop(motor);
        assert!(hasta_que(&|| sistema::nacio(suyo).is_none() && sistema::nacio(detras).is_none()));
    }

    /// La de uno que no contesta a un cambio, con algo esperando detrás.
    struct Pendiente(bool);

    impl Lengua for Pendiente {
        fn abierta(&self) -> bool {
            true
        }
        fn saludo(&mut self) -> Vec<Value> {
            vec![]
        }
        fn oye(&mut self, _: &Value) -> (Vec<Suceso>, Vec<Value>) {
            (vec![], vec![])
        }
        fn dice(&mut self, _: Orden) -> Vec<Value> {
            vec![]
        }
        fn paciencia(&self) -> Option<Duration> {
            self.0.then_some(Duration::from_millis(20))
        }
        fn se_cansa(&mut self) -> (Vec<Suceso>, Vec<Value>) {
            self.0 = false;
            (vec![Suceso::FinTexto], vec!["lo que esperaba".into()])
        }
    }

    #[test]
    fn si_no_contesta_a_tiempo_sale_lo_que_esperaba() {
        let (manda, por_escribir) = mpsc::channel();
        let (avisa, sucesos) = mpsc::channel();
        let lengua: Mutex<Box<dyn Lengua>> = Mutex::new(Box::new(Pendiente(true)));
        let mut escrito = vec![];
        let dicho = std::thread::scope(|hilos| {
            hilos.spawn(|| escribe(&mut escrito, por_escribir, &lengua, |suceso| avisa.send(suceso).unwrap()));
            let dicho = sucesos.recv_timeout(Duration::from_secs(2));
            manda.send(None).unwrap();
            dicho
        });
        assert_eq!(dicho, Ok(Suceso::FinTexto));
        assert_eq!(String::from_utf8(escrito).unwrap(), "\"lo que esperaba\"\n");
    }

    /// Says that the AI runs something as soon as it is heard.
    struct Runs;

    impl Lengua for Runs {
        fn abierta(&self) -> bool {
            true
        }
        fn saludo(&mut self) -> Vec<Value> {
            vec![]
        }
        fn oye(&mut self, line: &Value) -> (Vec<Suceso>, Vec<Value>) {
            let tool = Suceso::Herramienta { id: "1".into(), nombre: "Bash".into(), entrada: Value::Null };
            let said = if line["tool"] == true { tool } else { Suceso::Texto("hello".into()) };
            (vec![said], vec![])
        }
        fn dice(&mut self, _: Orden) -> Vec<Value> {
            vec![]
        }
    }

    #[test]
    fn the_moment_of_its_first_tool_is_kept_and_words_are_not_one() {
        let folder = std::env::temp_dir().join(format!("kiri-engine-tool-{}", std::process::id()));
        std::fs::create_dir_all(&folder).unwrap();
        std::fs::write(folder.join("text.json"), "{\"tool\":false}\n").unwrap();
        std::fs::write(folder.join("tool.json"), "{\"tool\":true}\n").unwrap();
        for (file, ran) in [("text.json", false), ("tool.json", true)] {
            let arranque = Arranque {
                programa: "cmd".into(),
                argumentos: ["/c", "type", file, "&", "pause"].map(String::from).to_vec(),
                entorno: vec![],
                paga: Default::default(),
                carpeta: folder.clone(),
                account_dir: None,
            };
            let before = sistema::now_as_windows();
            let (motor, events) = Motor::arranca(&arranque, Box::new(Runs)).unwrap();
            events.recv_blocking().unwrap();
            let kept = motor.first_tool();
            assert_eq!(kept.is_some(), ran, "{file}");
            assert!(kept.is_none_or(|at| at >= before && at <= sistema::now_as_windows()), "{file}");
            assert!(motor.running().is_some_and(|all| !all.is_empty()), "{file}");
        }
    }

    #[test]
    fn lo_que_dice_a_trozos_se_junta_y_lo_vacio_no_borra() {
        let modelos = vec![Modelo { valor: "m".into(), ..Default::default() }];
        let ordenes = vec![OrdenDeIa { nombre: "o".into(), ..Default::default() }];
        let mut sabe = Capacidades { modelos: modelos.clone(), ..Default::default() };
        sabe.junta(Capacidades { ordenes: ordenes.clone(), ..Default::default() });
        assert_eq!((&sabe.modelos, &sabe.ordenes), (&modelos, &ordenes));
        let de_siempre = Some(DeSiempre { modelo: "m".into(), esfuerzo: None });
        sabe.junta(Capacidades { de_siempre: de_siempre.clone(), ..Default::default() });
        // Si dice otras, valen las nuevas.
        sabe.junta(Capacidades { ordenes: vec![OrdenDeIa::default()], ..Default::default() });
        assert_eq!(sabe.de_siempre, de_siempre);
        assert_eq!((&sabe.modelos, sabe.ordenes.len()), (&modelos, 1));
        assert_eq!(sabe.ordenes[0].nombre, "");
    }

    #[test]
    fn sabe_si_una_ruta_cae_fuera_del_proyecto() {
        let fuera = |ruta| cae_fuera(ruta, r"C:\casa\web");
        for dentro in ["a.rs", "src/a.rs", r"C:\casa\web\a.rs", "c:/CASA/web", r"\\?\C:\casa\web\a.rs", "src/../a.rs"] {
            assert!(!fuera(dentro), "{dentro}");
        }
        for si in [r"C:\casa\webs\a.rs", "../a.rs", "src/../../a.rs", r"C:\Windows\a.dll", "~/.ssh/id", "/etc/hosts", r"D:\casa\web\a.rs"] {
            assert!(fuera(si), "{si}");
        }
    }
}
